# Deployment records

Each file in this directory is a JSON record for one deployed contract and network, named `<network>-<contract>.json` (for example, [testnet-donations.json](testnet-donations.json)). These records are consumed by the repository's verification script and are the published source of deployment details for downstream applications and operators.

## Fields

| Field | Meaning | Written by | Read by |
|---|---|---|---|
| `network` | Stellar network where the contract was deployed, such as `testnet` or `mainnet`. | [deploy.sh](../scripts/deploy.sh) from its network argument. | Operators and integrations selecting the network. The current scripts select a record by filename/network argument rather than reading this property. |
| `contract` | Contract name within this repository (currently `donations`). | [deploy.sh](../scripts/deploy.sh), as a fixed value for the deployed contract. | Operators and integrations identifying which contract the record describes; current scripts do not read this property. |
| `contractId` | Public Stellar address of the deployed contract. | [deploy.sh](../scripts/deploy.sh) from the deploy command's output. | [verify.sh](../scripts/verify.sh) when no ID is supplied explicitly; downstream app/API configuration and operators use it to address the contract. |
| `wasmSha256` | SHA-256 digest of the WASM artifact deployed by the script. | [deploy.sh](../scripts/deploy.sh), calculated from the built WASM file. | Operators and reviewers comparing or auditing the deployed artifact; current scripts do not verify this field. |
| `deployedAt` | Deployment timestamp in UTC, formatted as an ISO 8601 timestamp. | [deploy.sh](../scripts/deploy.sh), using the deployment host's UTC clock. | Operators and release/audit records; current scripts do not read this field. |
| `commit` | Git commit checked out when the deployment was made. | [deploy.sh](../scripts/deploy.sh), using `git rev-parse HEAD`. | Operators and reviewers tracing a deployment back to source; current scripts do not read this field. |
| `version` | Package version of the donations contract at deployment time. | [deploy.sh](../scripts/deploy.sh), from the version in the contract's Cargo manifest. | Operators and release records; current scripts do not read this field. |
| `rustc` | Output of `rustc --version` in the repository when the WASM was built, so the toolchain pinned by `rust-toolchain.toml` is recorded. Missing from records made before this field was added. | [deploy.sh](../scripts/deploy.sh), from `rustc --version` run in the repository. | Operators and reviewers reproducing the build; current scripts do not read this property. |
| `stellarCli` | First line of `stellar --version`, the Stellar CLI that built and deployed the contract. Missing from records made before this field was added. | [deploy.sh](../scripts/deploy.sh), from `stellar --version`. | Operators and reviewers reproducing the deployment; current scripts do not read this property. |
| `admin` | Public Stellar address configured as the contract administrator. | [deploy.sh](../scripts/deploy.sh), from `ADMIN_ADDRESS`. | [verify.sh](../scripts/verify.sh) to compare the recorded admin with the on-chain value; operators and integrations also use it as deployment context. |
| `acceptedToken` | Public contract address of the token enabled for campaigns after deployment. | [deploy.sh](../scripts/deploy.sh), from `ALLOWED_TOKEN` or the network's native XLM asset contract by default. | Integrators configuring or displaying the accepted token and operators; current verification does not read this property. |
| `acceptedTokenNote` | Optional human-readable clarification of the accepted token. | Maintainers may add or update it manually. The current [deploy.sh](../scripts/deploy.sh) does not generate this property. | Human readers; no current script consumes it. |
| `deployerIdentity` | Name of the Stellar CLI source identity used for deployment. This is an identity label, not a secret key or seed phrase. | [deploy.sh](../scripts/deploy.sh), from `STELLAR_SOURCE_ACCOUNT`. | Operators reviewing deployment provenance; current scripts do not read this property. |

## Updating records

Run [deploy.sh](../scripts/deploy.sh) for the desired network to deploy and write its record. Review the generated JSON before committing it, and manually maintain optional annotations such as `acceptedTokenNote` if useful. Never add secret keys, seed phrases, `.env` contents, or other wallet secrets to these records; only public addresses and the non-secret CLI identity name belong here.

## Validating records

[`schema.json`](schema.json) defines the deployment-record fields.
Validate every deployment record with the Python standard library:

```sh
python3 scripts/check-deployments.py
```

The validator checks all `<network>-<contract>.json` files in this directory
against the schema without installing dependencies.

The verification script selects the record as `<network>-donations.json` and currently reads `contractId` and `admin`. Downstream applications should treat `contractId` as the authoritative deployed contract address, and use the network and token details when configuring the matching environment. See the [integration guide](../docs/integration.md) and [testnet deployment guide](../docs/testnet-deployment.md) for usage and redeployment steps.
