use super::*;
use soroban_sdk::Event as _;
use soroban_sdk::{
    testutils::{
        storage::Instance as _, storage::Persistent as _, Address as _, Events as _, Ledger,
    },
    token::{StellarAssetClient, TokenClient},
    Address, Env, String,
};

struct Fixture {
    env: Env,
    client: DonationsClient<'static>,
    id: Address,
    admin: Address,
    charity: Address,
    donor: Address,
    token: Address,
}

fn setup() -> Fixture {
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);

    let admin = Address::generate(&env);
    let charity = Address::generate(&env);
    let donor = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    StellarAssetClient::new(&env, &token).mint(&donor, &1_000_000);

    let id = env.register(Donations, (admin.clone(),));
    let client = DonationsClient::new(&env, &id);
    client.allow_token(&token);

    Fixture {
        env,
        client,
        id,
        admin,
        charity,
        donor,
        token,
    }
}

fn open_campaign(f: &Fixture) -> u32 {
    f.client.create_campaign(
        &f.admin,
        &f.charity,
        &f.token,
        &String::from_str(&f.env, "Clean water for Kano"),
        &String::from_str(&f.env, "Boreholes for three rural schools"),
        &500_000,
        &10_000,
    )
}

#[test]
fn constructor_sets_admin() {
    let f = setup();
    assert_eq!(f.client.admin_address(), f.admin);
    assert!(!f.client.is_paused());
}

#[test]
fn create_campaign_assigns_sequential_ids() {
    let f = setup();
    assert_eq!(open_campaign(&f), 1);
    assert_eq!(open_campaign(&f), 2);
    assert_eq!(f.client.campaign_count(), 2);
    let c = f.client.get_campaign(&1);
    assert_eq!(c.beneficiary, f.charity);
    assert_eq!(c.raised, 0);
    assert!(c.open);
}

#[test]
fn create_campaign_validates_input() {
    let f = setup();
    let title = String::from_str(&f.env, "Food bank");
    let desc = String::from_str(&f.env, "");
    assert_eq!(
        f.client
            .try_create_campaign(&f.admin, &f.charity, &f.token, &title, &desc, &0, &10_000),
        Err(Ok(DonationError::InvalidGoal))
    );
    assert_eq!(
        f.client
            .try_create_campaign(&f.admin, &f.charity, &f.token, &title, &desc, &10, &999),
        Err(Ok(DonationError::InvalidDeadline))
    );
    let empty = String::from_str(&f.env, "");
    assert_eq!(
        f.client
            .try_create_campaign(&f.admin, &f.charity, &f.token, &empty, &desc, &10, &10_000),
        Err(Ok(DonationError::TextTooLong))
    );
}

#[test]
fn donate_sends_funds_directly_to_beneficiary() {
    let f = setup();
    let id = open_campaign(&f);
    let memo = String::from_str(&f.env, "in memory of grandma");
    let receipt = f.client.donate(&f.donor, &id, &25_000, &memo);
    assert_eq!(receipt, 1);

    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.charity), 25_000);
    assert_eq!(token.balance(&f.donor), 975_000);
    assert_eq!(token.balance(&f.client.address), 0);

    let c = f.client.get_campaign(&id);
    assert_eq!(c.raised, 25_000);
    assert_eq!(c.donor_count, 1);
    assert_eq!(c.donation_count, 1);

    let r = f.client.get_receipt(&receipt);
    assert_eq!(r.donor, f.donor);
    assert_eq!(r.amount, 25_000);
    assert_eq!(r.memo, memo);
}

#[test]
fn repeat_donor_counted_once() {
    let f = setup();
    let id = open_campaign(&f);
    let memo = String::from_str(&f.env, "");
    f.client.donate(&f.donor, &id, &100, &memo);
    f.client.donate(&f.donor, &id, &200, &memo);
    let c = f.client.get_campaign(&id);
    assert_eq!(c.donor_count, 1);
    assert_eq!(c.donation_count, 2);
    assert_eq!(f.client.donor_total(&id, &f.donor), 300);
    assert_eq!(f.client.receipt_count(), 2);
}

#[test]
fn creator_can_donate_to_own_campaign() {
    let f = setup();
    let creator = Address::generate(&f.env);
    StellarAssetClient::new(&f.env, &f.token).mint(&creator, &1_000);
    let id = f.client.create_campaign(
        &creator,
        &f.charity,
        &f.token,
        &String::from_str(&f.env, "School books"),
        &String::from_str(&f.env, ""),
        &500_000,
        &10_000,
    );

    // Only the beneficiary is blocked from donating.
    let memo = String::from_str(&f.env, "");
    f.client.donate(&creator, &id, &1_000, &memo);

    let c = f.client.get_campaign(&id);
    assert_eq!(c.creator, creator);
    assert_eq!(c.raised, 1_000);
    assert_eq!(c.donor_count, 1);
    assert_eq!(f.client.donor_total(&id, &creator), 1_000);
    assert_eq!(
        TokenClient::new(&f.env, &f.token).balance(&f.charity),
        1_000
    );
}

#[test]
fn donate_rejects_bad_requests() {
    let f = setup();
    let id = open_campaign(&f);
    let memo = String::from_str(&f.env, "");
    assert_eq!(
        f.client.try_donate(&f.donor, &id, &0, &memo),
        Err(Ok(DonationError::InvalidAmount))
    );
    assert_eq!(
        f.client.try_donate(&f.donor, &99, &10, &memo),
        Err(Ok(DonationError::CampaignNotFound))
    );
    assert_eq!(
        f.client.try_donate(&f.charity, &id, &10, &memo),
        Err(Ok(DonationError::SelfDonation))
    );
}

#[test]
fn donate_after_deadline_fails() {
    let f = setup();
    let id = open_campaign(&f);
    f.env.ledger().set_timestamp(10_001);
    assert_eq!(
        f.client
            .try_donate(&f.donor, &id, &10, &String::from_str(&f.env, "")),
        Err(Ok(DonationError::CampaignExpired))
    );
}

#[test]
fn closed_campaign_rejects_donations() {
    let f = setup();
    let id = open_campaign(&f);
    f.client.close_campaign(&f.admin, &id);
    assert!(!f.client.get_campaign(&id).open);
    assert_eq!(
        f.client
            .try_donate(&f.donor, &id, &10, &String::from_str(&f.env, "")),
        Err(Ok(DonationError::CampaignClosed))
    );
    assert_eq!(
        f.client.try_close_campaign(&f.admin, &id),
        Err(Ok(DonationError::CampaignClosed))
    );
}

