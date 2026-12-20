# Contract release process

Use this checklist for each donations contract release. Release to testnet first; do not deploy to mainnet without the explicit mainnet confirmation described below. Keep the release version, on-chain deployment record, and application configuration in sync.

## Ordered checklist

1. **Prepare the release.** Choose the next semantic version and update `version` in `contracts/donations/Cargo.toml` (and the matching workspace package entry in `Cargo.lock`, if needed). Add a dated entry for that version to the root `CHANGELOG.md`, summarizing the user-visible changes. If the changelog has not yet been created, add it before recording the release.
2. **Validate the source.** Run the required checks and build from the release commit:
   - `cargo fmt --all --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
   - `stellar contract build`

   All CI checks on the pull request must pass before it is merged. Deploy only the reviewed, merged release commit so the deployment record points to the source actually released.
3. **Deploy to testnet.** Configure `STELLAR_SOURCE_ACCOUNT` and `ADMIN_ADDRESS` as described in [testnet deployment](testnet-deployment.md); use a testnet identity and keep its secret in `stellar keys`, never in the repository. Run [`scripts/deploy.sh`](../scripts/deploy.sh) with `testnet`. It builds and deploys the contract, runs the constructor, writes `deployments/testnet-donations.json`, and performs its post-deploy verification. Review the generated contract ID, version, commit, WASM hash, admin, and accepted token before proceeding.
4. **Verify the recorded deployment.** Run [`scripts/verify.sh`](../scripts/verify.sh) with `testnet` and confirm it reports `VERIFY OK` for the ID in `deployments/testnet-donations.json`. The verification calls are simulated and do not change contract state.
5. **Update application configuration.** Set `DONATIONS_CONTRACT_ID` to the new testnet contract ID in both the `stellariq-app` and `stellariq-data` repositories. Update each repository's source-of-truth configuration and its deployed environment settings, then deploy those services so the app and indexer use the new contract. Update any separately configured web-client contract ID as well.
6. **Check the release end to end.** Confirm the app and indexer are reading the new contract, and that the deployment metadata and changelog agree with the released version and commit. Include the release changes and passing CI checks in the pull request before merging.

## Mainnet

Complete and verify the testnet release first. For a mainnet deployment, use [`scripts/deploy.sh`](../scripts/deploy.sh) with `mainnet --confirm-mainnet` only after the release has been explicitly approved for mainnet. Verify it with [`scripts/verify.sh`](../scripts/verify.sh) and update the mainnet deployment record and the corresponding production configuration in both application repositories to the new mainnet contract ID. Never reuse testnet IDs in production.
