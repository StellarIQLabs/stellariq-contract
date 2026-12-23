# Security review: donations contract

Scope: `contracts/donations` at version 0.1.0, as deployed on testnet
(`CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX`).
Method: manual review of `src/lib.rs` and the test suite. This is an internal
review, not an external audit.

## 1. What is at risk

- **Donor funds** while a donation is in flight.
- **Trust in the numbers.** Campaign totals, donor counts and receipts are
  what donors and charities rely on. Wrong numbers are a real harm even if no
  token is stolen.
- **Availability** of donations for open campaigns.

## 2. Actors

| Actor | Can do | Assumed behavior |
|---|---|---|
| Donor | `donate` with their own funds | may be malicious |
| Campaign creator | `create_campaign`, `close_campaign` on their campaigns | may be malicious |
| Admin | `set_paused`, close any campaign | trusted; key loss or theft is in scope |
| Token contract | performs the SEP-41 `transfer` | chosen by the creator, so untrusted |
| Indexer and app | read events and storage | not trusted by the contract |

## 3. Checks that hold

| Area | Finding |
|---|---|
| Custody | The contract never holds tokens. `donate` transfers donor to beneficiary in one call; there is no withdraw path. |
| Authorization | `donate` requires the donor's auth, `create_campaign` the creator's, `close_campaign` the caller's plus a creator or admin check, `set_paused` the admin's. |
| Initialization | The admin is set by `__constructor` in the deploy transaction, so it cannot be front-run. |
| Arithmetic | `raised` uses `checked_add`. The release profile keeps `overflow-checks = true`, so counters panic instead of wrapping. |
| Input limits | Goal and amount must be positive, the deadline must be in the future, and title, description and memo are length limited and reject control characters (newlines are allowed only in the description). |
| Batches | `donate_many` takes at most 5 gifts and runs the same checks as `donate` for each; any failure reverts the whole call. `campaign_totals` reads at most 50 campaigns. |
| Atomicity | If the token transfer fails, the whole invocation reverts: no receipt, no event, no total change. |
| Panics | No `unwrap`, `expect` or `panic!` in contract code. Enforced by `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]` in `lib.rs`, which CI's clippy job checks; test code is exempt. |

## 4. Open risks

These are known and tracked. None of them lets anyone take a donor's funds,
but several affect how far the numbers can be trusted.

| Id | Risk | Impact | Tracked in |
|---|---|---|---|
| R-1 | **Any token contract can be used for a campaign.** `raised` is increased after `transfer` returns, so a creator who deploys a fake token whose `transfer` does nothing can make a campaign look funded. | Misleading totals on that campaign. **Fixed in source** by the admin token allowlist (`TokenNotAllowed`). The testnet deployment predates the fix until it is redeployed. | #6 |
| R-2 | **Beneficiary consent is not required.** A creator can name any address as beneficiary and any title, so a campaign can pretend to be a real charity. Funds still go to the named address. | Impersonation. | #5 |
| R-3 | **Fee-on-transfer tokens.** `raised` records the amount sent, not the amount the beneficiary received. | Totals higher than received funds for such tokens. Native XLM is not affected. | #8 |
| R-4 | **No upgrade path.** A bug fix needs a new deployment and an indexer config change. | Operational. | #1 |
| R-5 | **Single admin key, no rotation.** | A lost key means pause and admin close can never be used again. | #2 |
| R-6 | **Archival.** Campaigns and receipts not touched for about 30 days are archived and must be restored before reads succeed. | Old receipts fail to load until restored. | #9 |
| R-7 | **Pause events.** `set_paused` publishes no event, so off-chain monitoring cannot see it. | Monitoring gap. | #3 |

Mitigation in place today for R-1 and R-2: the app and API show only campaigns
that use the accepted XLM token, and all demo campaigns are labelled as demos.

## 5. Tests

`cargo test --workspace` covers creation and validation, direct transfer to
the beneficiary, unique donor counting, deadline and closed checks, close
permissions and the pause switch. Gaps are tracked in #15 (events), #16 (auth
without `mock_all_auths`), #17 (boundaries), #18 (error codes) and #24
(property tests).

## 6. Before mainnet

1. Redeploy with the allowlist (R-1) and fix R-2 in the contract, not only in the app.
2. Add an upgrade path and admin rotation (R-4, R-5).
3. Close the test gaps listed above.
4. Get an external review.