#[test]
fn stranger_cannot_close_campaign() {
    let f = setup();
    let id = open_campaign(&f);
    let stranger = Address::generate(&f.env);
    assert_eq!(
        f.client.try_close_campaign(&stranger, &id),
        Err(Ok(DonationError::Unauthorized))
    );
}

#[test]
fn pause_blocks_donations() {
    let f = setup();
    let id = open_campaign(&f);
    f.client.set_paused(&true);
    assert!(f.client.is_paused());
    assert_eq!(
        f.client
            .try_donate(&f.donor, &id, &10, &String::from_str(&f.env, "")),
        Err(Ok(DonationError::Paused))
    );
}

#[test]
fn unpausing_restores_donations() {
    let f = setup();
    let id = open_campaign(&f);
    let memo = String::from_str(&f.env, "");

    assert!(!f.client.is_paused());
    f.client.set_paused(&true);
    assert!(f.client.is_paused());
    assert_eq!(
        f.client.try_donate(&f.donor, &id, &10, &memo),
        Err(Ok(DonationError::Paused))
    );

    f.client.set_paused(&false);
    assert!(!f.client.is_paused());
    assert_eq!(f.client.donate(&f.donor, &id, &10, &memo), 1);
    assert_eq!(f.client.get_campaign(&id).raised, 10);
    assert_eq!(f.client.receipt_count(), 1);
}

/// Minimal SEP-41 token that never overflows a balance, so a donation can
/// push `campaign.raised` right up to `i128::MAX` and exercise `checked_add`.
#[soroban_sdk::contract]
struct UnlimitedToken;

#[soroban_sdk::contractimpl]
impl UnlimitedToken {
    pub fn transfer(_env: Env, _from: Address, _to: Address, _amount: i128) {}
}

#[test]
fn overflowing_campaign_total_is_rejected_without_changing_state() {
    let f = setup();
    let token = f.env.register(UnlimitedToken, ());
    f.client.allow_token(&token);
    let id = f.client.create_campaign(
        &f.admin,
        &f.charity,
        &token,
        &String::from_str(&f.env, "Huge goal"),
        &String::from_str(&f.env, ""),
        &i128::MAX,
        &10_000,
    );
    let first_donor = Address::generate(&f.env);
    let second_donor = Address::generate(&f.env);
    let memo = String::from_str(&f.env, "");
    let first = i128::MAX - 10;

    assert_eq!(f.client.donate(&first_donor, &id, &first, &memo), 1);

    // raised + 11 overflows i128::MAX.
    assert_eq!(
        f.client.try_donate(&second_donor, &id, &11, &memo),
        Err(Ok(DonationError::InvalidAmount))
    );

    let c = f.client.get_campaign(&id);
    assert_eq!(c.raised, first);
    assert_eq!(c.donation_count, 1);
    assert_eq!(c.donor_count, 1);
    assert_eq!(f.client.receipt_count(), 1);
    assert_eq!(f.client.donor_total(&id, &second_donor), 0);
}

// -- Token allowlist ------------------------------------------------------

fn new_token(f: &Fixture) -> Address {
    f.env
        .register_stellar_asset_contract_v2(f.admin.clone())
        .address()
}

fn create_with_token(f: &Fixture, token: &Address) -> Result<u32, DonationError> {
    match f.client.try_create_campaign(
        &f.admin,
        &f.charity,
        token,
        &String::from_str(&f.env, "Clean water for Kano"),
        &String::from_str(&f.env, ""),
        &500_000,
        &10_000,
    ) {
        Ok(Ok(id)) => Ok(id),
        Err(Ok(e)) => Err(e),
        other => panic!("unexpected result: {other:?}"),
    }
}

#[test]
fn create_campaign_rejects_token_not_on_allowlist() {
    let f = setup();
    let other = new_token(&f);
    assert!(!f.client.is_token_allowed(&other));
    assert_eq!(
        create_with_token(&f, &other),
        Err(DonationError::TokenNotAllowed)
    );
    assert_eq!(f.client.campaign_count(), 0);
}

#[test]
fn allow_token_enables_campaigns_and_emits_event() {
    let f = setup();
    let other = new_token(&f);

    f.client.allow_token(&other);
    let expected = TokenAllowed {
        token: other.clone(),
        version: EVENT_SCHEMA_VERSION,
    }
    .to_xdr(&f.env, &f.id);
    assert_eq!(
        f.env.events().all().filter_by_contract(&f.id).events(),
        [expected]
    );

    assert!(f.client.is_token_allowed(&other));
    assert_eq!(create_with_token(&f, &other), Ok(1));
}

#[test]
fn disallow_token_blocks_new_campaigns_only() {
    let f = setup();
    let existing = open_campaign(&f);

    f.client.disallow_token(&f.token);
    let expected = TokenDisallowed {
        token: f.token.clone(),
        version: EVENT_SCHEMA_VERSION,
    }
    .to_xdr(&f.env, &f.id);
    assert_eq!(
        f.env.events().all().filter_by_contract(&f.id).events(),
        [expected]
    );

    assert!(!f.client.is_token_allowed(&f.token));
    assert_eq!(
        create_with_token(&f, &f.token),
        Err(DonationError::TokenNotAllowed)
    );

    // A campaign created before the change still accepts donations.
    f.client
        .donate(&f.donor, &existing, &1_000, &String::from_str(&f.env, ""));
    assert_eq!(f.client.get_campaign(&existing).raised, 1_000);
}

#[test]
fn allowlist_changes_require_admin_auth() {
    let f = setup();
    let other = new_token(&f);

    f.client.allow_token(&other);
    assert_eq!(f.env.auths()[0].0, f.admin);

    f.client.disallow_token(&other);
    assert_eq!(f.env.auths()[0].0, f.admin);
}

#[test]
fn stranger_cannot_change_allowlist() {
    let env = Env::default();
    let admin = Address::generate(&env);
    let token = env
        .register_stellar_asset_contract_v2(admin.clone())
        .address();
    let id = env.register(Donations, (admin,));
    let client = DonationsClient::new(&env, &id);

    // No auth is mocked, so the admin signature is missing.
    assert!(client.try_allow_token(&token).is_err());
    assert!(client.try_disallow_token(&token).is_err());
    assert!(!client.is_token_allowed(&token));
}

