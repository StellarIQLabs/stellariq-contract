#![no_std]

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
    Address, Env, String,
};

#[cfg(test)]
mod test;

pub const EVENT_SCHEMA_VERSION: u32 = 1;
pub const MAX_TITLE_LEN: u32 = 80;
pub const MAX_TEXT_LEN: u32 = 280;
pub const MAX_URI_LEN: u32 = 200;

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
    /// Returned by `donate` for a non-positive amount.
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
    /// Returned for an empty or overlong title, overlong description, overlong memo, or overlong URI.
    TextTooLong = 11,
    /// Returned when a receipt id is unknown.
    ReceiptNotFound = 12,
    /// Returned by `donate` when the donor is the campaign beneficiary.
    SelfDonation = 13,
    /// Returned by `create_campaign` when the token is not on the allowlist.
    TokenNotAllowed = 14,
    /// Returned by `create_campaign` when `beneficiary` equals `token`.
    /// Sending a token to its own contract address is unrecoverable.
    BeneficiaryIsToken = 15,
    /// Returned by `donate` when adding `amount` to `raised` would overflow `i128`.
    Overflow = 16,
}

/// The immutable details of a campaign, written once at creation.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampaignInfo {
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
    pub created_at: u64,
}

/// The mutable running totals of a campaign, updated on every donation.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampaignStats {
    pub raised: i128,
    pub donor_count: u32,
    pub donation_count: u32,
    pub open: bool,
}

/// The combined view returned by `get_campaign`. Clients do not change.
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

/// Published when the creator sets or updates the campaign metadata URI.
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CampaignUriSet {
    #[topic]
    pub campaign_id: u32,
    pub uri: String,
    pub version: u32,
}

