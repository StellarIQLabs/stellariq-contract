#!/usr/bin/env bash
#
# Close a StellarIQ Give campaign so it stops accepting donations.
#
#   ./scripts/close.sh <network> <identity> <campaign id>
#   ./scripts/close.sh testnet me 1
#
# The identity must be the campaign's creator or the contract admin. Its
# address is looked up with `stellar keys address` and passed as `caller`, so
# you never type an address by hand. The script asks for confirmation before
# it sends anything, then prints the campaign as stored after the close (the
# `open` field should read false).
#
# The contract id comes from deployments/<network>-donations.json, the same
# record verify.sh reads. Closing moves no funds: the contract never holds any.
#
# Secrets policy: <identity> is a `stellar keys` name. Its secret key is never
# read or printed by this script.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
log()   { echo "==> $*"; }
fail()  { echo "ERROR: $*" >&2; exit 1; }
usage() { echo "usage: $0 <network> <identity> <campaign id>" >&2; exit 1; }

# --- 1. Validate arguments ----------------------------------------------------
[ "$#" -eq 3 ] || usage
NETWORK="$1"
IDENTITY="$2"
CAMPAIGN_ID="$3"

case "$NETWORK" in
  testnet|mainnet) ;;
  *) fail "unknown network '$NETWORK' (expected testnet|mainnet)" ;;
esac
case "$CAMPAIGN_ID" in
  ''|*[!0-9]*) fail "campaign id must be a whole number, got '$CAMPAIGN_ID'" ;;
esac
[ "$CAMPAIGN_ID" -ge 1 ] || fail "campaign ids start at 1, got '$CAMPAIGN_ID'"
command -v stellar >/dev/null 2>&1 || fail "stellar CLI not found in PATH"

# --- 2. Find the contract and the caller ----------------------------------------
META="$REPO_ROOT/deployments/$NETWORK-donations.json"
[ -f "$META" ] || fail "no deployment metadata at $META (deploy first)"
CONTRACT_ID="$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['contractId'])" "$META")"

if ! ADDRESS="$(stellar keys address "$IDENTITY" 2>/dev/null)"; then
  fail "identity '$IDENTITY' not found. Create it first: stellar keys generate $IDENTITY --network $NETWORK"
fi
log "network=$NETWORK contract=$CONTRACT_ID campaign=$CAMPAIGN_ID"
log "caller identity=$IDENTITY address=$ADDRESS"

# --- 3. Confirm ----------------------------------------------------------------
read -r -p "Close campaign $CAMPAIGN_ID on $NETWORK? Donations stop at once. Type y to continue: " REPLY || REPLY=""
case "$REPLY" in
  y|Y|yes|YES) ;;
  *) echo "cancelled, nothing was sent" >&2; exit 1 ;;
esac

# --- 4. Close -------------------------------------------------------------------
ERR_FILE="$(mktemp)"
trap 'rm -f "$ERR_FILE"' EXIT

log "sending close_campaign"
if ! stellar contract invoke \
  --id "$CONTRACT_ID" \
  --source-account "$IDENTITY" \
  --network "$NETWORK" \
  -- close_campaign --caller "$ADDRESS" --id "$CAMPAIGN_ID" >/dev/null 2>"$ERR_FILE"; then
  if grep -q 'Error(Contract, #3)' "$ERR_FILE"; then
    fail "Unauthorized: '$IDENTITY' ($ADDRESS) is neither the creator of campaign $CAMPAIGN_ID nor the admin. Use the creator's identity or the admin's identity."
  fi
  cat "$ERR_FILE" >&2
  fail "close_campaign failed (see the message above)"
fi

# --- 5. Show the campaign as it is now --------------------------------------------
log "campaign $CAMPAIGN_ID after close:"
stellar contract invoke \
  --id "$CONTRACT_ID" \
  --source-account "$IDENTITY" \
  --network "$NETWORK" \
  --send=no \
  -- get_campaign --id "$CAMPAIGN_ID"
log "CLOSE OK: campaign $CAMPAIGN_ID on $NETWORK"