// -- Goal reached -----------------------------------------------------------

fn goal_events(f: &Fixture) -> usize {
    let goal_topic = soroban_sdk::xdr::ScVal::Symbol("goal_reached".try_into().unwrap());
    f.env
        .events()
        .all()
        .filter_by_contract(&f.id)
        .events()
        .iter()
        .filter(|e| match &e.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => v0.topics.first() == Some(&goal_topic),
        })
        .count()
}

fn give(f: &Fixture, campaign: u32, amount: i128) {
    f.client
        .donate(&f.donor, &campaign, &amount, &String::from_str(&f.env, ""));
}

#[test]
fn goal_reached_fires_on_exact_goal() {
    let f = setup();
    let id = open_campaign(&f); // goal 500_000

    give(&f, id, 499_999);
    assert_eq!(goal_events(&f), 0);

    give(&f, id, 1);
    let expected = GoalReached {
        campaign_id: id,
        raised: 500_000,
        goal: 500_000,
        version: EVENT_SCHEMA_VERSION,
    }
    .to_xdr(&f.env, &f.id);
    let events = f.env.events().all().filter_by_contract(&f.id);
    assert_eq!(events.events().last(), Some(&expected));
    assert_eq!(goal_events(&f), 1);
}

#[test]
fn goal_reached_fires_once_on_overshoot() {
    let f = setup();
    let id = open_campaign(&f);

    give(&f, id, 700_000);
    let expected = GoalReached {
        campaign_id: id,
        raised: 700_000,
        goal: 500_000,
        version: EVENT_SCHEMA_VERSION,
    }
    .to_xdr(&f.env, &f.id);
    let events = f.env.events().all().filter_by_contract(&f.id);
    assert_eq!(events.events().last(), Some(&expected));

    // Later donations to a funded campaign do not repeat the event.
    give(&f, id, 10);
    assert_eq!(goal_events(&f), 0);
    assert_eq!(f.client.get_campaign(&id).raised, 700_010);
}

// -- Error codes -------------------------------------------------------------

#[test]
fn error_codes_are_stable() {
    // Apps map simulation errors by number. Changing any of these breaks them.
    let expected = [
        (DonationError::AlreadyInitialized, 1),
        (DonationError::NotInitialized, 2),
        (DonationError::Unauthorized, 3),
        (DonationError::Paused, 4),
        (DonationError::InvalidAmount, 5),
        (DonationError::InvalidGoal, 6),
        (DonationError::InvalidDeadline, 7),
        (DonationError::CampaignNotFound, 8),
        (DonationError::CampaignClosed, 9),
        (DonationError::CampaignExpired, 10),
        (DonationError::TextTooLong, 11),
        (DonationError::ReceiptNotFound, 12),
        (DonationError::SelfDonation, 13),
        (DonationError::TokenNotAllowed, 14),
        (DonationError::InvalidText, 15),
        (DonationError::InvalidBatchSize, 16),
        (DonationError::BeneficiaryIsToken, 15),
        (DonationError::Overflow, 16),
    ];
    for (error, code) in expected {
        assert_eq!(error as u32, code, "{error:?} must stay #{code}");
    }
}

#[test]
fn empty_memo_is_accepted_and_stored() {
    let f = setup();
    let id = open_campaign(&f);
    let memo = String::from_str(&f.env, "");
    let receipt = f.client.donate(&f.donor, &id, &1_000, &memo);

    let r = f.client.get_receipt(&receipt);
    assert_eq!(r.memo, memo);
    assert_eq!(r.amount, 1_000);
}

#[test]
fn empty_description_is_accepted() {
    let f = setup();
    let id = f.client.create_campaign(
        &f.admin,
        &f.charity,
        &f.token,
        &String::from_str(&f.env, "No description campaign"),
        &String::from_str(&f.env, ""),
        &500_000,
        &10_000,
    );

    let c = f.client.get_campaign(&id);
    assert_eq!(c.description, String::from_str(&f.env, ""));
    assert!(c.open);
}

#[test]
fn fresh_contract_starts_with_zero_counts() {
    let f = setup();
    assert_eq!(f.client.campaign_count(), 0);
    assert_eq!(f.client.receipt_count(), 0);
    assert!(!f.client.is_paused());
}

#[test]
fn create_campaign_rejects_beneficiary_equal_to_token() {
    let f = setup();
    // Using the token address as the beneficiary must be rejected.
    assert_eq!(
        f.client.try_create_campaign(
            &f.admin,
            &f.token, // beneficiary == token
            &f.token,
            &String::from_str(&f.env, "Bad campaign"),
            &String::from_str(&f.env, ""),
            &100_000,
            &10_000,
        ),
        Err(Ok(DonationError::BeneficiaryIsToken))
    );
    assert_eq!(f.client.campaign_count(), 0);
}

#[test]
fn donor_total_is_per_campaign() {
    let f = setup();

    // Create two campaigns.
    let id1 = open_campaign(&f);
    let id2 = open_campaign(&f);

    // Donor gives only to campaign 1.
    let memo = String::from_str(&f.env, "");
    f.client.donate(&f.donor, &id1, &300, &memo);

    // Totals are campaign-scoped.
    assert_eq!(f.client.donor_total(&id1, &f.donor), 300);
    assert_eq!(f.client.donor_total(&id2, &f.donor), 0);

    // donor_count on each campaign reflects only its own donors.
    assert_eq!(f.client.get_campaign(&id1).donor_count, 1);
    assert_eq!(f.client.get_campaign(&id2).donor_count, 0);

    // Now donate to campaign 2 as well.
    f.client.donate(&f.donor, &id2, &500, &memo);

    assert_eq!(f.client.donor_total(&id1, &f.donor), 300);
    assert_eq!(f.client.donor_total(&id2, &f.donor), 500);
    assert_eq!(f.client.get_campaign(&id1).donor_count, 1);
    assert_eq!(f.client.get_campaign(&id2).donor_count, 1);
}

