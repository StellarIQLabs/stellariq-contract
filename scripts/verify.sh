#!/usr/bin/env bash
#
# Verify a deployed StellarIQ Give donations contract.
#
#   ./scripts/verify.sh testnet                     # uses deployments/testnet-donations.json
#   ./scripts/verify.sh testnet CABC...             # explicit contract id
#   ./scripts/verify.sh testnet --json              # one JSON object on stdout
#
# Checks: the contract responds, the admin matches the deployment record,
# donations are not paused, the campaign counter reads, and an unknown
# campaign id is rejected. Every call is simulated (--send=no), so no state
# is modified and no fee is spent.
#
# With --json every check runs even after a failure, and the result is printed
# as {"network", "contractId", "ok", "checks": [{"name", "value", "ok"}]}.
# Setup errors (no metadata, no source account) still only go to stderr.
# The exit code is non-zero when any check fails, with or without --json.
set -euo pipefail

JSON=0
ARGS=()
for arg in "$@"; do
  if [ "$arg" = "--json" ]; then JSON=1; else ARGS+=("$arg"); fi
done
set -- ${ARGS[@]+"${ARGS[@]}"}

NETWORK="${1:-testnet}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -f "$REPO_ROOT/.env" ]; then
  # shellcheck disable=SC1091
  set -a; source "$REPO_ROOT/.env"; set +a
fi

log()  { [ "$JSON" = 1 ] || echo "==> $*"; }
fail() { echo "ERROR: $*" >&2; exit 1; }

META="$REPO_ROOT/deployments/$NETWORK-donations.json"
EXPLICIT_ID="${2:-}"
if [ -n "$EXPLICIT_ID" ]; then
  CONTRACT_ID="$EXPLICIT_ID"
else
  [ -f "$META" ] || fail "no deployment metadata at $META (pass an explicit id or deploy first)"
  CONTRACT_ID="$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['contractId'])" "$META")"
fi

SOURCE="${STELLAR_SOURCE_ACCOUNT:-}"
[ -n "$SOURCE" ] || fail "STELLAR_SOURCE_ACCOUNT is not set (see .env.example)"
EXPECTED_ADMIN=""
if [ -f "$META" ]; then
  EXPECTED_ADMIN="$(python3 -c "import json,sys;print(json.load(open(sys.argv[1])).get('admin',''))" "$META")"
fi

# Read-only call: simulate only, never submit.
view() {
  stellar contract invoke --id "$CONTRACT_ID" --source-account "$SOURCE" \
    --network "$NETWORK" --send=no -- "$@" | tr -d '"'
}

CHECKS=()
FAILED=0
UNREACHABLE=0

# record <name> <value> <1 pass | 0 fail> [message]
# Without --json the first failure stops the script.
record() {
  CHECKS+=("$1" "$2" "$3")
  if [ "$3" = 0 ]; then
    FAILED=1
    [ "$JSON" = 1 ] || fail "$4"
  fi
}

# Sets VALUE from a view call. A failed call stops the script unless --json.
query() {
  local status=0
  VALUE="$(view "$@")" || status=$?
  if [ "$status" -ne 0 ]; then
    [ "$JSON" = 1 ] || exit "$status"
    VALUE=""
    UNREACHABLE=1
  fi
  return "$status"
}

log "contract: $CONTRACT_ID on $NETWORK"

OK=1
query admin_address || OK=0
GOT_ADMIN="$VALUE"
log "admin_address() = $GOT_ADMIN"
if [ -n "$EXPECTED_ADMIN" ] && [ "$GOT_ADMIN" != "$EXPECTED_ADMIN" ]; then
  OK=0
fi
record admin_address "$GOT_ADMIN" "$OK" "admin mismatch: on-chain=$GOT_ADMIN metadata=$EXPECTED_ADMIN"

OK=1
query is_paused || OK=0
GOT_PAUSED="$VALUE"
log "is_paused() = $GOT_PAUSED"
[ "$GOT_PAUSED" = "false" ] || OK=0
record is_paused "$GOT_PAUSED" "$OK" "donations are paused; investigate before use"

OK=1
query campaign_count || OK=0
GOT_COUNT="$VALUE"
log "campaign_count() = $GOT_COUNT"
case "$GOT_COUNT" in
  ''|*[!0-9]*) OK=0 ;;
esac
record campaign_count "$GOT_COUNT" "$OK" "campaign_count returned a non-number: $GOT_COUNT"

# Campaign ids start at 1, so id 0 must fail with CampaignNotFound (#8).
# If an earlier call failed, a failure here would not prove a rejection.
if view get_campaign --id 0 >/dev/null 2>&1; then
  record unknown_campaign_rejected accepted 0 "get_campaign(0) unexpectedly succeeded"
elif [ "$UNREACHABLE" = 1 ]; then
  record unknown_campaign_rejected "" 0
else
  log "unknown campaign correctly rejected"
  record unknown_campaign_rejected rejected 1
fi

if [ "$JSON" = 1 ]; then
  python3 - "$NETWORK" "$CONTRACT_ID" "$FAILED" "${CHECKS[@]}" <<'PY'
import json, sys

network, contract_id, failed, *fields = sys.argv[1:]
checks = [
    {"name": name, "value": value or None, "ok": ok == "1"}
    for name, value, ok in zip(fields[0::3], fields[1::3], fields[2::3])
]
print(json.dumps({"network": network, "contractId": contract_id,
                  "ok": failed == "0", "checks": checks}))
PY
else
  log "VERIFY OK: $CONTRACT_ID"
fi
exit "$FAILED"
