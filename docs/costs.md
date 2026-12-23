# Storage and fee costs

The contract stores each campaign, receipt, donor total, and allowed token in
a separate persistent entry. The estimates below describe the cost of
extending one entry by a full 30 days (518,400 ledgers); actual transaction
fees also include execution, ledger I/O, events, transaction size, and
inclusion fees.

## Persistent entry estimates

| Entry | Approximate key and value size | Estimated rent for 30 days |
|---|---:|---:|
| `Campaign(id)` | about 560 bytes with short title and description; varies with text | about 2,017,167 stroops (0.2017167 XLM) |
| `Receipt(id)` | about 300 bytes with an empty memo; memo adds bytes | about 1,080,625 stroops (0.1080625 XLM), plus about 3,602 stroops per memo byte |
| `DonorTotal(campaign_id, donor)` | about 145 bytes | about 522,303 stroops (0.0522303 XLM) |
| `AllowedToken(token)` | about 125 bytes | about 450,261 stroops (0.0450261 XLM) |
| `CreatorCampaign(creator, n)`, `DonorCampaign(donor, n)` and their count keys | about 130 bytes each | about 468,271 stroops (0.0468271 XLM) each |

These are approximate serialized key-and-value sizes, not exact measurements
of each live ledger entry. Campaign size varies with its title and
description (up to 80 and 280 bytes); receipt size varies with its memo (up
to 280 bytes). Rent is estimated from the testnet's effective rate of 8,645
stroops per KiB, a persistent-rent denominator of 1,215, and the formula:

```text
ceil(entry_bytes * rent_rate_per_KiB * extension_ledgers
     / (1024 * persistent_rent_denominator))
```

The rate and TTL settings were read from testnet on 2026-12-21 under Protocol
30. At that snapshot, the minimum TTL for a new persistent entry was 120,960
ledgers (about 7 days). This contract requests a 30-day target only when an
entry has less than one day (17,280 ledgers) remaining; a new entry therefore
starts at the network minimum rather than immediately being charged for a
30-day extension. The estimates above model a full 518,400-ledger extension
and exclude the fixed fee for writing the TTL record and all other
transaction resources. Network settings can change; check
[current resource limits and fees](https://developers.stellar.org/docs/networks/resource-limits-fees#read-the-current-settings)
and the [Soroban rent fee model](https://developers.stellar.org/docs/learn/fundamentals/fees-resource-limits-metering#rent)
before budgeting.

## Measured testnet transactions

These successful transactions show the total fee actually charged for one
`create_campaign` call and one `donate` call. Fees are in stroops (1 XLM =
10,000,000 stroops) and are historical observations, not fixed prices.

| Call | Date (UTC) | Protocol | Fee charged | Transaction |
|---|---|---:|---:|---|
| `create_campaign` | 2026-10-08 | 29 | 402,432 stroops (0.0402432 XLM) | [View transaction](https://stellar.expert/explorer/testnet/tx/d679f187fe7a98c3eee896c943f1f8bbbe1b411ad30322d7d07130915fdd2340) |
| `donate` | 2026-12-07 | 30 | 18,452,145 stroops (1.8452145 XLM) | [View transaction](https://stellar.expert/explorer/testnet/tx/a90210a37b845293cd6ed85103069396b0be7edbe4dd2bc6dadc3e6963c8e7cd) |

The transaction fee includes more than storage rent, and these samples ran
under different protocol versions. Use transaction simulation and the
network's current settings for a current estimate; do not treat these
measurements as a quote.
