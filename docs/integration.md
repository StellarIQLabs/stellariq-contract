# App integration guide

How a client builds, signs and confirms a donation against the `donations`
contract. The reference implementation is `apps/web/src/lib/donations.ts` in
`stellariq-app`.

## 1. Contract addresses

| Network | Donations contract | Accepted token |
|---|---|---|
| testnet | `CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX` | native XLM SAC `CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC` |

The machine readable record is `deployments/testnet-donations.json`. Read the
id from there or from configuration. Do not hard code it in more than one place.

## 2. Donation flow

```
read campaign  ─►  build donate tx  ─►  simulate (prepareTransaction)
                                              │
                   wallet signs  ◄────────────┘
                        │
                   sendTransaction ─► poll getTransaction ─► SUCCESS: return value is receipt id
```

1. **Read the campaign** with `get_campaign(id)` (simulation only) or from the
   app API. Check `open` and `deadline` before showing the form.
2. **Build** an `invokeHostFunction` operation calling `donate` with:

   | Arg | ScVal type | Notes |
   |---|---|---|
   | `donor` | Address | the signing wallet |
   | `campaign_id` | u32 | |
   | `amount` | i128 | in the token's smallest unit (stroops for XLM, 7 decimals) |
   | `memo` | String | at most 280 bytes, may be empty |

3. **Simulate** with `rpc.Server.prepareTransaction`. Simulation fills in the
   footprint and resource fee and surfaces contract errors before the donor
   signs anything.
4. **Sign** with the donor's wallet. The donor authorizes both the `donate`
   call and the nested token `transfer`, which simulation records for you.
   There is no separate approve step.
5. **Submit and poll.** On `SUCCESS` the return value is the receipt id (u64).
   On `FAILED` no funds moved, because the transfer and the receipt are in the
   same invocation.

## 3. Error handling

Contract errors come back as `Error(Contract, #N)`. Map them to messages the
donor can act on:

| Code | Meaning | Suggested message |
|---|---|---|
| 4 | Paused | Donations are paused for maintenance |
| 5 | InvalidAmount | Enter an amount above zero |
| 8 | CampaignNotFound | This campaign does not exist |
| 9 | CampaignClosed | This campaign is closed |
| 10 | CampaignExpired | This campaign has ended |
| 11 | TextTooLong | Shorten the message to 280 characters |
| 13 | SelfDonation | The beneficiary cannot donate to their own campaign |

A balance shortfall fails inside the token contract, not the donations
contract, so it does not have a `DonationError` code. Issue #19 tracks a
dedicated error for it.

## 4. Reading data

| Need | Call |
|---|---|
| One campaign | `get_campaign(id)` |
| Number of campaigns | `campaign_count()` |
| One receipt | `get_receipt(id)` |
| Total a donor gave to a campaign | `donor_total(campaign_id, donor)` |
| Paused flag | `is_paused()` |

For lists, history and statistics use the app API
(`/v1/campaigns`, `/v1/campaigns/:id/donations`, `/v1/receipts/:id`), which is
fed by the indexer. Contract reads are best for confirming one value.

## 5. Checklist

- Amounts are converted with integer math (no floats) before building the tx.
- The network passphrase comes from `getNetwork()`, not a constant.
- The memo is trimmed to 280 bytes, measured in UTF-8 bytes rather than characters.
- The receipt link points to `https://stellar.expert/explorer/<network>/tx/<hash>`.
