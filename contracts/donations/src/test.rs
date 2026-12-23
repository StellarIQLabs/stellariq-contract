use super::*;
use soroban_sdk::Event as _;
use soroban_sdk::{
    testutils::{Address as _, Events as _, Ledger},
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
