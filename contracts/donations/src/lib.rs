#![no_std]
// `docs/security-review.md` promises no `unwrap`, `expect` or `panic!` in
// contract code. These lints enforce it; test code is exempt.
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

//! StellarIQ Give - transparent charity donations on Stellar.
//!
//! Charities (or organizers acting for them) open campaigns with a goal, a
//! deadline, a beneficiary wallet and the SEP-41 token they accept. Donors
//! give through `donate`, which moves funds straight from the donor to the
//! beneficiary in the same transaction and records an on-chain receipt.
//!
//! Design choices:
//! - Non-custodial: the contract never holds donated funds, so there is no
//!   withdraw path to attack and nothing to drain.
//! - Every donation emits a `donation_made` event and stores a receipt that
//!   anyone can look up by id, which is what the app and indexer read.

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, token::TokenClient,
    Address, Env, String, Vec,
    contract, contracterror, contractevent, contractimpl, contractmeta, contracttype,
    token::TokenClient, Address, Env, String, Vec,
};

// Key and value metadata stored in the WASM's `contractmetav0` section. Read it
// with `stellar contract info meta --wasm <path>` or `--id <contract id>`.
contractmeta!(key = "name", val = "StellarIQ Give donations");
contractmeta!(
    key = "desc",
    val = "Non-custodial charity donations with on-chain receipts"
);
contractmeta!(
    key = "source_repo",
    val = "https://github.com/StellarIQLabs/stellariq-contract"
);
contractmeta!(key = "version", val = env!("CARGO_PKG_VERSION"));

#[cfg(test)]
mod test;

pub const EVENT_SCHEMA_VERSION: u32 = 1;
pub const MAX_TITLE_LEN: u32 = 80;
pub const MAX_TEXT_LEN: u32 = 280;
/// Most gifts one `donate_many` call accepts.
pub const MAX_GIFTS: u32 = 5;
/// Most campaign ids one `campaign_totals` call accepts.
pub const MAX_TOTALS_IDS: u32 = 50;
/// Most ids a paged list view (`campaigns_by_creator`, `donor_campaigns`)
/// returns in one call. A larger `limit` is lowered to this value.
pub const MAX_PAGE_LIMIT: u32 = 50;

