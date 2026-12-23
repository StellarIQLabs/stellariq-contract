# Donations contract

`contracts/donations` is the core of StellarIQ Give. It lets a charity open a
fundraising campaign and lets anyone donate to it with full on-chain
transparency.

- **Testnet:** `CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX`
  ([stellar.expert](https://stellar.expert/explorer/testnet/contract/CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX))
- **Accepted token (demo):** native XLM SAC `CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC`

## How it works

1. A campaign is created with a beneficiary wallet, the token it accepts, a
   goal and a deadline. The token must be on the admin's allowlist, which
   starts with native XLM.
2. A donor calls `donate`. The token moves from the donor **directly** to the
   beneficiary inside the same transaction. Donations are accepted at the
   deadline timestamp itself; only timestamps strictly greater than the
   deadline are rejected. The contract never holds funds.
3. The contract updates the campaign totals, stores a `Receipt` and emits a
   `donation_made` event that the app and indexer read.

## Entry points

| Function | Auth | Notes |
|---|---|---|
| `__constructor(admin)` | deployer | runs once at deploy |
| `create_campaign(creator, beneficiary, token, title, description, goal, deadline)` | creator | returns campaign id |
| `donate(donor, campaign_id, amount, memo)` | donor | returns receipt id |
| `donate_many(donor, gifts, memo)` | donor | 1 to 5 `(campaign_id, amount)` gifts, all or nothing; returns receipt ids |
| `close_campaign(caller, id)` | creator or admin | stops new donations |
| `set_paused(paused)` | admin | emergency stop |
| `allow_token(token)` | admin | lets new campaigns use `token` |
| `disallow_token(token)` | admin | blocks new campaigns with `token`; existing ones are unaffected |
| `set_campaign_uri(caller, id, uri)` | creator | stores or replaces a metadata URI (max 200 bytes) |
| `propose_creator(caller, id, new_creator)` | current creator | step 1 of two-step creator transfer |
| `accept_creator(new_creator, id)` | proposed address | step 2; completes the transfer |
| `get_campaign`, `campaign_count`, `get_receipt`, `receipt_count`, `donor_total`, `campaign_uri`, `is_paused`, `is_token_allowed`, `admin_address` | none | read only |
| `get_campaign`, `campaign_count`, `get_receipt`, `receipt_count`, `donor_total`, `is_paused`, `is_token_allowed`, `admin_address` | none | read only |
| `campaign_totals(ids)` | none | read only; `(id, raised, donor_count, open)` for up to 50 ids, unknown ids skipped |
| `get_campaign`, `campaign_count`, `get_receipt`, `receipt_count`, `donor_total`, `is_paused`, `is_token_allowed`, `admin_address` | none | read only; `donor_total` fails with `CampaignNotFound` for an unknown campaign |
| `campaigns_by_creator(creator, start, limit)`, `donor_campaigns(donor, start, limit)` | none | read only; paged campaign ids, `limit` capped at 50 |

## Events

| Event | Topics | Data |
|---|---|---|
| `campaign_created` | `campaign_id` | creator, beneficiary, token, goal, deadline, version |
| `donation_made` | `campaign_id`, `donor` | receipt_id, amount, raised, version |
| `campaign_closed` | `campaign_id` | raised, version |
| `goal_reached` | `campaign_id` | raised, goal, version (once, on the donation that meets the goal) |
| `token_allowed` | `token` | version |
| `token_disallowed` | `token` | version |
| `campaign_uri_set` | `campaign_id` | uri, version |
| `creator_transferred` | `campaign_id` | old_creator, new_creator, version |

## Restoring archived campaigns and receipts

Campaigns and receipts that go untouched for about 30 days are archived, and
reads of them fail until they are restored. Restore one with:

```sh
STELLAR_SOURCE_ACCOUNT=<your stellar keys identity> \
  ./scripts/restore.sh testnet campaign 1     # or: receipt 1
```

The script shows the ledger key and the contract it will restore, then asks
for confirmation before it submits. The identity pays the fee.

## Create a campaign from the CLI

A campaign needs a beneficiary wallet, a token on the allowlist (native XLM is
allowed from the start), a goal in the token's smallest unit and a deadline.
This walkthrough uses two testnet identities: `me` opens the campaign and
`charity` receives the donations. Testnet only.

```sh
ID=CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX
XLM=CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC
stellar keys generate me --network testnet --fund
stellar keys generate charity --network testnet --fund

# Deadline 30 days from now, as a Unix timestamp in seconds.
DEADLINE=$(( $(date +%s) + 30 * 24 * 60 * 60 ))

CAMPAIGN_ID=$(stellar contract invoke --id $ID --network testnet --source me -- \
  create_campaign \
  --creator $(stellar keys address me) \
  --beneficiary $(stellar keys address charity) \
  --token $XLM \
  --title "Test campaign" \
  --description "Testnet example, not a real fundraiser." \
  --goal 1000000000 \
  --deadline $DEADLINE)
echo "campaign id: $CAMPAIGN_ID"

# Read the campaign back. `open` should be true and `raised` should be 0.
stellar contract invoke --id $ID --network testnet --source me --send=no -- \
  get_campaign --id $CAMPAIGN_ID
stellar contract invoke --id $ID --network testnet --source me --send=no -- \
  campaign_count
```

`--goal 1000000000` is 100 XLM, because XLM has 7 decimal places. The title
can be up to 80 bytes and the description up to 280 bytes. If the call fails,
the error names the cause, for example `TokenNotAllowed` or `InvalidDeadline`.
The [error codes](architecture.md#6-errors) list every value.

When the campaign is finished, close it with the creator's identity:

```sh
./scripts/close.sh testnet me $CAMPAIGN_ID
```

## Try it from the CLI

```sh
ID=CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX
stellar keys generate me --network testnet --fund
stellar contract invoke --id $ID --network testnet --source me -- \
  donate --donor $(stellar keys address me) --campaign_id 1 \
  --amount 100000000 --memo "hello from the CLI"
stellar contract invoke --id $ID --network testnet --source me --send=no -- get_campaign --id 1
```
