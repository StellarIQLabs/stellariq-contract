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

**Giving to several campaigns at once.** `donate_many(donor, gifts, memo)`
takes 1 to 5 `(campaign_id, amount)` pairs (`Vec<(u32, i128)>`, each pair an
ScVal tuple of u32 and i128) and one memo stored on every receipt. The donor
signs once and pays one fee. Each gift goes through the same checks as
`donate` and gets its own receipt and events. If any gift fails, the whole
call reverts and nothing moves. On `SUCCESS` the return value is the list of
receipt ids, in the order of `gifts`.

## 3. Amounts, XLM and stroops

Contract amounts are `i128` values in the token's smallest unit. For native
XLM, that unit is the stroop: XLM has **7 decimal places**, so
`1 XLM = 10,000,000 stroops`. Convert an XLM amount to stroops before creating
the `amount` argument; do not send a human-readable XLM value directly.

Use integer arithmetic (or parse the input as a decimal string) throughout.
Floating-point numbers cannot represent many decimal fractions exactly, and
large integers can exceed the exact-integer range of common floating-point
types. A rounded conversion can therefore send a different amount than the
user entered. In JavaScript, keep the result as a `BigInt` and pass its exact
integer representation to the SDK's `i128` serializer—never convert it to a
`Number`.

For example, `12.3456789 XLM` is `123,456,789 stroops`:

$$
12 \times 10^7 + 3{,}456{,}789 = 123{,}456{,}789
$$

This string-based JavaScript conversion accepts up to 7 fractional digits,
pads shorter fractions with zeros, and rejects malformed or over-precision
input:

```js
function xlmToStroops(input) {
   if (!/^\d+(?:\.\d{1,7})?$/.test(input)) {
      throw new Error("Enter a non-negative XLM amount with at most 7 decimals");
   }

   const [whole, fraction = ""] = input.split(".");
   const stroops = BigInt(whole) * 10_000_000n
      + BigInt((fraction + "0000000").slice(0, 7));
   const maxI128 = (1n << 127n) - 1n;
   if (stroops > maxI128) throw new Error("Amount exceeds i128 range");
   return stroops;
}

xlmToStroops("12.3456789"); // 123456789n
```

For a donation, also reject zero; the contract requires a positive amount.
Apply the same smallest-unit conversion to other tokens using their own
decimal precision—do not assume every token has 7 decimals.

## 4. Error handling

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
| 15 | InvalidText | Remove line breaks, tabs and other control characters from the message |
| 16 | InvalidBatchSize | Give to between 1 and 5 campaigns at a time |

A balance shortfall fails inside the token contract, not the donations
contract, so it does not have a `DonationError` code. Issue #19 tracks a
dedicated error for it.

## 5. Reading data

| Need | Call |
|---|---|
| One campaign | `get_campaign(id)` |
| Number of campaigns | `campaign_count()` |
| One receipt | `get_receipt(id)` |
| Total a donor gave to a campaign | `donor_total(campaign_id, donor)` |
| Progress of many campaigns at once | `campaign_totals(ids)` |
| Paused flag | `is_paused()` |

**When to use `campaign_totals`.** A page that shows a progress bar for each
of many campaigns, such as the home page, needs only the running totals, not
the title, description or other fields. Instead of one `get_campaign`
simulation per card, simulate one `campaign_totals(ids)` call with the ids on
the page (at most 50; more fails with `InvalidBatchSize`, so split larger
pages). It returns `(id, raised, donor_count, open)` for each id that exists,
in the order given, and skips unknown ids instead of failing, so match results
by id rather than by position. `open` is the stored flag: also compare the
deadline from `get_campaign` (or the API) with the current time before
showing a campaign as accepting donations. Use `get_campaign` when you need
the full record for one campaign.
| Campaigns an account created | `campaigns_by_creator(creator, start, limit)` |
| Campaigns a wallet gave to ("My donations") | `donor_campaigns(donor, start, limit)` |
| Paused flag | `is_paused()` |

`donor_total` returns `0` only when the campaign exists and the donor has not
given to it. An unknown campaign id fails with `Error(Contract, #8)`
(`CampaignNotFound`), so a mistyped id is not shown as "gave nothing".

`campaigns_by_creator` and `donor_campaigns` return campaign ids, oldest
first, one page at a time:

- `start` is the 0-based position in the list and `limit` the page size.
  A `limit` above 50 (`MAX_PAGE_LIMIT`) is lowered to 50.
- To read everything, start at `0` and add the number of ids returned to
  `start` until a page comes back shorter than `limit`.
- In `donor_campaigns` each campaign appears once, at the position of the
  donor's first gift to it, however many times they gave. Pair it with
  `donor_total(campaign_id, donor)` for the amount.

For lists, history and statistics use the app API
(`/v1/campaigns`, `/v1/campaigns/:id/donations`, `/v1/receipts/:id`), which is
fed by the indexer. Contract reads are best for confirming one value.

## 6. Checklist

- Amounts are converted with integer math (no floats) before building the tx.
- The network passphrase comes from `getNetwork()`, not a constant.
- The memo is trimmed to 280 bytes, measured in UTF-8 bytes rather than characters.
- Titles and memos contain no control characters (bytes below 0x20 and 0x7f,
  such as newlines and tabs); descriptions may contain newlines but no other
  control characters. Emoji and accented letters are fine.
- The receipt link points to `https://stellar.expert/explorer/<network>/tx/<hash>`.