/// Contract error codes. Clients match on the number (`Error(Contract, #N)`),
/// so this list is append only: never renumber or reuse a value.
#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum DonationError {
    /// Reserved.
    AlreadyInitialized = 1,
    /// Returned when the constructor has not run.
    NotInitialized = 2,
    /// Returned when `close_campaign` is called by someone other than the creator or admin.
    Unauthorized = 3,
    /// Returned by `create_campaign` or `donate` while the contract is paused.
    Paused = 4,
    /// Returned by `donate` for a non-positive amount or if the raised total would overflow.
    InvalidAmount = 5,
    /// Returned by `create_campaign` when the goal is not positive.
    InvalidGoal = 6,
    /// Returned by `create_campaign` when the deadline is not in the future.
    InvalidDeadline = 7,
    /// Returned when a campaign id is unknown.
    CampaignNotFound = 8,
    /// Returned by `donate` or `close_campaign` for a closed campaign.
    CampaignClosed = 9,
    /// Returned by `donate` when the ledger timestamp is past the deadline.
    CampaignExpired = 10,
    /// Returned for an empty or overlong title, overlong description, or overlong memo.
    TextTooLong = 11,
    /// Returned when a receipt id is unknown.
    ReceiptNotFound = 12,
    /// Returned by `donate` when the donor is the campaign beneficiary.
    SelfDonation = 13,
    /// Returned by `create_campaign` when the token is not on the allowlist.
    TokenNotAllowed = 14,
    /// Returned when a title, description or memo contains a control character.
    InvalidText = 15,
    /// Returned by `donate_many` or `campaign_totals` for a batch of the wrong size.
    InvalidBatchSize = 16,
    /// Returned by `create_campaign` when `beneficiary` equals `token`.
    /// Sending a token to its own contract address is unrecoverable.
    BeneficiaryIsToken = 15,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Campaign {
    pub id: u32,
    pub creator: Address,
    pub beneficiary: Address,
    pub token: Address,
    pub title: String,
    pub description: String,
    /// Target amount in the token's smallest unit.
    pub goal: i128,
    /// Unix timestamp (seconds) after which donations are rejected.
    pub deadline: u64,
    pub raised: i128,
    pub donor_count: u32,
    pub donation_count: u32,
    pub open: bool,
    pub created_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Receipt {
    pub id: u64,
    pub campaign_id: u32,
    pub donor: Address,
    pub amount: i128,
    pub memo: String,
    pub timestamp: u64,
    pub ledger: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampaignCreated {
    #[topic]
    pub campaign_id: u32,
    pub creator: Address,
    pub beneficiary: Address,
    pub token: Address,
    pub goal: i128,
    pub deadline: u64,
    pub version: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DonationMade {
    #[topic]
    pub campaign_id: u32,
    #[topic]
    pub donor: Address,
    pub receipt_id: u64,
    pub amount: i128,
    pub raised: i128,
    pub version: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampaignClosed {
    #[topic]
    pub campaign_id: u32,
    pub raised: i128,
    pub version: u32,
}

/// Published once, by the donation that takes `raised` from below `goal` to
/// at or above it. `raised` only grows, so it can never fire twice.
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GoalReached {
    #[topic]
    pub campaign_id: u32,
    pub raised: i128,
    pub goal: i128,
    pub version: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TokenAllowed {
    #[topic]
    pub token: Address,
    pub version: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TokenDisallowed {
    #[topic]
    pub token: Address,
    pub version: u32,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Paused,
    CampaignCount,
    ReceiptCount,
    Campaign(u32),
    Receipt(u64),
    DonorTotal(u32, Address),
    AllowedToken(Address),
    /// Number of campaigns an address has created.
    CreatorCampaignCount(Address),
    /// The n-th (0-based) campaign id an address created.
    CreatorCampaign(Address, u32),
    /// Number of distinct campaigns an address has donated to.
    DonorCampaignCount(Address),
    /// The n-th (0-based) campaign id an address first donated to.
    DonorCampaign(Address, u32),
}

const TTL_THRESHOLD: u32 = 17_280;
const TTL_EXTEND: u32 = 518_400;

#[contract]
pub struct Donations;

#[contractimpl]
impl Donations {
    // -- Lifecycle --------------------------------------------------------

    /// Runs once at deploy time, so the admin can never be front-run.
    ///
    /// Stores the admin, starts with donations unpaused and no campaigns or
    /// receipts.
    ///
    /// # Arguments
    /// * `admin` - address that can pause the contract, close any campaign and
    ///   change the token allowlist.
    ///
    /// # Auth
    /// None. It runs inside the deploy transaction, so it cannot be called
    /// again by anyone else.
    ///
    /// # Errors
    /// None.
    ///
    /// # Events
    /// None.
    pub fn __constructor(env: Env, admin: Address) {
        let s = env.storage().instance();
        s.set(&DataKey::Admin, &admin);
        s.set(&DataKey::Paused, &false);
        s.set(&DataKey::CampaignCount, &0u32);
        s.set(&DataKey::ReceiptCount, &0u64);
        s.extend_ttl(TTL_THRESHOLD, TTL_EXTEND);
    }

    /// Returns the admin address set by the constructor.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// * `NotInitialized` if the constructor has not run.
    ///
    /// # Events
    /// None.
    pub fn admin_address(env: Env) -> Result<Address, DonationError> {
        Self::admin(&env)
    }

    /// Emergency stop for new campaigns and donations.
    ///
    /// # Arguments
    /// * `paused` - `true` blocks new campaigns and donations, `false` lifts
    ///   the stop. Campaigns that are already open are not closed.
    ///
    /// # Auth
    /// The admin must sign.
    ///
    /// # Errors
    /// * `NotInitialized` if the constructor has not run.
    ///
    /// # Events
    /// None.
    pub fn set_paused(env: Env, paused: bool) -> Result<(), DonationError> {
        Self::admin(&env)?.require_auth();
        env.storage().instance().set(&DataKey::Paused, &paused);
        Ok(())
    }

    /// Returns `true` while new campaigns and donations are blocked.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// None.
    ///
    /// # Events
    /// None.
    pub fn is_paused(env: Env) -> bool {
        env.storage()
            .instance()
            .get(&DataKey::Paused)
            .unwrap_or(false)
    }

    // -- Token allowlist --------------------------------------------------

    /// Let new campaigns accept `token`.
    ///
    /// Campaign totals trust the token's `transfer`, so only tokens the admin
    /// has reviewed (for example the native XLM SAC) may be used.
    ///
    /// # Arguments
    /// * `token` - address of a SEP-41 token contract.
    ///
    /// # Auth
    /// The admin must sign.
    ///
    /// # Errors
    /// * `NotInitialized` if the constructor has not run.
    ///
    /// # Events
    /// * `token_allowed`, with `token` as its topic.
    pub fn allow_token(env: Env, token: Address) -> Result<(), DonationError> {
        Self::admin(&env)?.require_auth();
        let key = DataKey::AllowedToken(token.clone());
        env.storage().persistent().set(&key, &true);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        TokenAllowed {
            token,
            version: EVENT_SCHEMA_VERSION,
        }
        .publish(&env);
        Ok(())
    }

    /// Stop new campaigns from using `token`. Campaigns that already use it
    /// keep accepting donations until they close or expire.
    ///
    /// # Arguments
    /// * `token` - address of the token to remove from the allowlist.
    ///
    /// # Auth
    /// The admin must sign.
    ///
    /// # Errors
    /// * `NotInitialized` if the constructor has not run.
    ///
    /// # Events
    /// * `token_disallowed`, with `token` as its topic.
    pub fn disallow_token(env: Env, token: Address) -> Result<(), DonationError> {
        Self::admin(&env)?.require_auth();
        env.storage()
            .persistent()
            .remove(&DataKey::AllowedToken(token.clone()));
        TokenDisallowed {
            token,
            version: EVENT_SCHEMA_VERSION,
        }
        .publish(&env);
        Ok(())
    }

    /// Returns `true` if new campaigns may use `token`.
    ///
    /// # Arguments
    /// * `token` - address of the token to check.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// None.
    ///
    /// # Events
    /// None.
    pub fn is_token_allowed(env: Env, token: Address) -> bool {
        env.storage()
            .persistent()
            .get(&DataKey::AllowedToken(token))
            .unwrap_or(false)
    }

    // -- Campaigns --------------------------------------------------------

    /// Opens a campaign and returns its id. Ids start at 1 and never repeat.
    ///
    /// # Arguments
    /// * `creator` - account that opens the campaign. It can later close it.
    /// * `beneficiary` - wallet that receives every donation directly.
    /// * `token` - SEP-41 token the campaign accepts. It must be on the
    ///   allowlist.
    /// * `title` - 1 to 80 bytes.
    /// * `description` - up to 280 bytes. It may be empty.
    /// * `goal` - target in the token's smallest unit. Must be greater than 0.
    /// * `deadline` - Unix timestamp in seconds. Must be later than the
    ///   current ledger time.
    ///
    /// # Auth
    /// The creator must sign.
    ///
    /// # Errors
    /// * `NotInitialized` if the constructor has not run.
    /// * `Paused` while donations are paused.
    /// * `InvalidGoal` if `goal` is 0 or negative.
    /// * `InvalidDeadline` if `deadline` is not in the future.
    /// * `TextTooLong` if the title is empty or too long, or the description
    ///   is too long.
    /// * `InvalidText` if the title contains a control character, or the
    ///   description contains one other than a newline.
    /// * `TokenNotAllowed` if `token` is not on the allowlist.
    /// * `BeneficiaryIsToken` if `beneficiary` equals `token`.
    ///
    /// # Events
    /// * `campaign_created`, with the campaign id as its topic.
    #[allow(clippy::too_many_arguments)]
    pub fn create_campaign(
        env: Env,
        creator: Address,
        beneficiary: Address,
        token: Address,
        title: String,
        description: String,
        goal: i128,
        deadline: u64,
    ) -> Result<u32, DonationError> {
        Self::ensure_live(&env)?;
        creator.require_auth();
        if goal <= 0 {
            return Err(DonationError::InvalidGoal);
        }
        let now = env.ledger().timestamp();
        if deadline <= now {
            return Err(DonationError::InvalidDeadline);
        }
        if title.is_empty() {
            return Err(DonationError::TextTooLong);
        }
        check_text(&title, MAX_TITLE_LEN, false)?;
        check_text(&description, MAX_TEXT_LEN, true)?;
        if !Self::is_token_allowed(env.clone(), token.clone()) {
            return Err(DonationError::TokenNotAllowed);
        }
        if beneficiary == token {
            return Err(DonationError::BeneficiaryIsToken);
        }

        let id: u32 = Self::campaign_count(env.clone()) + 1;
        let campaign = Campaign {
            id,
            creator: creator.clone(),
            beneficiary: beneficiary.clone(),
            token: token.clone(),
            title,
            description,
            goal,
            deadline,
            raised: 0,
            donor_count: 0,
            donation_count: 0,
            open: true,
            created_at: now,
        };
        Self::put_campaign(&env, &campaign);
        Self::append_index(
            &env,
            DataKey::CreatorCampaignCount(creator.clone()),
            |n| DataKey::CreatorCampaign(creator.clone(), n),
            id,
        );
        env.storage().instance().set(&DataKey::CampaignCount, &id);
        env.storage()
            .instance()
            .extend_ttl(TTL_THRESHOLD, TTL_EXTEND);

        CampaignCreated {
            campaign_id: id,
            creator,
            beneficiary,
            token,
            goal,
            deadline,
            version: EVENT_SCHEMA_VERSION,
        }
        .publish(&env);
        Ok(id)
    }

    /// Stop accepting donations. The campaign creator or the admin may close.
    /// Closing moves no funds, because the contract never holds any.
    ///
    /// # Arguments
    /// * `caller` - account closing the campaign. Must be the creator or the
    ///   admin.
    /// * `id` - campaign id.
    ///
    /// # Auth
    /// `caller` must sign.
    ///
    /// # Errors
    /// * `CampaignNotFound` if no campaign has `id`.
    /// * `Unauthorized` if `caller` is neither the creator nor the admin.
    /// * `CampaignClosed` if the campaign is already closed.
    /// * `NotInitialized` if the constructor has not run.
    ///
    /// # Events
    /// * `campaign_closed`, with the campaign id as its topic.
    pub fn close_campaign(env: Env, caller: Address, id: u32) -> Result<(), DonationError> {
        caller.require_auth();
        let mut c = Self::get_campaign(env.clone(), id)?;
        if caller != c.creator && caller != Self::admin(&env)? {
            return Err(DonationError::Unauthorized);
        }
        if !c.open {
            return Err(DonationError::CampaignClosed);
        }
        c.open = false;
        Self::put_campaign(&env, &c);
        CampaignClosed {
            campaign_id: id,
            raised: c.raised,
            version: EVENT_SCHEMA_VERSION,
        }
        .publish(&env);
        Ok(())
    }

    /// Returns a campaign. Reading it extends the entry's storage lifetime.
    ///
    /// # Arguments
    /// * `id` - campaign id.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// * `CampaignNotFound` if no campaign has `id`.
    ///
    /// # Events
    /// None.
    pub fn get_campaign(env: Env, id: u32) -> Result<Campaign, DonationError> {
        let key = DataKey::Campaign(id);
        let c: Campaign = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(DonationError::CampaignNotFound)?;
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        Ok(c)
    }

    /// Returns how many campaigns exist. This is also the id of the latest one.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// None.
    ///
    /// # Events
    /// None.
    pub fn campaign_count(env: Env) -> u32 {
        env.storage()
            .instance()
            .get(&DataKey::CampaignCount)
            .unwrap_or(0)
    }

    // -- Donations --------------------------------------------------------

    /// Give `amount` of the campaign token. Funds go directly from `donor`
    /// to the campaign beneficiary; the contract keeps only the receipt.
    ///
    /// # Arguments
    /// * `donor` - account giving the funds. Must not be the beneficiary.
    /// * `campaign_id` - id of the campaign to give to.
    /// * `amount` - amount in the token's smallest unit. Must be greater
    ///   than 0.
    /// * `memo` - up to 280 bytes. It may be empty.
    ///
    /// # Auth
    /// `donor` must sign. The token transfer also needs the donor's
    /// authorization.
    ///
    /// # Errors
    /// * `NotInitialized` if the constructor has not run.
    /// * `Paused` while donations are paused.
    /// * `InvalidAmount` if `amount` is 0 or negative, or the campaign total
    ///   would overflow.
    /// * `TextTooLong` if `memo` is too long.
    /// * `InvalidText` if `memo` contains a control character.
    /// * `CampaignNotFound` if no campaign has `campaign_id`.
    /// * `CampaignClosed` if the campaign is closed.
    /// * `CampaignExpired` if the ledger time is later than the deadline.
    /// * `SelfDonation` if `donor` is the beneficiary.
    ///
    /// If the token transfer fails, for example because the donor's balance
    /// is too low, the call fails and nothing is stored.
    ///
    /// # Events
    /// * `donation_made`, with the campaign id and donor as topics.
    /// * `goal_reached`, with the campaign id as its topic. Published only by
    ///   the donation that takes the total from below the goal to at or above
    ///   it.
    ///
    /// Returns the receipt id.
    pub fn donate(
        env: Env,
        donor: Address,
        campaign_id: u32,
        amount: i128,
        memo: String,
    ) -> Result<u64, DonationError> {
        Self::ensure_live(&env)?;
        donor.require_auth();
        Self::record_gift(env, donor, campaign_id, amount, memo)
    }

    /// Gives to several campaigns with one signature. Each gift runs the
    /// `donate` checks and gets its own receipt and events. If any gift
    /// fails, the whole call reverts.
    ///
    /// # Arguments
    /// * `donor` - account giving the funds.
    /// * `gifts` - 1 to `MAX_GIFTS` (5) `(campaign_id, amount)` pairs.
    /// * `memo` - up to 280 bytes, stored on every receipt.
    ///
    /// # Auth
    /// `donor` must sign.
    ///
    /// # Errors
    /// * `InvalidBatchSize` if `gifts` is empty or has more than 5 entries.
    /// * Any `donate` error, for the first gift that fails.
    ///
    /// # Events
    /// Those of `donate`, for every gift.
    ///
    /// Returns the receipt ids, in the order of `gifts`.
    pub fn donate_many(
        env: Env,
        donor: Address,
        gifts: Vec<(u32, i128)>,
        memo: String,
    ) -> Result<Vec<u64>, DonationError> {
        if gifts.is_empty() || gifts.len() > MAX_GIFTS {
            return Err(DonationError::InvalidBatchSize);
        }
        Self::ensure_live(&env)?;
        donor.require_auth();
        let mut receipts = Vec::new(&env);
        for (campaign_id, amount) in gifts.iter() {
            let receipt_id = Self::record_gift(
                env.clone(),
                donor.clone(),
                campaign_id,
                amount,
                memo.clone(),
            )?;
            receipts.push_back(receipt_id);
        }
        Ok(receipts)
    }

    /// Checks one gift, moves the funds and records it. The caller has
    /// already checked the pause flag and the donor's authorization.
    fn record_gift(
        env: Env,
        donor: Address,
        campaign_id: u32,
        amount: i128,
        memo: String,
    ) -> Result<u64, DonationError> {
        if amount <= 0 {
            return Err(DonationError::InvalidAmount);
        }
        check_text(&memo, MAX_TEXT_LEN, false)?;
        let mut c = Self::get_campaign(env.clone(), campaign_id)?;
        if !c.open {
            return Err(DonationError::CampaignClosed);
        }
        if env.ledger().timestamp() > c.deadline {
            return Err(DonationError::CampaignExpired);
        }
        if donor == c.beneficiary {
            return Err(DonationError::SelfDonation);
        }

        TokenClient::new(&env, &c.token).transfer(&donor, &c.beneficiary, &amount);

        let total_key = DataKey::DonorTotal(campaign_id, donor.clone());
        let prev: i128 = env.storage().persistent().get(&total_key).unwrap_or(0);
        if prev == 0 {
            c.donor_count += 1;
            Self::append_index(
                &env,
                DataKey::DonorCampaignCount(donor.clone()),
                |n| DataKey::DonorCampaign(donor.clone(), n),
                campaign_id,
            );
        }
        env.storage().persistent().set(&total_key, &(prev + amount));
        env.storage()
            .persistent()
            .extend_ttl(&total_key, TTL_THRESHOLD, TTL_EXTEND);

        let raised_before = c.raised;
        c.raised = c
            .raised
            .checked_add(amount)
            .ok_or(DonationError::InvalidAmount)?;
        c.donation_count += 1;
        Self::put_campaign(&env, &c);

        let receipt_id: u64 = Self::receipt_count(env.clone()) + 1;
        let receipt = Receipt {
            id: receipt_id,
            campaign_id,
            donor: donor.clone(),
            amount,
            memo,
            timestamp: env.ledger().timestamp(),
            ledger: env.ledger().sequence(),
        };
        let rkey = DataKey::Receipt(receipt_id);
        env.storage().persistent().set(&rkey, &receipt);
        env.storage()
            .persistent()
            .extend_ttl(&rkey, TTL_THRESHOLD, TTL_EXTEND);
        env.storage()
            .instance()
            .set(&DataKey::ReceiptCount, &receipt_id);

        DonationMade {
            campaign_id,
            donor,
            receipt_id,
            amount,
            raised: c.raised,
            version: EVENT_SCHEMA_VERSION,
        }
        .publish(&env);
        if raised_before < c.goal && c.raised >= c.goal {
            GoalReached {
                campaign_id,
                raised: c.raised,
                goal: c.goal,
                version: EVENT_SCHEMA_VERSION,
            }
            .publish(&env);
        }
        Ok(receipt_id)
    }

    /// Returns a receipt by id.
    ///
    /// # Arguments
    /// * `id` - receipt id.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// * `ReceiptNotFound` if no receipt has `id`.
    ///
    /// # Events
    /// None.
    pub fn get_receipt(env: Env, id: u64) -> Result<Receipt, DonationError> {
        env.storage()
            .persistent()
            .get(&DataKey::Receipt(id))
            .ok_or(DonationError::ReceiptNotFound)
    }

    /// Returns how many receipts exist. This is also the id of the latest one.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// None.
    ///
    /// # Events
    /// None.
    pub fn receipt_count(env: Env) -> u64 {
        env.storage()
            .instance()
            .get(&DataKey::ReceiptCount)
            .unwrap_or(0)
    }

    /// Returns the total `donor` has given to a campaign, or 0 if they have
    /// given nothing to a campaign that exists.
    ///
    /// # Arguments
    /// * `campaign_id` - campaign id.
    /// * `donor` - donor address.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// * `CampaignNotFound` if no campaign has `campaign_id`.
    ///
    /// # Events
    /// None.
    pub fn donor_total(env: Env, campaign_id: u32, donor: Address) -> Result<i128, DonationError> {
        if !env
            .storage()
            .persistent()
            .has(&DataKey::Campaign(campaign_id))
        {
            return Err(DonationError::CampaignNotFound);
        }
        Ok(env
            .storage()
            .persistent()
            .get(&DataKey::DonorTotal(campaign_id, donor))
            .unwrap_or(0))
    }

    /// Returns the ids of the campaigns `creator` opened, oldest first.
    ///
    /// # Arguments
    /// * `creator` - campaign creator.
    /// * `start` - 0-based position to start from.
    /// * `limit` - page size, capped at `MAX_PAGE_LIMIT` (50).
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// None.
    ///
    /// # Events
    /// None.
    pub fn campaigns_by_creator(env: Env, creator: Address, start: u32, limit: u32) -> Vec<u32> {
        Self::read_index(
            &env,
            DataKey::CreatorCampaignCount(creator.clone()),
            |n| DataKey::CreatorCampaign(creator.clone(), n),
            start,
            limit,
        )
    }

    /// Returns the ids of the campaigns `donor` gave to, each once, in the
    /// order of the donor's first gift to each.
    ///
    /// # Arguments
    /// * `donor` - donor address.
    /// * `start` - 0-based position to start from.
    /// * `limit` - page size, capped at `MAX_PAGE_LIMIT` (50).
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// None.
    ///
    /// # Events
    /// None.
    pub fn donor_campaigns(env: Env, donor: Address, start: u32, limit: u32) -> Vec<u32> {
        Self::read_index(
            &env,
            DataKey::DonorCampaignCount(donor.clone()),
            |n| DataKey::DonorCampaign(donor.clone(), n),
            start,
            limit,
        )
    }

    /// Returns `(id, raised, donor_count, open)` for each id that exists, in
    /// the order given. Unknown ids are skipped.
    ///
    /// # Arguments
    /// * `ids` - up to `MAX_TOTALS_IDS` (50) campaign ids.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// * `InvalidBatchSize` if `ids` has more than 50 entries.
    ///
    /// # Events
    /// None.
    pub fn campaign_totals(
        env: Env,
        ids: Vec<u32>,
    ) -> Result<Vec<(u32, i128, u32, bool)>, DonationError> {
        if ids.len() > MAX_TOTALS_IDS {
            return Err(DonationError::InvalidBatchSize);
        }
        let mut out = Vec::new(&env);
        for id in ids.iter() {
            let found: Option<Campaign> = env.storage().persistent().get(&DataKey::Campaign(id));
            if let Some(c) = found {
                out.push_back((c.id, c.raised, c.donor_count, c.open));
            }
        }
        Ok(out)
    }

    // -- Internals --------------------------------------------------------

    fn admin(env: &Env) -> Result<Address, DonationError> {
        env.storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(DonationError::NotInitialized)
    }

    fn ensure_live(env: &Env) -> Result<(), DonationError> {
        Self::admin(env)?;
        if Self::is_paused(env.clone()) {
            return Err(DonationError::Paused);
        }
        Ok(())
    }

    /// Appends `id` to a per-address list stored as a count key plus one
    /// persistent entry per position, and extends the TTL of both.
    fn append_index(env: &Env, count_key: DataKey, item_key: impl Fn(u32) -> DataKey, id: u32) {
        let store = env.storage().persistent();
        let n: u32 = store.get(&count_key).unwrap_or(0);
        let key = item_key(n);
        store.set(&key, &id);
        store.extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        store.set(&count_key, &(n + 1));
        store.extend_ttl(&count_key, TTL_THRESHOLD, TTL_EXTEND);
    }

    /// Reads up to `limit` (capped at `MAX_PAGE_LIMIT`) ids from a list
    /// written by `append_index`, starting at position `start`.
    fn read_index(
        env: &Env,
        count_key: DataKey,
        item_key: impl Fn(u32) -> DataKey,
        start: u32,
        limit: u32,
    ) -> Vec<u32> {
        let store = env.storage().persistent();
        let n: u32 = store.get(&count_key).unwrap_or(0);
        let end = start.saturating_add(limit.min(MAX_PAGE_LIMIT)).min(n);
        let mut out = Vec::new(env);
        for i in start..end {
            if let Some(id) = store.get::<DataKey, u32>(&item_key(i)) {
                out.push_back(id);
            }
        }
        out
    }

    fn put_campaign(env: &Env, c: &Campaign) {
        let key = DataKey::Campaign(c.id);
        env.storage().persistent().set(&key, c);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
    }
}

/// Fails with `TextTooLong` if `text` is longer than `max` bytes, and with
/// `InvalidText` if it contains a control character: a byte below 0x20 (a
/// newline is allowed only when `allow_newline` is set) or 0x7f. Bytes of
/// multi-byte UTF-8 characters are all 0x80 or above, so emoji and accented
/// letters pass.
fn check_text(text: &String, max: u32, allow_newline: bool) -> Result<(), DonationError> {
    if text.len() > max {
        return Err(DonationError::TextTooLong);
    }
    let mut buf = [0u8; MAX_TEXT_LEN as usize];
    let bytes = buf
        .get_mut(..text.len() as usize)
        .ok_or(DonationError::TextTooLong)?;
    text.copy_into_slice(bytes);
    let bad = bytes
        .iter()
        .any(|&b| (b < 0x20 && !(allow_newline && b == b'\n')) || b == 0x7f);
    if bad {
        return Err(DonationError::InvalidText);
    }
    Ok(())
}
