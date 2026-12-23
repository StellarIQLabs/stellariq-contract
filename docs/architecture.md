# Contract architecture

StellarIQ Give has one on-chain component: the `donations` contract in
`contracts/donations`. This document explains where it sits in the system,
what it stores and why it is built the way it is.

## 1. System context

```
stellariq-app (web + API)        stellariq-contract         stellariq-data
  donor wallet signs tx  ───────► donations contract ─────► indexer reads events
          ▲                          (Soroban)                    │
          │                                                       │
          └──────────── campaign totals, receipts, history ◄──────┘
```

| Concern | Owner |
|---|---|
| Campaign state, donation accounting, receipts | `donations` contract (this repo) |
| Building and signing transactions | `stellariq-app` and the donor's wallet |
| History, search, per-donor views, statistics | `stellariq-data` indexer, served by the app API |

The contract never calls an off-chain service. If the app or the indexer is
down, donations still work from any Soroban client, such as `stellar contract
invoke`.

## 2. Design rules

1. **Non-custodial.** `donate` moves tokens from the donor to the beneficiary
   with a single SEP-41 `transfer` in the same invocation. The contract has no
   balance and no withdraw function, so there is nothing to drain.
2. **Every donation leaves a receipt.** A `Receipt` is stored under a global,
   sequential id and a `donation_made` event is published. The app links each
   receipt to the transaction on Stellar Expert.
3. **Admin is set at deploy time.** `__constructor(admin)` runs inside the
   deploy transaction, so no one can initialize the contract first.
4. **Small surface.** There are four write paths (`create_campaign`,
   `donate`, `donate_many`, `close_campaign`) plus the admin pause.
   `donate_many` runs the same per-gift code as `donate`, so it adds no new
   accounting rules. Each new one is a new
   thing to audit, so features are added only when the app needs them.

## 3. Storage

| Key | Storage | Value | Notes |
|---|---|---|---|
| `Admin` | instance | `Address` | set by the constructor |
| `Paused` | instance | `bool` | blocks new campaigns and donations |
| `CampaignCount` | instance | `u32` | last campaign id, ids start at 1 |
| `ReceiptCount` | instance | `u64` | last receipt id, ids start at 1 |
| `CampaignInfo(id)` | persistent | `CampaignInfo` | immutable details written once at creation |
| `CampaignStats(id)` | persistent | `CampaignStats` | mutable totals updated on every donation |
| `CampaignUri(id)` | persistent | `String` | optional metadata URI, set by the creator |
| `PendingCreator(id)` | persistent | `Address` | proposed new creator awaiting acceptance |
| `Receipt(id)` | persistent | `Receipt` | written once, never changed |
| `DonorTotal(campaign, donor)` | persistent | `i128` | used to count unique donors |
| `AllowedToken(token)` | persistent | `bool` | tokens new campaigns may use |
| `CreatorCampaignCount(creator)` | persistent | `u32` | how many campaigns `creator` opened |
| `CreatorCampaign(creator, n)` | persistent | `u32` | id of the `n`-th (0-based) campaign `creator` opened |
| `DonorCampaignCount(donor)` | persistent | `u32` | how many distinct campaigns `donor` gave to |
| `DonorCampaign(donor, n)` | persistent | `u32` | id of the `n`-th (0-based) campaign `donor` first gave to |

The last four keys back the `campaigns_by_creator` and `donor_campaigns`
views. Their storage cost:

- `create_campaign` writes one `CreatorCampaign` entry and rewrites the
  creator's count, so each campaign adds one small entry, plus one count entry
  the first time an address creates a campaign.
- `donate` writes one `DonorCampaign` entry and rewrites the donor's count only
  on a donor's first gift to a campaign (the same moment `donor_count` grows).
  Repeat gifts to the same campaign add nothing.
- Each of these entries is about 130 bytes of key and value, a little smaller
  than a `DonorTotal` entry, which is about 0.047 XLM of rent for a 30-day
  extension at the rates in [`costs.md`](costs.md).
- Reads are paged and capped at 50 ids (`MAX_PAGE_LIMIT`), so one view call
  reads at most 51 entries however long the list grows.

