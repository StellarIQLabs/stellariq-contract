# FAQ for donors and charities

## Donations

### Does the contract hold donated funds?

No. A donation transfers tokens directly from the donor to the campaign
beneficiary in the same transaction. The contract stores a receipt and totals,
not the funds. See [how donations work](donations.md#how-it-works).

### Can a donation be refunded?

No. The contract has no refund or withdrawal function, and the funds go
straight to the beneficiary. Check the campaign and beneficiary before
signing. See the [contract design](architecture.md#2-design-rules) and its
[security review](security-review.md#4-open-risks).

### What if the beneficiary address is wrong?

The contract does not verify that a beneficiary address belongs to the named
charity. Donations still go directly to the address recorded for the campaign
and cannot be redirected by the contract. See the
[known beneficiary risk](security-review.md#4-open-risks).

### How can I confirm that my donation succeeded?

A successful `donate` call returns a receipt id, stores a receipt, and emits a
`donation_made` event. A failed call does not transfer funds or store a
receipt. See [donation events](events.md#donation_made) and
[reading contract data](integration.md#5-reading-data).

### Which tokens can a campaign accept?

Only tokens on the contract's admin-managed allowlist can be used for new
campaigns. The demo deployment accepts the native XLM token. See the
[donations guide](donations.md#how-it-works) and
[testnet deployment](testnet-deployment.md).

## Campaigns

### Who can close a campaign?

The campaign creator or the contract admin can close it. Closing stops future
donations; it does not move funds, since the contract never held them. See the
[entry points](donations.md#entry-points).

### What does pausing the contract do?

While paused, new campaigns cannot be created and donations are rejected.
Pausing does not close existing campaigns or reverse completed donations. See
[the campaign lifecycle](architecture.md#4-campaign-lifecycle).

### What happens when a campaign reaches its deadline?

Donations are accepted at the exact deadline timestamp. Once the ledger
timestamp is later than the deadline, `donate` returns `CampaignExpired`.
See the [campaign lifecycle](architecture.md#4-campaign-lifecycle).

### Why can't I read an older campaign or receipt?

Persistent entries can be archived after their TTL expires. Restore the
campaign or receipt before reading it again; the restoring account pays the
network fee. See [restoring archived data](donations.md#restoring-archived-campaigns-and-receipts).
