# TypeScript bindings

Typed TypeScript bindings for the `donations` contract, so an app can call
`donate` and the other entry points without building `nativeToScVal` arguments
by hand. The generated package is **not committed**: everything in this
directory except this README is git-ignored.

## Generate

From the repository root, build the WASM and then generate the bindings:

```sh
stellar contract build
./scripts/bindings.sh
```

`scripts/bindings.sh` runs `stellar contract bindings typescript` on
`target/wasm32v1-none/release/stellariq_donations.wasm` and writes the package
into this directory. It replaces the previously generated files and keeps this
README. To generate from another WASM file, pass its path:
`./scripts/bindings.sh path/to/contract.wasm`.

## Use

The generator does not install or build the package. To use it:

```sh
cd bindings/ts
npm install
npm run build
```

Then import the generated client from the package in this directory.

## Notes

- The generator comes from the Stellar CLI, which marks `contract bindings
  typescript` as deprecated in favour of the JavaScript Stellar SDK. The script
  still works with the CLI version pinned for CI (`STELLAR_CLI_VERSION` in
  `.github/workflows/ci.yml`).
- Regenerate after any change to the contract's public functions or types, and
  before publishing an app that depends on them.
