# Donation events

The `donations` contract publishes three events. The indexer in
`stellariq-data` (`packages/protocols/src/donations.ts`) turns them into the
campaign and donation tables that the app reads.

## Layout

Events are declared with `#[contractevent]`:

- `topics[0]` is the event name as a `Symbol`.
- The fields marked `#[topic]` follow, in declaration order.
- All other fields arrive in the event data as a map keyed by field name.
- Every event carries `version` in its data. It is `EVENT_SCHEMA_VERSION`
  (currently `1`) and changes only when a field is removed or changes type.

Failed transactions publish nothing, so every event the indexer sees comes
from a call that succeeded.

## `campaign_created`

| Part | Field | Type |
|---|---|---|
| topic 0 | `"campaign_created"` | Symbol |
| topic 1 | `campaign_id` | u32 |
| data | `creator` | Address |
| data | `beneficiary` | Address |
| data | `token` | Address |
| data | `goal` | i128 |
| data | `deadline` | u64 (unix seconds) |
| data | `version` | u32 |

Title and description are not in the event to keep it small. Read them once
with `get_campaign(campaign_id)`.

## `donation_made`

| Part | Field | Type |
|---|---|---|
| topic 0 | `"donation_made"` | Symbol |
| topic 1 | `campaign_id` | u32 |
| topic 2 | `donor` | Address |
| data | `receipt_id` | u64 |
| data | `amount` | i128 |
| data | `raised` | i128 (campaign total after this donation) |
| data | `version` | u32 |

`receipt_id` is unique across all campaigns. `raised` lets an indexer that
missed earlier events still show the right total.

## `campaign_closed`

| Part | Field | Type |
|---|---|---|
| topic 0 | `"campaign_closed"` | Symbol |
| topic 1 | `campaign_id` | u32 |
| data | `raised` | i128 (final total) |
| data | `version` | u32 |

## `goal_reached`

| Part | Field | Type |
|---|---|---|
| topic 0 | `"goal_reached"` | Symbol |
| topic 1 | `campaign_id` | u32 |
| data | `raised` | i128 (total including the donation that met the goal) |
| data | `goal` | i128 |
| data | `version` | u32 |

Published right after the `donation_made` of the donation that takes `raised`
from below `goal` to at or above it. Because `raised` only grows, it is
published at most once per campaign.

## `token_allowed` and `token_disallowed`

| Part | Field | Type |
|---|---|---|
| topic 0 | `"token_allowed"` or `"token_disallowed"` | Symbol |
| topic 1 | `token` | Address |
| data | `version` | u32 |

Published when the admin changes which tokens new campaigns may use.

## `campaign_uri_set`

| Part | Field | Type |
|---|---|---|
| topic 0 | `"campaign_uri_set"` | Symbol |
| topic 1 | `campaign_id` | u32 |
| data | `uri` | String (up to 200 bytes) |
| data | `version` | u32 |

Published when the campaign creator stores or replaces the metadata URI via
`set_campaign_uri`. The URI typically points to an image or a JSON document
with the campaign's full story. The contract does not validate the content.

## `creator_transferred`

| Part | Field | Type |
|---|---|---|
| topic 0 | `"creator_transferred"` | Symbol |
| topic 1 | `campaign_id` | u32 |
| data | `old_creator` | Address |
| data | `new_creator` | Address |
| data | `version` | u32 |

Published when a two-step creator transfer completes, i.e. when the proposed
address calls `accept_creator`. The proposal step (`propose_creator`) does not
emit an event.

## Indexing rules

1. Subscribe to the contract id in `deployments/<network>-donations.json`.
2. Use `receipt_id` as the idempotency key for donations, so replaying a ledger
   range never double counts.
3. Treat `raised` in `donation_made` as authoritative for the campaign total.
4. Ignore event names you do not know. New events may be added without
   changing `version`.

## Example (CLI)

```sh
stellar events --network testnet \
  --id CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX \
  --start-ledger <recent ledger> --output pretty
```

For a quick look at recent events from a deployment record, use:

```sh
./scripts/events.sh testnet
./scripts/events.sh testnet 5000
```

The second argument is how many ledgers back to search; it defaults to 1000.
The helper starts at the corresponding recent ledger and prints decoded events
in the Stellar CLI's readable format, including the event name, campaign id,
and amount fields. The CLI/server event limit may truncate very busy ranges.

## Schema history

- v1 (2026-10-08): `campaign_created`, `donation_made`, `campaign_closed`.
- v1, additive: `token_allowed`, `token_disallowed`, `goal_reached`.
- v1, additive: `campaign_uri_set`, `creator_transferred`.
