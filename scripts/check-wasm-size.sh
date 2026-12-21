#!/usr/bin/env bash
#
# Fail when the release WASM is larger than the size budget, and print its size.
#
#   stellar contract build                     # once, to produce the WASM
#   ./scripts/check-wasm-size.sh               # the donations release WASM
#   ./scripts/check-wasm-size.sh path/to.wasm  # another file
#
# A dependency or stray debug code can roughly double the WASM and raise the
# upload fee without anyone noticing. The budget is documented in README.md.
set -euo pipefail

# Budget for the release WASM, in KiB (1 KiB = 1024 bytes). Raise it only with
# a reason recorded in the pull request.
MAX_WASM_KIB=24

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WASM="${1:-$REPO_ROOT/target/wasm32v1-none/release/stellariq_donations.wasm}"

fail() { echo "ERROR: $*" >&2; exit 1; }

[ -f "$WASM" ] || fail "no WASM at $WASM (run 'stellar contract build' first, or pass a path)"

# wc pads its output on some platforms, so strip the spaces before doing math.
BYTES="$(wc -c < "$WASM" | tr -d ' ')"
LIMIT=$((MAX_WASM_KIB * 1024))
SIZE_KIB="$(awk -v b="$BYTES" 'BEGIN { printf "%.1f", b / 1024 }')"

echo "==> $WASM: $BYTES bytes (${SIZE_KIB} KiB), budget ${MAX_WASM_KIB} KiB"

if [ "$BYTES" -gt "$LIMIT" ]; then
  fail "WASM is $((BYTES - LIMIT)) bytes over the ${MAX_WASM_KIB} KiB budget; find what grew, or raise MAX_WASM_KIB in scripts/check-wasm-size.sh with a reason"
fi
echo "==> WASM size is within budget"