> **Storage layout change (introduced with #41):** `Campaign` is now stored as two separate entries — `CampaignInfo` (immutable fields) and `CampaignStats` (mutable totals) — so `donate` only reads and writes the small stats entry. `get_campaign` reconstructs the flat `Campaign` struct that clients already use. This is a **breaking storage change**: existing deployments must be redeployed or migrated; they cannot be upgraded in place.

TTL: the contract asks the network to extend instance storage and every
persistent entry it touches to 30 days (518,400 ledgers) when less than one
day (17,280 ledgers) remains. Newly written entries start at the network's
minimum persistent TTL, which can differ by network. Entries that are not
touched before their TTL expires are archived and must be restored before
use. Issue #9 tracks keeping receipts and campaigns live. To restore one
entry, use [`scripts/restore.sh`](../scripts/restore.sh), which builds the
ledger key and asks for confirmation before it submits. See
[`costs.md`](costs.md) for the current testnet TTL and rent estimates.

## 4. Campaign lifecycle

```
create_campaign ──► open ──► donate (repeat) ──► close_campaign ──► closed
                     │                                 ▲
                     └──── timestamp > deadline: donate fails with CampaignExpired
```

- Only the creator or the admin can close a campaign.
- Closing does not move funds, because the contract never held any.
- The deadline second is included: `donate` is accepted when the ledger
   timestamp equals the deadline and fails with `CampaignExpired` only when
   the timestamp is greater than the deadline. The campaign stays readable.

## 5. Donation sequence

A donation is one Soroban transaction. The sequence below shows who signs,
what the contract checks, where the tokens go and what gets recorded.

```mermaid
sequenceDiagram
    actor Donor
    participant Wallet as Donor wallet
    participant C as donations contract
    participant T as Token contract (SEP-41)
    actor B as Beneficiary
    participant I as Indexer

    Donor->>Wallet: choose campaign, amount and memo
    Wallet->>Wallet: sign the donor authorization
    Wallet->>C: donate(donor, campaign_id, amount, memo)
    Note over C: Checks: not paused, amount is positive, memo length, campaign open, not past deadline, donor is not the beneficiary
    C->>C: donor.require_auth()
    C->>T: transfer(donor, beneficiary, amount)
    T->>B: amount credited to beneficiary
    Note over C,T: The donor authorization covers this transfer, so the funds never pass through the contract
    C->>C: update campaign totals and donor total
    C->>C: store Receipt(receipt_id)
    C-->>C: publish donation_made
    opt total reaches the goal for the first time
        C-->>C: publish goal_reached
    end
    C-->>Wallet: receipt_id
    Note over Wallet,C: Any failed check or transfer reverts the whole transaction: no transfer, no receipt, no event
    I->>C: read events and receipts
```

## 6. Errors

`DonationError` values are part of the public interface. Clients match on the
number, so existing values are never renumbered.

| Code | Name | Raised by |
|---|---|---|
| 1 | AlreadyInitialized | reserved |
| 2 | NotInitialized | any call before the constructor ran |
| 3 | Unauthorized | `close_campaign` by someone other than creator or admin |
| 4 | Paused | `create_campaign`, `donate` while paused |
| 5 | InvalidAmount | `donate` with amount <= 0 |
| 6 | InvalidGoal | `create_campaign` with goal <= 0 |
| 7 | InvalidDeadline | `create_campaign` with a deadline not in the future |
| 8 | CampaignNotFound | unknown campaign id |
| 9 | CampaignClosed | `donate` or `close_campaign` on a closed campaign |
| 10 | CampaignExpired | `donate` when the ledger timestamp is greater than the deadline |
| 11 | TextTooLong | empty or long title, long description, memo, or URI |
| 12 | ReceiptNotFound | unknown receipt id |
| 13 | SelfDonation | donor is the campaign beneficiary |
| 14 | TokenNotAllowed | `create_campaign` with a token not on the allowlist |
| 15 | InvalidText | a control character in a title, description (newline allowed) or memo |
| 16 | InvalidBatchSize | `donate_many` with 0 or more than 5 gifts, `campaign_totals` with more than 50 ids |
| 15 | BeneficiaryIsToken | `create_campaign` when `beneficiary` equals `token` |
| 16 | Overflow | `donate` when adding `amount` to `raised` would overflow `i128` |

## 7. Related documents

- [`donations.md`](donations.md): entry points and a CLI walkthrough
- [`events.md`](events.md): event layout for indexers
- [`integration.md`](integration.md): building donation transactions from an app
- [`security-review.md`](security-review.md): threat model and open risks
- [`testnet-deployment.md`](testnet-deployment.md): the live testnet deployment