#[test]
fn admin_can_close_campaign_it_did_not_create() {
    let f = setup();

    // A campaign created by a different address.
    let creator = Address::generate(&f.env);
    let id = f.client.create_campaign(
        &creator,
        &f.charity,
        &f.token,
        &String::from_str(&f.env, "Creator campaign"),
        &String::from_str(&f.env, ""),
        &100_000,
        &10_000,
    );

    // Admin (not the creator) closes the campaign.
    f.client.close_campaign(&f.admin, &id);

    // campaign_closed was published.
    let expected = CampaignClosed {
        campaign_id: id,
        raised: 0,
        version: EVENT_SCHEMA_VERSION,
    }
    .to_xdr(&f.env, &f.id);
    assert_eq!(
        f.env
            .events()
            .all()
            .filter_by_contract(&f.id)
            .events()
            .last(),
        Some(&expected)
    );

    // Further donations fail with CampaignClosed.
    assert!(!f.client.get_campaign(&id).open);
    assert_eq!(
        f.client
            .try_donate(&f.donor, &id, &10, &String::from_str(&f.env, "")),
        Err(Ok(DonationError::CampaignClosed))
    );
}

#[test]
fn pause_does_not_block_close_or_reads() {
    let f = setup();
    let id = open_campaign(&f);

    // Donate once so there is a receipt and a non-zero total.
    let memo = String::from_str(&f.env, "");
    f.client.donate(&f.donor, &id, &1_000, &memo);

    // Pause the contract.
    f.client.set_paused(&true);
    assert!(f.client.is_paused());

    // donate fails while paused.
    assert_eq!(
        f.client.try_donate(&f.donor, &id, &10, &memo),
        Err(Ok(DonationError::Paused))
    );

    // close_campaign still works while paused.
    f.client.close_campaign(&f.admin, &id);
    assert!(!f.client.get_campaign(&id).open);

    // Read-only views are unaffected by the pause flag.
    let c = f.client.get_campaign(&id);
    assert_eq!(c.raised, 1_000);
    assert_eq!(f.client.campaign_count(), 1);
    let r = f.client.get_receipt(&1);
    assert_eq!(r.amount, 1_000);
}

#[test]
fn donate_returns_overflow_on_raised_overflow() {
    // To test the Overflow path we need raised to be near i128::MAX without
    // the beneficiary's SAC balance also overflowing (the SAC would throw its
    // own error first at the same threshold).  We use a minimal mock token
    // whose transfer always succeeds so that only the contract's checked_add
    // can return None.
    let env = Env::default();
    env.mock_all_auths();
    env.ledger().set_timestamp(1_000);

    let admin = Address::generate(&env);
    let charity = Address::generate(&env);
    let donor = Address::generate(&env);

    let mock_token = env.register(MockToken, ());

    let contract_id = env.register(Donations, (admin.clone(),));
    let client = DonationsClient::new(&env, &contract_id);
    client.allow_token(&mock_token);

    let id = client.create_campaign(
        &admin,
        &charity,
        &mock_token,
        &String::from_str(&env, "Overflow test"),
        &String::from_str(&env, ""),
        &i128::MAX,
        &10_000,
    );

    // i128::MAX is odd. Two donations of (i128::MAX / 2) each bring raised to
    // i128::MAX - 1.  The mock token does not enforce balance limits.
    let half = i128::MAX / 2;
    client.donate(&donor, &id, &half, &String::from_str(&env, ""));
    client.donate(&donor, &id, &half, &String::from_str(&env, ""));

    // Adding 2 more wraps past i128::MAX.
    assert_eq!(
        client.try_donate(&donor, &id, &2, &String::from_str(&env, "")),
        Err(Ok(DonationError::Overflow))
    );
}

// -- Campaign URI ---------------------------------------------------------

#[test]
fn set_campaign_uri_stores_and_emits_event() {
    let f = setup();
    let id = open_campaign(&f);
    let uri = String::from_str(&f.env, "https://example.com/campaign/1.json");

    // No URI yet.
    assert!(f.client.campaign_uri(&id).is_none());

    f.client.set_campaign_uri(&f.admin, &id, &uri);

    // Event was published (checked before any subsequent contract read).
    let expected = CampaignUriSet {
        campaign_id: id,
        uri: uri.clone(),
        version: EVENT_SCHEMA_VERSION,
    }
    .to_xdr(&f.env, &f.id);
    assert_eq!(
        f.env
            .events()
            .all()
            .filter_by_contract(&f.id)
            .events()
            .last(),
        Some(&expected)
    );

    // URI is stored.
    assert_eq!(f.client.campaign_uri(&id), Some(uri));
}

#[test]
fn set_campaign_uri_only_creator_can_set() {
    let f = setup();
    let id = open_campaign(&f);
    let uri = String::from_str(&f.env, "https://example.com/meta.json");
    let stranger = Address::generate(&f.env);
    assert_eq!(
        f.client.try_set_campaign_uri(&stranger, &id, &uri),
        Err(Ok(DonationError::Unauthorized))
    );
}

#[test]
fn set_campaign_uri_rejects_overlong_uri() {
    let f = setup();
    let id = open_campaign(&f);
    // 201 bytes of 'a'.
    let long: String = String::from_str(
        &f.env,
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    );
    assert_eq!(
        f.client.try_set_campaign_uri(&f.admin, &id, &long),
        Err(Ok(DonationError::TextTooLong))
    );
}

#[test]
fn set_campaign_uri_creator_can_update() {
    let f = setup();
    let id = open_campaign(&f);
    let uri1 = String::from_str(&f.env, "https://example.com/v1.json");
    let uri2 = String::from_str(&f.env, "https://example.com/v2.json");
    f.client.set_campaign_uri(&f.admin, &id, &uri1);
    f.client.set_campaign_uri(&f.admin, &id, &uri2);
    assert_eq!(f.client.campaign_uri(&id), Some(uri2));
}

// -- Creator transfer -----------------------------------------------------

#[test]
fn propose_and_accept_creator_transfers_ownership() {
    let f = setup();
    let creator = Address::generate(&f.env);
    let id = f.client.create_campaign(
        &creator,
        &f.charity,
        &f.token,
        &String::from_str(&f.env, "Transfer test"),
        &String::from_str(&f.env, ""),
        &100_000,
        &10_000,
    );

    let new_creator = Address::generate(&f.env);
    f.client.propose_creator(&creator, &id, &new_creator);

    // Not complete yet — old creator is still the creator.
    assert_eq!(f.client.get_campaign(&id).creator, creator);

    f.client.accept_creator(&new_creator, &id);

    // creator_transferred event was published (checked before any subsequent read).
    let expected = CreatorTransferred {
        campaign_id: id,
        old_creator: creator,
        new_creator: new_creator.clone(),
        version: EVENT_SCHEMA_VERSION,
    }
    .to_xdr(&f.env, &f.id);
    assert_eq!(
        f.env
            .events()
            .all()
            .filter_by_contract(&f.id)
            .events()
            .last(),
        Some(&expected)
    );

    // After accept the creator is updated.
    assert_eq!(f.client.get_campaign(&id).creator, new_creator);
}

