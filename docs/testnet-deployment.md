# Testnet deployment

For the full version, changelog, deployment, and application-config sequence,
see the [contract release checklist](release.md).

| Field | Value |
|---|---|
| Contract | `donations` 0.1.0 |
| Contract id | `CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX` |
| Explorer | https://stellar.expert/explorer/testnet/contract/CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX |
| Deployed | 2026-10-08 |
| Admin | `GBM6MLCWZJ3ZFNVUKNOIL5Q2TNWDERK6QA4AHQPYLVS27D4MBRQE7BJJ` |
| Accepted token | native XLM SAC `CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC` |

The machine readable record, including the WASM hash and source commit, is
[`deployments/testnet-donations.json`](../deployments/testnet-donations.json).

It also records the tool versions that built and deployed the WASM, so the
build can be reproduced:

| Field | Value |
|---|---|
| `rustc` | Output of `rustc --version` in the repository, which is the toolchain pinned by `rust-toolchain.toml`. |
| `stellarCli` | First line of `stellar --version`, the Stellar CLI used to build and deploy. |

Records written before these fields were added do not contain them.

## Deploying

```sh
cp .env.example .env          # set STELLAR_SOURCE_ACCOUNT and ADMIN_ADDRESS
./scripts/deploy.sh testnet   # build, deploy with constructor, record, verify
```

The script refuses mainnet unless called as
`./scripts/deploy.sh mainnet --confirm-mainnet`. Secret keys stay in
`stellar keys`; the script never reads or prints them.

`deploy.sh` stops if the working tree has uncommitted changes, so the commit in
the deployment record matches the deployed WASM. A deploy rewrites
`deployments/<network>-donations.json`, so commit it before deploying again.
`--allow-dirty` skips the check and records `"dirty": true`.

## Verifying

```sh
STELLAR_SOURCE_ACCOUNT=<any identity> ./scripts/verify.sh testnet
```

For monitoring or CI, add `--json` to get one JSON object on stdout with each
check's name, value and result. All checks run even if one fails, and the exit
code is still non-zero when any of them does.

```sh
STELLAR_SOURCE_ACCOUNT=<any identity> ./scripts/verify.sh testnet --json
```

All calls are simulated, so verification costs nothing and changes nothing.
It checks the admin against the record, that donations are not paused, that
the campaign counter reads, and that an unknown campaign id is rejected.

Last run (2026-12-03):

```
==> admin_address() = GBM6MLCWZJ3ZFNVUKNOIL5Q2TNWDERK6QA4AHQPYLVS27D4MBRQE7BJJ
==> is_paused() = false
==> campaign_count() = 3
==> unknown campaign correctly rejected
==> VERIFY OK: CBCHKIDRFJ4KO2DGJEP75NJPYN65YVD6QOVVHC5IU7PRTHGHW75OF2KX
```

## After a redeploy

A new deployment gets a new contract id. Update, in this order:

1. `deployments/testnet-donations.json` (written by the script)
2. `DONATIONS_CONTRACT_ID` for the API and its indexer (`render.yaml` in `stellariq-app`)
3. `NEXT_PUBLIC_DONATIONS_CONTRACT_ID` for the web app (Vercel project settings)