/// Published when a two-step creator transfer completes (new creator accepts).
#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreatorTransferred {
    #[topic]
    pub campaign_id: u32,
    pub old_creator: Address,
    pub new_creator: Address,
    pub version: u32,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Paused,
    CampaignCount,
    ReceiptCount,
    CampaignInfo(u32),
    CampaignStats(u32),
    CampaignUri(u32),
    PendingCreator(u32),
    Receipt(u64),
    DonorTotal(u32, Address),
    AllowedToken(Address),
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
        if title.is_empty() || title.len() > MAX_TITLE_LEN || description.len() > MAX_TEXT_LEN {
            return Err(DonationError::TextTooLong);
        }
        if !Self::is_token_allowed(env.clone(), token.clone()) {
            return Err(DonationError::TokenNotAllowed);
        }
        if beneficiary == token {
            return Err(DonationError::BeneficiaryIsToken);
        }

        let id: u32 = Self::campaign_count(env.clone()) + 1;
        let info = CampaignInfo {
            id,
            creator: creator.clone(),
            beneficiary: beneficiary.clone(),
            token: token.clone(),
            title,
            description,
            goal,
            deadline,
            created_at: now,
        };
        let stats = CampaignStats {
            raised: 0,
            donor_count: 0,
            donation_count: 0,
            open: true,
        };
        Self::put_campaign_info(&env, &info);
        Self::put_campaign_stats(&env, id, &stats);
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
        let info = Self::get_campaign_info(&env, id)?;
        let mut stats = Self::get_campaign_stats(&env, id)?;
        if caller != info.creator && caller != Self::admin(&env)? {
            return Err(DonationError::Unauthorized);
        }
        if !stats.open {
            return Err(DonationError::CampaignClosed);
        }
        stats.open = false;
        Self::put_campaign_stats(&env, id, &stats);
        CampaignClosed {
            campaign_id: id,
            raised: stats.raised,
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
        let info = Self::get_campaign_info(&env, id)?;
        let stats = Self::get_campaign_stats(&env, id)?;
        Ok(Campaign {
            id: info.id,
            creator: info.creator,
            beneficiary: info.beneficiary,
            token: info.token,
            title: info.title,
            description: info.description,
            goal: info.goal,
            deadline: info.deadline,
            created_at: info.created_at,
            raised: stats.raised,
            donor_count: stats.donor_count,
            donation_count: stats.donation_count,
            open: stats.open,
        })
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
    /// * `InvalidAmount` if `amount` is 0 or negative.
    /// * `Overflow` if adding `amount` to the campaign total would overflow `i128`.
    /// * `TextTooLong` if `memo` is too long.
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
        if amount <= 0 {
            return Err(DonationError::InvalidAmount);
        }
        if memo.len() > MAX_TEXT_LEN {
            return Err(DonationError::TextTooLong);
        }
        let info = Self::get_campaign_info(&env, campaign_id)?;
        let mut stats = Self::get_campaign_stats(&env, campaign_id)?;
        if !stats.open {
            return Err(DonationError::CampaignClosed);
        }
        if env.ledger().timestamp() > info.deadline {
            return Err(DonationError::CampaignExpired);
        }
        if donor == info.beneficiary {
            return Err(DonationError::SelfDonation);
        }

        TokenClient::new(&env, &info.token).transfer(&donor, &info.beneficiary, &amount);

        let total_key = DataKey::DonorTotal(campaign_id, donor.clone());
        let prev: i128 = env.storage().persistent().get(&total_key).unwrap_or(0);
        if prev == 0 {
            stats.donor_count += 1;
        }
        let new_total = prev.checked_add(amount).ok_or(DonationError::Overflow)?;
        env.storage().persistent().set(&total_key, &new_total);
        env.storage()
            .persistent()
            .extend_ttl(&total_key, TTL_THRESHOLD, TTL_EXTEND);

        let raised_before = stats.raised;
        stats.raised = stats
            .raised
            .checked_add(amount)
            .ok_or(DonationError::Overflow)?;
        stats.donation_count += 1;
        Self::put_campaign_stats(&env, campaign_id, &stats);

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
            raised: stats.raised,
            version: EVENT_SCHEMA_VERSION,
        }
        .publish(&env);
        if raised_before < info.goal && stats.raised >= info.goal {
            GoalReached {
                campaign_id,
                raised: stats.raised,
                goal: info.goal,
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
    /// given nothing.
    ///
    /// # Arguments
    /// * `campaign_id` - campaign id.
    /// * `donor` - donor address.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// None.
    ///
    /// # Events
    /// None.
    pub fn donor_total(env: Env, campaign_id: u32, donor: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::DonorTotal(campaign_id, donor))
            .unwrap_or(0)
    }

    // -- Campaign URI -----------------------------------------------------

    /// Store or replace a metadata URI for the campaign.
    ///
    /// The URI may point to an image, an IPFS document, or any URL the app
    /// can resolve. The contract does not validate the content.
    ///
    /// # Arguments
    /// * `caller` - must be the current campaign creator.
    /// * `id` - campaign id.
    /// * `uri` - up to 200 bytes.
    ///
    /// # Auth
    /// The creator must sign.
    ///
    /// # Errors
    /// * `CampaignNotFound` if no campaign has `id`.
    /// * `Unauthorized` if `caller` is not the creator.
    /// * `TextTooLong` if `uri` exceeds 200 bytes.
    ///
    /// # Events
    /// * `campaign_uri_set`, with the campaign id as its topic.
    pub fn set_campaign_uri(
        env: Env,
        caller: Address,
        id: u32,
        uri: String,
    ) -> Result<(), DonationError> {
        caller.require_auth();
        let info = Self::get_campaign_info(&env, id)?;
        if caller != info.creator {
            return Err(DonationError::Unauthorized);
        }
        if uri.len() > MAX_URI_LEN {
            return Err(DonationError::TextTooLong);
        }
        let key = DataKey::CampaignUri(id);
        env.storage().persistent().set(&key, &uri);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        CampaignUriSet {
            campaign_id: id,
            uri,
            version: EVENT_SCHEMA_VERSION,
        }
        .publish(&env);
        Ok(())
    }

    /// Returns the metadata URI for a campaign, or `None` if none has been set.
    ///
    /// # Arguments
    /// * `id` - campaign id.
    ///
    /// # Auth
    /// None, read only.
    ///
    /// # Errors
    /// None.
    ///
    /// # Events
    /// None.
    pub fn campaign_uri(env: Env, id: u32) -> Option<String> {
        env.storage().persistent().get(&DataKey::CampaignUri(id))
    }

    // -- Creator transfer -------------------------------------------------

    /// Propose a new creator for a campaign. Only the current creator may call
    /// this. The transfer is not complete until the proposed address calls
    /// `accept_creator`.
    ///
    /// # Arguments
    /// * `caller` - must be the current campaign creator.
    /// * `id` - campaign id.
    /// * `new_creator` - address being proposed as the new creator.
    ///
    /// # Auth
    /// The current creator must sign.
    ///
    /// # Errors
    /// * `CampaignNotFound` if no campaign has `id`.
    /// * `Unauthorized` if `caller` is not the current creator.
    ///
    /// # Events
    /// None.
    pub fn propose_creator(
        env: Env,
        caller: Address,
        id: u32,
        new_creator: Address,
    ) -> Result<(), DonationError> {
        caller.require_auth();
        let info = Self::get_campaign_info(&env, id)?;
        if caller != info.creator {
            return Err(DonationError::Unauthorized);
        }
        let key = DataKey::PendingCreator(id);
        env.storage().persistent().set(&key, &new_creator);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        Ok(())
    }

    /// Accept a pending creator transfer. Only the address that was proposed
    /// by the current creator may call this.
    ///
    /// # Arguments
    /// * `new_creator` - the address accepting the transfer; must match the
    ///   pending proposal.
    /// * `id` - campaign id.
    ///
    /// # Auth
    /// `new_creator` must sign.
    ///
    /// # Errors
    /// * `CampaignNotFound` if no campaign has `id`.
    /// * `Unauthorized` if there is no pending proposal or `new_creator` does
    ///   not match it.
    ///
    /// # Events
    /// * `creator_transferred`, with the campaign id as its topic.
    pub fn accept_creator(env: Env, new_creator: Address, id: u32) -> Result<(), DonationError> {
        new_creator.require_auth();
        let mut info = Self::get_campaign_info(&env, id)?;
        let pending_key = DataKey::PendingCreator(id);
        let pending: Address = env
            .storage()
            .persistent()
            .get(&pending_key)
            .ok_or(DonationError::Unauthorized)?;
        if new_creator != pending {
            return Err(DonationError::Unauthorized);
        }
        let old_creator = info.creator.clone();
        info.creator = new_creator.clone();
        Self::put_campaign_info(&env, &info);
        env.storage().persistent().remove(&pending_key);
        CreatorTransferred {
            campaign_id: id,
            old_creator,
            new_creator,
            version: EVENT_SCHEMA_VERSION,
        }
        .publish(&env);
        Ok(())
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

    fn get_campaign_info(env: &Env, id: u32) -> Result<CampaignInfo, DonationError> {
        let key = DataKey::CampaignInfo(id);
        let info: CampaignInfo = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(DonationError::CampaignNotFound)?;
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        Ok(info)
    }

    fn get_campaign_stats(env: &Env, id: u32) -> Result<CampaignStats, DonationError> {
        let key = DataKey::CampaignStats(id);
        let stats: CampaignStats = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(DonationError::CampaignNotFound)?;
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
        Ok(stats)
    }

    fn put_campaign_info(env: &Env, info: &CampaignInfo) {
        let key = DataKey::CampaignInfo(info.id);
        env.storage().persistent().set(&key, info);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
    }

    fn put_campaign_stats(env: &Env, id: u32, stats: &CampaignStats) {
        let key = DataKey::CampaignStats(id);
        env.storage().persistent().set(&key, stats);
        env.storage()
            .persistent()
            .extend_ttl(&key, TTL_THRESHOLD, TTL_EXTEND);
    }
}
