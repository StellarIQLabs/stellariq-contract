#!/usr/bin/env bash
#
# Generate TypeScript bindings for the donations contract into bindings/ts.
#
#   stellar contract build                     # once, to produce the WASM
#   ./scripts/bindings.sh                      # default WASM path
#   ./scripts/bindings.sh path/to/other.wasm   # explicit WASM path
#
# The generated package is git-ignored. bindings/ts/README.md is the only
# tracked file there, and this script keeps it: `stellar contract bindings
# typescript --overwrite` would delete the whole output directory, so the
# package is generated into a temporary directory first and then swapped in.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WASM="${1:-$REPO_ROOT/target/wasm32v1-none/release/stellariq_donations.wasm}"
OUT="$REPO_ROOT/bindings/ts"

log()  { echo "==> $*"; }
fail() { echo "ERROR: $*" >&2; exit 1; }

# --- 1. Validate inputs --------------------------------------------------------
command -v stellar >/dev/null 2>&1 || fail "stellar CLI not found in PATH"
[ -f "$WASM" ] || fail "no WASM at $WASM (run 'stellar contract build' first, or pass a path)"

# --- 2. Generate into a scratch directory ---------------------------------------
TMP="$(mktemp -d "${TMPDIR:-/tmp}/stellariq-bindings.XXXXXX")"
trap 'rm -rf "$TMP"' EXIT

log "generating TypeScript bindings from $WASM"
stellar contract bindings typescript --wasm "$WASM" --output-dir "$TMP/ts"

# The generator writes its own README.md; the tracked one stays.
rm -f "$TMP/ts/README.md"

# --- 3. Replace the generated files, keep the tracked README ---------------------
mkdir -p "$OUT"
find "$OUT" -mindepth 1 -maxdepth 1 ! -name README.md -exec rm -rf {} +
cp -R "$TMP/ts/." "$OUT/"

log "bindings written to $OUT (see $OUT/README.md)"