#[test]
fn stranger_cannot_propose_creator() {
    let f = setup();
    let id = open_campaign(&f);
    let stranger = Address::generate(&f.env);
    let new_creator = Address::generate(&f.env);
    assert_eq!(
        f.client.try_propose_creator(&stranger, &id, &new_creator),
        Err(Ok(DonationError::Unauthorized))
    );
}

#[test]
fn wrong_address_cannot_accept_creator() {
    let f = setup();
    let creator = Address::generate(&f.env);
    let id = f.client.create_campaign(
        &creator,
        &f.charity,
        &f.token,
        &String::from_str(&f.env, "Accept test"),
        &String::from_str(&f.env, ""),
        &100_000,
        &10_000,
    );
    let proposed = Address::generate(&f.env);
    let impostor = Address::generate(&f.env);
    f.client.propose_creator(&creator, &id, &proposed);

    // A different address cannot accept.
    assert_eq!(
        f.client.try_accept_creator(&impostor, &id),
        Err(Ok(DonationError::Unauthorized))
    );
    // Original creator is unchanged.
    assert_eq!(f.client.get_campaign(&id).creator, creator);
}

#[test]
fn accept_without_proposal_fails() {
    let f = setup();
    let id = open_campaign(&f);
    let stranger = Address::generate(&f.env);
    assert_eq!(
        f.client.try_accept_creator(&stranger, &id),
        Err(Ok(DonationError::Unauthorized))
    );
}

#[soroban_sdk::contract]
struct MockToken;

#[soroban_sdk::contractimpl]
impl MockToken {
    pub fn transfer(_env: Env, _from: Address, _to: Address, _amount: i128) {}
    pub fn balance(_env: Env, _id: Address) -> i128 {
        0
    }
}

#[soroban_sdk::contract]
struct DonorContract;

#[soroban_sdk::contractimpl]
impl DonorContract {}

#[test]
fn contract_account_can_donate() {
    let f = setup();
    let donor_contract = f.env.register(DonorContract, ());
    StellarAssetClient::new(&f.env, &f.token).mint(&donor_contract, &5_000);

    let id = open_campaign(&f);
    let receipt = f.client.donate(
        &donor_contract,
        &id,
        &2_000,
        &String::from_str(&f.env, "from contract"),
    );

    let r = f.client.get_receipt(&receipt);
    assert_eq!(r.donor, donor_contract);
    assert_eq!(r.amount, 2_000);
    assert_eq!(
        TokenClient::new(&f.env, &f.token).balance(&f.charity),
        2_000
    );
}

fn gifts(env: &Env, list: &[(u32, i128)]) -> soroban_sdk::Vec<(u32, i128)> {
    soroban_sdk::Vec::from_slice(env, list)
}

fn open_campaign_for(f: &Fixture, beneficiary: &Address, goal: i128) -> u32 {
    f.client.create_campaign(
        &f.admin,
        beneficiary,
        &f.token,
        &String::from_str(&f.env, "Shelter"),
        &String::from_str(&f.env, ""),
        &goal,
fn open_campaign_by(f: &Fixture, creator: &Address) -> u32 {
    f.client.create_campaign(
        creator,
        &f.charity,
        &f.token,
        &String::from_str(&f.env, "School meals"),
        &String::from_str(&f.env, ""),
        &1_000,
        &10_000,
    )
}

fn donation_events(f: &Fixture) -> usize {
    let topic = soroban_sdk::xdr::ScVal::Symbol("donation_made".try_into().unwrap());
    f.env
        .events()
        .all()
        .filter_by_contract(&f.id)
        .events()
        .iter()
        .filter(|e| match &e.body {
            soroban_sdk::xdr::ContractEventBody::V0(v0) => v0.topics.first() == Some(&topic),
        })
        .count()
}

#[test]
fn donate_many_records_each_gift_with_its_own_receipt() {
    let f = setup();
    let other = Address::generate(&f.env);
    let c1 = open_campaign(&f);
    let c2 = open_campaign_for(&f, &other, 300);
    let memo = String::from_str(&f.env, "split gift");

    let receipts = f.client.donate_many(
        &f.donor,
        &gifts(&f.env, &[(c1, 100), (c2, 300), (c1, 50)]),
        &memo,
    );
    assert_eq!(receipts, soroban_sdk::Vec::from_slice(&f.env, &[1, 2, 3]));
    assert_eq!(f.client.receipt_count(), 3);

    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.charity), 150);
    assert_eq!(token.balance(&other), 300);
    assert_eq!(token.balance(&f.donor), 1_000_000 - 450);
    assert_eq!(token.balance(&f.id), 0);

    let r = f.client.get_receipt(&2);
    assert_eq!(
        (r.campaign_id, r.amount, r.donor.clone()),
        (c2, 300, f.donor.clone())
    );
    assert_eq!(r.memo, memo);
    assert_eq!(f.client.get_receipt(&3).campaign_id, c1);

    let first = f.client.get_campaign(&c1);
    assert_eq!(
        (first.raised, first.donor_count, first.donation_count),
        (150, 1, 2)
    );
    assert_eq!(f.client.donor_total(&c1, &f.donor), 150);
}

#[test]
fn donate_many_publishes_events_for_every_gift() {
    let f = setup();
    let other = Address::generate(&f.env);
    let c1 = open_campaign(&f);
    let c2 = open_campaign_for(&f, &other, 300);
    f.client.donate_many(
        &f.donor,
        &gifts(&f.env, &[(c1, 100), (c2, 300)]),
        &String::from_str(&f.env, ""),
    );
    assert_eq!(donation_events(&f), 2);
    // The second gift meets c2's goal.
    assert_eq!(goal_events(&f), 1);
}

