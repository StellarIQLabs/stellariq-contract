#!/usr/bin/env bash
#
# Verify a deployed StellarIQ Give donations contract.
#
#   ./scripts/verify.sh testnet                     # uses deployments/testnet-donations.json
#   ./scripts/verify.sh testnet CABC...             # explicit contract id
#
# Checks: the contract responds, the admin matches the deployment record,
# donations are not paused, the campaign counter reads, and an unknown
# campaign id is rejected. Every call is simulated (--send=no), so no state
# is modified and no fee is spent.
set -euo pipefail

NETWORK="${1:-testnet}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [ -f "$REPO_ROOT/.env" ]; then
  # shellcheck disable=SC1091
  set -a; source "$REPO_ROOT/.env"; set +a
fi

log()  { echo "==> $*"; }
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

log "contract: $CONTRACT_ID on $NETWORK"

GOT_ADMIN="$(view admin_address)"
log "admin_address() = $GOT_ADMIN"
if [ -n "$EXPECTED_ADMIN" ] && [ "$GOT_ADMIN" != "$EXPECTED_ADMIN" ]; then
  fail "admin mismatch: on-chain=$GOT_ADMIN metadata=$EXPECTED_ADMIN"
fi

GOT_PAUSED="$(view is_paused)"
log "is_paused() = $GOT_PAUSED"
[ "$GOT_PAUSED" = "false" ] || fail "donations are paused; investigate before use"

GOT_COUNT="$(view campaign_count)"
log "campaign_count() = $GOT_COUNT"
case "$GOT_COUNT" in
  ''|*[!0-9]*) fail "campaign_count returned a non-number: $GOT_COUNT" ;;
esac

# Campaign ids start at 1, so id 0 must fail with CampaignNotFound (#8).
if view get_campaign --id 0 >/dev/null 2>&1; then
  fail "get_campaign(0) unexpectedly succeeded"
else
  log "unknown campaign correctly rejected"
fi

log "VERIFY OK: $CONTRACT_ID"
