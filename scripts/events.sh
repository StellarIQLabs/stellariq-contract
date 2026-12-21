#!/usr/bin/env bash
#
# Show recent events for a deployment.
#
#   ./scripts/events.sh <network> [ledgers back]
#
set -euo pipefail

usage() {
  echo "usage: $0 <testnet|mainnet> [ledgers back]" >&2
  exit 2
}
fail() {
  echo "ERROR: $*" >&2
  exit 1
}

[ "$#" -ge 1 ] && [ "$#" -le 2 ] || usage

NETWORK="$1"
LEDGERS_BACK="${2:-1000}"
case "$NETWORK" in
  testnet|mainnet) ;;
  *) fail "unknown network '$NETWORK' (expected testnet|mainnet)" ;;
esac
case "$LEDGERS_BACK" in
  ''|*[!0-9]*) fail "ledgers back must be a positive whole number" ;;
esac

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
META="$REPO_ROOT/deployments/$NETWORK-donations.json"

command -v stellar >/dev/null 2>&1 || fail "stellar CLI not found in PATH"
command -v python3 >/dev/null 2>&1 || fail "python3 not found in PATH"
python3 - "$LEDGERS_BACK" <<'PY'
import sys

if int(sys.argv[1]) < 1:
    raise SystemExit("ERROR: ledgers back must be a positive whole number")
PY
[ -f "$META" ] || fail "no deployment metadata at $META"

CONTRACT_ID="$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["contractId"])' "$META")"
LATEST_LEDGER="$(
  stellar ledger latest --network "$NETWORK" --output json |
    python3 -c '
import json, sys
sequence = json.load(sys.stdin).get("sequence")
if not isinstance(sequence, int) or isinstance(sequence, bool) or sequence < 1:
    raise SystemExit("ERROR: stellar ledger latest returned an invalid sequence")
print(sequence)
'
)"
START_LEDGER="$(
  python3 - "$LATEST_LEDGER" "$LEDGERS_BACK" <<'PY'
import sys

latest, ledgers_back = map(int, sys.argv[1:])
if ledgers_back < 1:
    raise SystemExit("ERROR: ledgers back must be a positive whole number")
print(max(1, latest - ledgers_back + 1))
PY
)"

echo "==> events for $CONTRACT_ID on $NETWORK from ledger $START_LEDGER"
stellar events \
  --network "$NETWORK" \
  --id "$CONTRACT_ID" \
  --start-ledger "$START_LEDGER" \
  --count 1000 \
  --output pretty