#[test]
fn donate_many_is_all_or_nothing() {
    let f = setup();
    let c1 = open_campaign(&f);
    let c2 = open_campaign(&f);
    f.client.close_campaign(&f.admin, &c2);
    let memo = String::from_str(&f.env, "");

    let cases = [
        (
            gifts(&f.env, &[(c1, 100), (c2, 100)]),
            DonationError::CampaignClosed,
        ),
        (
            gifts(&f.env, &[(c1, 100), (99, 100)]),
            DonationError::CampaignNotFound,
        ),
        (
            gifts(&f.env, &[(c1, 100), (c1, 0)]),
            DonationError::InvalidAmount,
        ),
    ];
    for (batch, expected) in cases {
        assert_eq!(
            f.client.try_donate_many(&f.donor, &batch, &memo),
            Err(Ok(expected))
        );
    }

    // The valid first gift of each batch was rolled back with the rest.
    let token = TokenClient::new(&f.env, &f.token);
    assert_eq!(token.balance(&f.donor), 1_000_000);
    assert_eq!(token.balance(&f.charity), 0);
    assert_eq!(f.client.receipt_count(), 0);
    assert_eq!(f.client.get_campaign(&c1).raised, 0);
    assert_eq!(f.client.donor_total(&c1, &f.donor), 0);
}

#[test]
fn donate_many_runs_the_donate_checks() {
    let f = setup();
    let c1 = open_campaign(&f);
    let memo = String::from_str(&f.env, "");
    // The beneficiary cannot give to its own campaign.
    StellarAssetClient::new(&f.env, &f.token).mint(&f.charity, &1_000);
    assert_eq!(
        f.client
            .try_donate_many(&f.charity, &gifts(&f.env, &[(c1, 10)]), &memo),
        Err(Ok(DonationError::SelfDonation))
    );
    // Memo checks apply.
    let bad_memo = String::from_str(&f.env, "line\nbreak");
    assert_eq!(
        f.client
            .try_donate_many(&f.donor, &gifts(&f.env, &[(c1, 10)]), &bad_memo),
        Err(Ok(DonationError::InvalidText))
    );
    // Expired campaigns are rejected.
    f.env.ledger().set_timestamp(10_001);
    assert_eq!(
        f.client
            .try_donate_many(&f.donor, &gifts(&f.env, &[(c1, 10)]), &memo),
        Err(Ok(DonationError::CampaignExpired))
    );
    // Paused contract rejects the whole batch.
    f.env.ledger().set_timestamp(1_000);
    f.client.set_paused(&true);
    assert_eq!(
        f.client
            .try_donate_many(&f.donor, &gifts(&f.env, &[(c1, 10)]), &memo),
        Err(Ok(DonationError::Paused))
    );
}

#[test]
fn donate_many_rejects_empty_and_oversized_batches() {
    let f = setup();
    let id = open_campaign(&f);
    let memo = String::from_str(&f.env, "");
    assert_eq!(
        f.client
            .try_donate_many(&f.donor, &gifts(&f.env, &[]), &memo),
        Err(Ok(DonationError::InvalidBatchSize))
    );
    let too_many = gifts(&f.env, &[(id, 1); MAX_GIFTS as usize + 1]);
    assert_eq!(
        f.client.try_donate_many(&f.donor, &too_many, &memo),
        Err(Ok(DonationError::InvalidBatchSize))
    );
    assert_eq!(f.client.receipt_count(), 0);
}

#[test]
fn donate_many_requires_donor_auth() {
    let f = setup();
    let id = open_campaign(&f);
    f.client.donate_many(
        &f.donor,
        &gifts(&f.env, &[(id, 5)]),
        &String::from_str(&f.env, ""),
    );
    let auths = f.env.auths();
    assert_eq!(auths.len(), 1);
    assert_eq!(auths[0].0, f.donor);
}

#[test]
fn donate_many_budget_at_the_cap() {
    extern crate std;
    // Stellar Mainnet per-transaction limits, as snapshotted by soroban-sdk 27
    // (`InvocationResourceLimits::mainnet()`, 2026-07-10). The SDK also
    // enforces these on every test invocation, so the call below would fail
    // if it went over.
    const MAX_INSTRUCTIONS: i64 = 400_000_000;
    const MAX_MEM_BYTES: i64 = 41_943_040;
    const MAX_WRITE_ENTRIES: u32 = 200;
    const MAX_LEDGER_ENTRIES: u32 = 400;
    const MAX_WRITE_BYTES: u32 = 132_096;
    const MAX_EVENTS_BYTES: u32 = 16_384;

    let f = setup();
    let memo = String::from_str(&f.env, "a memo stored on every one of the five receipts");
    // Five distinct campaigns and beneficiaries, all first-time gifts that
    // each reach the goal: the most storage and events a capped call writes.
    let mut batch = soroban_sdk::Vec::new(&f.env);
    for _ in 0..MAX_GIFTS {
        let beneficiary = Address::generate(&f.env);
        batch.push_back((open_campaign_for(&f, &beneficiary, 1_000), 1_000));
    }
    assert_eq!(batch.len(), MAX_GIFTS);

    f.client.donate_many(&f.donor, &batch, &memo);
    let used = f.env.cost_estimate().resources();
    let entries = used.disk_read_entries + used.memory_read_entries + used.write_entries;
    std::println!(
        "donate_many x{MAX_GIFTS}: {} instructions, {} mem bytes, {} write entries, \
         {entries} ledger entries, {} write bytes, {} event bytes",
        used.instructions,
        used.mem_bytes,
        used.write_entries,
        used.write_bytes,
        used.contract_events_size_bytes,
    );
    assert!(used.instructions < MAX_INSTRUCTIONS);
    assert!(used.mem_bytes < MAX_MEM_BYTES);
    assert!(used.write_entries <= MAX_WRITE_ENTRIES);
    assert!(entries <= MAX_LEDGER_ENTRIES);
    assert!(used.write_bytes <= MAX_WRITE_BYTES);
    assert!(used.contract_events_size_bytes <= MAX_EVENTS_BYTES);
    assert_eq!(f.client.receipt_count(), MAX_GIFTS as u64);
}

#[test]
fn control_characters_are_rejected_in_text_fields() {
    let f = setup();
    let ok = String::from_str(&f.env, "Food bank");
    let empty = String::from_str(&f.env, "");
    let create = |title: &String, desc: &String| {
        f.client
            .try_create_campaign(&f.admin, &f.charity, &f.token, title, desc, &10, &10_000)
    };
    for bad in [
        "tab\there",
        "new\nline",
        "bell\u{7}",
        "nul\0",
        "esc\u{1b}[31m",
        "del\u{7f}",
        "cr\r",
    ] {
        let bad = String::from_str(&f.env, bad);
        assert_eq!(create(&bad, &empty), Err(Ok(DonationError::InvalidText)));
        assert_eq!(
            f.client.try_donate(&f.donor, &1, &5, &bad),
            Err(Ok(DonationError::InvalidText))
        );
    }
    for bad in ["tab\there", "bell\u{7}", "nul\0", "del\u{7f}", "cr\r\n"] {
        let bad = String::from_str(&f.env, bad);
        assert_eq!(create(&ok, &bad), Err(Ok(DonationError::InvalidText)));
    }
    assert_eq!(f.client.campaign_count(), 0);
}

