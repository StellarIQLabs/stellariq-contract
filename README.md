# StellarIQ Contracts

[![CI](https://github.com/StellarIQLabs/stellariq-contract/actions/workflows/ci.yml/badge.svg)](https://github.com/StellarIQLabs/stellariq-contract/actions/workflows/ci.yml)

Soroban smart contract for **StellarIQ Give**: transparent charity
donations on Stellar. Donations go straight from the donor's wallet to the
charity's wallet, the contract never holds funds, and every donation leaves a
public on-chain receipt.

**Live demo:** https://stellariq-web.vercel.app (testnet) | **API:** https://stellariq-api-p1hz.onrender.com/docs

## At a glance

| Area | Details |
|---|---|
| Entry points | `create_campaign`, `donate`, `donate_many`, `close_campaign`; admin controls: `set_paused`, `allow_token`, `disallow_token` |
| Events | `campaign_created`, `donation_made`, `campaign_closed`, `goal_reached`, `token_allowed`, `token_disallowed` |
| Errors | `DonationError` codes 1-16 ([reference](docs/architecture.md#6-errors)) |
| Live testnet contract | [`CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX`](https://stellar.expert/explorer/testnet/contract/CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX) |

- Donations: [`docs/donations.md`](docs/donations.md)
- Events: [`docs/events.md`](docs/events.md)
- Architecture: [`docs/architecture.md`](docs/architecture.md)
- FAQ: [`docs/faq.md`](docs/faq.md)
- Storage and fee costs: [`docs/costs.md`](docs/costs.md)
- App integration: [`docs/integration.md`](docs/integration.md)
- Security review: [`docs/security-review.md`](docs/security-review.md)
- Testnet deployment: [`docs/testnet-deployment.md`](docs/testnet-deployment.md)
- TypeScript bindings: [`bindings/ts`](bindings/ts/README.md) (generated, not committed)

## Layout

```
contracts/donations/     # charity campaigns and donation receipts
scripts/                 # deploy, verify, events, restore, bindings, and checks
deployments/             # deployment record per network
docs/                    # architecture, events, security, integration
```

Flow: `stellariq-app` builds a `donate` transaction, the donor's wallet signs
it, Soroban moves the funds and stores the receipt, and the indexer reads the
events. The contract never depends on an off-chain service.

## Toolchain

| Tool | Version (verified) |
|---|---|
| Rust | 1.98.1 stable (minimum 1.84 for `wasm32v1-none`) |
| `stellar-cli` | 28.0.0 |
| `soroban-sdk` | 27 (see `Cargo.toml`) |
| Build target | `wasm32v1-none` (via `stellar contract build`, never bare `cargo build` for wasm) |
| Network | testnet first; mainnet only with explicit confirmation |

The Rust toolchain is pinned in [`rust-toolchain.toml`](rust-toolchain.toml).
To update it, change `channel` to the exact stable release being adopted, then
run the project checks and rebuild the WASM to confirm the new version works.

## Quickstart

```sh
# 1. Toolchain
rustup target add wasm32v1-none
# install stellar-cli: https://developers.stellar.org/docs/build/smart-contracts/getting-started/setup

# 2. Format / build / test
cargo fmt --all
stellar contract build
cargo test

# Or run every CI check before pushing (`make help` lists the targets)
make check

# 3. Deploy (testnet)
cp .env.example .env   # then set STELLAR_SOURCE_ACCOUNT + ADMIN_ADDRESS
./scripts/deploy.sh testnet
./scripts/verify.sh testnet
```

No secrets are ever committed. See `.env.example` and `docs/` before deploying.

## Known limitations

- Beneficiaries are not verified yet ([#5](https://github.com/StellarIQLabs/stellariq-contract/issues/5)).
- The contract has no upgrade path ([#1](https://github.com/StellarIQLabs/stellariq-contract/issues/1)).
- Campaigns and receipts can be archived after about 30 days of inactivity ([#9](https://github.com/StellarIQLabs/stellariq-contract/issues/9)).
- The current deployment is testnet only ([#133](https://github.com/StellarIQLabs/stellariq-contract/issues/133)).

## Testing

```sh
cargo test --workspace
./scripts/check-snapshots.sh   # fails on snapshots left behind by renamed or deleted tests
python3 scripts/check-deployments.py
```

### Contract metadata

The WASM carries key and value metadata set with `contractmeta!` in
[`contracts/donations/src/lib.rs`](contracts/donations/src/lib.rs): `name`,
`desc`, `source_repo` and `version` (the crate version from `Cargo.toml`).
Read it from a local build or from a deployed contract:

```sh
stellar contract build
stellar contract info meta --wasm target/wasm32v1-none/release/stellariq_donations.wasm

stellar contract info meta --network testnet --contract-id <contract id>
```

The SDK and CLI also add their own entries (`rsver`, `rssdkver`, `cliver`).

### WASM size budget

`./scripts/check-wasm-size.sh` prints the size of the release WASM and fails
when it is over budget. Run it after `stellar contract build`. The budget is
the `MAX_WASM_KIB` variable at the top of
[`scripts/check-wasm-size.sh`](scripts/check-wasm-size.sh), currently
**24 KiB** (1 KiB = 1024 bytes). Raise it only with a reason recorded in the
pull request.