#[test]
fn newline_is_allowed_only_in_the_description() {
    let f = setup();
    let id = f.client.create_campaign(
        &f.admin,
        &f.charity,
        &f.token,
        &String::from_str(&f.env, "Winter coats"),
        &String::from_str(&f.env, "Line one\nLine two\n\nLine four"),
        &10,
        &10_000,
    );
    assert_eq!(
        f.client.get_campaign(&id).description,
        String::from_str(&f.env, "Line one\nLine two\n\nLine four")
    );
}

#[test]
fn normal_utf8_text_still_passes() {
    let f = setup();
    let title = String::from_str(&f.env, "Café für Kinder 🎒 – São Paulo");
    let desc = String::from_str(
        &f.env,
        "Ñandú, naïve, Ελληνικά, 日本語, emoji 🙏🏽 and symbols: ~!@#$%^&*()",
    );
    let id = f
        .client
        .create_campaign(&f.admin, &f.charity, &f.token, &title, &desc, &10, &10_000);
    assert_eq!(f.client.get_campaign(&id).title, title);
    let memo = String::from_str(&f.env, "Merci beaucoup ❤️ — ¡gracias!");
    let r = f.client.donate(&f.donor, &id, &5, &memo);
    assert_eq!(f.client.get_receipt(&r).memo, memo);
}

#[test]
fn length_is_checked_before_content() {
    let f = setup();
    let long_bad = String::from_str(&f.env, &"\n".repeat(MAX_TITLE_LEN as usize + 1));
    let desc = String::from_str(&f.env, "");
    assert_eq!(
        f.client
            .try_create_campaign(&f.admin, &f.charity, &f.token, &long_bad, &desc, &10, &10_000),
        Err(Ok(DonationError::TextTooLong))
    );
}

#[test]
fn campaign_totals_returns_known_campaigns_in_order() {
    let f = setup();
    let c1 = open_campaign(&f);
    let c2 = open_campaign(&f);
    give(&f, c2, 40);
    give(&f, c2, 60);
    f.client.close_campaign(&f.admin, &c1);

    let totals = f
        .client
        .campaign_totals(&soroban_sdk::Vec::from_slice(&f.env, &[c2, 77, c1, 0, c2]));
    assert_eq!(
        totals,
        soroban_sdk::Vec::from_slice(
            &f.env,
            &[(c2, 100, 1, true), (c1, 0, 0, false), (c2, 100, 1, true)]
        )
    );
    assert_eq!(
        f.client
            .campaign_totals(&soroban_sdk::Vec::from_slice(&f.env, &[])),
        soroban_sdk::Vec::new(&f.env)
    );
}

#[test]
fn campaign_totals_caps_ids() {
    let f = setup();
    let id = open_campaign(&f);
    let at_cap = soroban_sdk::Vec::from_slice(&f.env, &[id; MAX_TOTALS_IDS as usize]);
    assert_eq!(f.client.campaign_totals(&at_cap).len(), MAX_TOTALS_IDS);
    let over = soroban_sdk::Vec::from_slice(&f.env, &[id; MAX_TOTALS_IDS as usize + 1]);
    assert_eq!(
        f.client.try_campaign_totals(&over),
        Err(Ok(DonationError::InvalidBatchSize))
    );
fn ids(env: &Env, list: &[u32]) -> soroban_sdk::Vec<u32> {
    soroban_sdk::Vec::from_slice(env, list)
}

#[test]
fn donor_total_rejects_unknown_campaign() {
    let f = setup();
    assert_eq!(
        f.client.try_donor_total(&1, &f.donor),
        Err(Ok(DonationError::CampaignNotFound))
    );
    let id = open_campaign(&f);
    assert_eq!(
        f.client.try_donor_total(&(id + 1), &f.donor),
        Err(Ok(DonationError::CampaignNotFound))
    );
}

#[test]
fn donor_total_is_zero_for_real_campaign_without_gifts() {
    let f = setup();
    let id = open_campaign(&f);
    assert_eq!(f.client.donor_total(&id, &f.donor), 0);
    give(&f, id, 700);
    assert_eq!(f.client.donor_total(&id, &f.donor), 700);
    let stranger = Address::generate(&f.env);
    assert_eq!(f.client.donor_total(&id, &stranger), 0);
}

#[test]
fn campaigns_by_creator_lists_in_creation_order() {
    let f = setup();
    let alice = Address::generate(&f.env);
    let bob = Address::generate(&f.env);
    let a1 = open_campaign_by(&f, &alice);
    let b1 = open_campaign_by(&f, &bob);
    let a2 = open_campaign_by(&f, &alice);
    let a3 = open_campaign_by(&f, &alice);

    assert_eq!(
        f.client.campaigns_by_creator(&alice, &0, &10),
        ids(&f.env, &[a1, a2, a3])
    );
    assert_eq!(
        f.client.campaigns_by_creator(&bob, &0, &10),
        ids(&f.env, &[b1])
    );
    let nobody = Address::generate(&f.env);
    assert_eq!(f.client.campaigns_by_creator(&nobody, &0, &10).len(), 0);
}

#[test]
fn campaigns_by_creator_pages() {
    let f = setup();
    let alice = Address::generate(&f.env);
    let created = [(); 5].map(|_| open_campaign_by(&f, &alice));

    assert_eq!(
        f.client.campaigns_by_creator(&alice, &0, &2),
        ids(&f.env, &created[0..2])
    );
    assert_eq!(
        f.client.campaigns_by_creator(&alice, &2, &2),
        ids(&f.env, &created[2..4])
    );
    assert_eq!(
        f.client.campaigns_by_creator(&alice, &4, &2),
        ids(&f.env, &created[4..5])
    );
    assert_eq!(f.client.campaigns_by_creator(&alice, &5, &2).len(), 0);
    assert_eq!(
        f.client
            .campaigns_by_creator(&alice, &u32::MAX, &u32::MAX)
            .len(),
        0
    );
    assert_eq!(f.client.campaigns_by_creator(&alice, &0, &0).len(), 0);
}

/// Writes `count` ids (1, 2, ...) straight into an index, so the cap can be
/// tested without creating dozens of campaigns.
fn seed_index(f: &Fixture, count_key: DataKey, item_key: impl Fn(u32) -> DataKey, count: u32) {
    f.env.as_contract(&f.id, || {
        let store = f.env.storage().persistent();
        for n in 0..count {
            store.set(&item_key(n), &(n + 1));
        }
        store.set(&count_key, &count);
// -- Storage TTL -------------------------------------------------------------

#[test]
fn donate_extends_persistent_entry_ttls() {
    let f = setup();
    let id = open_campaign(&f);
    let receipt = f
        .client
        .donate(&f.donor, &id, &1_000, &String::from_str(&f.env, ""));

    f.env.as_contract(&f.id, || {
        let storage = f.env.storage().persistent();
        assert!(
            storage.get_ttl(&DataKey::Campaign(id)) >= TTL_EXTEND,
            "campaign TTL must be extended to at least {TTL_EXTEND}"
        );
        assert!(
            storage.get_ttl(&DataKey::Receipt(receipt)) >= TTL_EXTEND,
            "receipt TTL must be extended to at least {TTL_EXTEND}"
        );
        assert!(
            storage.get_ttl(&DataKey::DonorTotal(id, f.donor.clone())) >= TTL_EXTEND,
            "donor total TTL must be extended to at least {TTL_EXTEND}"
        );
    });
}

#[test]
fn campaigns_by_creator_caps_limit() {
    let f = setup();
    let alice = Address::generate(&f.env);
    let total = MAX_PAGE_LIMIT + 3;
    seed_index(
        &f,
        DataKey::CreatorCampaignCount(alice.clone()),
        |n| DataKey::CreatorCampaign(alice.clone(), n),
        total,
    );
    let page = f.client.campaigns_by_creator(&alice, &0, &u32::MAX);
    assert_eq!(page.len(), MAX_PAGE_LIMIT);
    assert_eq!(page.get(0), Some(1));
    assert_eq!(page.get(MAX_PAGE_LIMIT - 1), Some(MAX_PAGE_LIMIT));
    let page = f
        .client
        .campaigns_by_creator(&alice, &0, &(MAX_PAGE_LIMIT + 1));
    assert_eq!(page.len(), MAX_PAGE_LIMIT);
    let rest = f
        .client
        .campaigns_by_creator(&alice, &MAX_PAGE_LIMIT, &u32::MAX);
    assert_eq!(rest, ids(&f.env, &[total - 2, total - 1, total]));
}

#[test]
fn donor_campaigns_lists_each_campaign_once() {
    let f = setup();
    let c1 = open_campaign(&f);
    let c2 = open_campaign(&f);
    let c3 = open_campaign(&f);
    give(&f, c2, 10);
    give(&f, c1, 10);
    give(&f, c2, 10);
    give(&f, c1, 10);
    give(&f, c2, 10);

    assert_eq!(
        f.client.donor_campaigns(&f.donor, &0, &10),
        ids(&f.env, &[c2, c1])
    );
    give(&f, c3, 10);
    assert_eq!(
        f.client.donor_campaigns(&f.donor, &0, &10),
        ids(&f.env, &[c2, c1, c3])
    );
    let stranger = Address::generate(&f.env);
    assert_eq!(f.client.donor_campaigns(&stranger, &0, &10).len(), 0);
}

#[test]
fn donor_campaigns_pages() {
    let f = setup();
    let campaigns = [(); 4].map(|_| open_campaign(&f));
    for id in campaigns {
        give(&f, id, 1);
    }
    assert_eq!(
        f.client.donor_campaigns(&f.donor, &0, &3),
        ids(&f.env, &campaigns[0..3])
    );
    assert_eq!(
        f.client.donor_campaigns(&f.donor, &3, &3),
        ids(&f.env, &campaigns[3..4])
    );
    assert_eq!(f.client.donor_campaigns(&f.donor, &4, &3).len(), 0);
    assert_eq!(f.client.donor_campaigns(&f.donor, &0, &0).len(), 0);
}

#[test]
fn donor_campaigns_caps_limit() {
    let f = setup();
    let total = MAX_PAGE_LIMIT + 2;
    seed_index(
        &f,
        DataKey::DonorCampaignCount(f.donor.clone()),
        |n| DataKey::DonorCampaign(f.donor.clone(), n),
        total,
    );
    let first = f.client.donor_campaigns(&f.donor, &0, &u32::MAX);
    assert_eq!(first.len(), MAX_PAGE_LIMIT);
    assert_eq!(first.get(0), Some(1));
    let rest = f
        .client
        .donor_campaigns(&f.donor, &MAX_PAGE_LIMIT, &MAX_PAGE_LIMIT);
    assert_eq!(rest, ids(&f.env, &[total - 1, total]));
}

#[test]
fn index_entries_get_the_same_ttl_as_other_persistent_keys() {
    let f = setup();
    let id = open_campaign(&f);
    give(&f, id, 10);
    use soroban_sdk::testutils::storage::Persistent as _;
    f.env.as_contract(&f.id, || {
        let store = f.env.storage().persistent();
        let campaign_ttl = store.get_ttl(&DataKey::Campaign(id));
        for key in [
            DataKey::DonorCampaignCount(f.donor.clone()),
            DataKey::DonorCampaign(f.donor.clone(), 0),
            DataKey::CreatorCampaignCount(f.admin.clone()),
            DataKey::CreatorCampaign(f.admin.clone(), 0),
            DataKey::DonorTotal(id, f.donor.clone()),
        ] {
            assert_eq!(store.get_ttl(&key), campaign_ttl);
        }
        assert_eq!(campaign_ttl, TTL_EXTEND);
fn create_campaign_extends_instance_ttl() {
    let f = setup();
    // Advance past the constructor's TTL threshold so the extension triggers.
    f.env.ledger().set_sequence_number(505_000);
    let id = open_campaign(&f);
    assert_eq!(id, 1);

    f.env.as_contract(&f.id, || {
        let ttl = f.env.storage().instance().get_ttl();
        assert!(
            ttl >= TTL_EXTEND,
            "instance TTL must be extended to at least {TTL_EXTEND}, got {ttl}"
        );
    });
}
