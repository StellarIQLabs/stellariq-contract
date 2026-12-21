#!/usr/bin/env bash
#
# Restore an archived campaign or receipt on the donations contract.
#
#   ./scripts/restore.sh testnet campaign <id> [contract-id]
#   ./scripts/restore.sh testnet receipt <id> [contract-id]
#
# Campaigns and receipts untouched for about 30 days are archived, and reads
# fail until they are restored (see docs/architecture.md, section 3). Building
# the ledger key by hand is error-prone, so this script builds it for
# DataKey::Campaign(id) or DataKey::Receipt(id), explains what it will restore
# and asks for confirmation before it submits anything.
#
# STELLAR_SOURCE_ACCOUNT is a `stellar keys` identity name. It signs and pays
# the fee, and its secret key is never read or printed here. Without an
# explicit contract id, the id comes from deployments/<network>-donations.json.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

log()  { echo "==> $*"; }
fail() { echo "ERROR: $*" >&2; exit 1; }
usage() {
  echo "usage: $0 <testnet|mainnet> <campaign|receipt> <id> [contract-id]" >&2
  exit 2
}

# --- 1. Arguments ---------------------------------------------------------------
[ $# -ge 3 ] && [ $# -le 4 ] || usage
NETWORK="$1"
KIND="$2"
ID="$3"
EXPLICIT_ID="${4:-}"

case "$NETWORK" in
  testnet|mainnet) ;;
  *) fail "unknown network '$NETWORK' (expected testnet|mainnet)" ;;
esac

# Ledger key for the entry. Ids are numbers; the XDR is built by the CLI below.
case "$KIND" in
  campaign)
    case "$ID" in ''|*[!0-9]*) fail "campaign id must be a whole number, got '$ID'" ;; esac
    [ "$ID" -ge 1 ] && [ "$ID" -le 4294967295 ] \
      || fail "campaign id must be between 1 and 4294967295, got '$ID'"
    KEY_JSON="{\"vec\":[{\"symbol\":\"Campaign\"},{\"u32\":$ID}]}"
    ;;
  receipt)
    case "$ID" in ''|*[!0-9]*) fail "receipt id must be a whole number, got '$ID'" ;; esac
    [ "$ID" -ge 1 ] || fail "receipt id must be at least 1, got '$ID'"
    KEY_JSON="{\"vec\":[{\"symbol\":\"Receipt\"},{\"u64\":\"$ID\"}]}"
    ;;
  *) fail "unknown kind '$KIND' (expected campaign|receipt)" ;;
esac

# --- 2. Environment -------------------------------------------------------------
if [ -f "$REPO_ROOT/.env" ]; then
  # shellcheck disable=SC1091
  set -a; source "$REPO_ROOT/.env"; set +a
fi

command -v stellar >/dev/null 2>&1 || fail "stellar CLI not found in PATH"

SOURCE="${STELLAR_SOURCE_ACCOUNT:-}"
[ -n "$SOURCE" ] || fail "STELLAR_SOURCE_ACCOUNT is not set (see .env.example)"
stellar keys address "$SOURCE" >/dev/null 2>&1 \
  || fail "identity '$SOURCE' not found. Create it first: stellar keys generate $SOURCE --network $NETWORK"

# --- 3. Contract id -------------------------------------------------------------
META="$REPO_ROOT/deployments/$NETWORK-donations.json"
if [ -n "$EXPLICIT_ID" ]; then
  CONTRACT_ID="$EXPLICIT_ID"
else
  [ -f "$META" ] || fail "no deployment metadata at $META (pass a contract id explicitly)"
  CONTRACT_ID="$(python3 -c "import json,sys;print(json.load(open(sys.argv[1]))['contractId'])" "$META")"
fi

# --- 4. Build the ledger key ----------------------------------------------------
KEY_XDR="$(printf '%s' "$KEY_JSON" | stellar xdr encode --type ScVal)" \
  || fail "could not encode the ledger key for $KIND $ID"

# --- 5. Explain and confirm -----------------------------------------------------
echo "This restores one archived contract-data entry:"
echo "  network:     $NETWORK"
echo "  contract:    $CONTRACT_ID"
echo "  entry:       $KIND $ID (persistent storage)"
echo "  ledger key:  $KEY_XDR"
echo "  paid by:     $SOURCE (the fee is charged to this identity)"
echo

ANSWER=""
read -r -p "Restore it on $NETWORK? [y/N] " ANSWER || true
case "$ANSWER" in
  y|Y|yes|YES) ;;
  *) fail "not restored; nothing was submitted" ;;
esac

# --- 6. Restore and report ------------------------------------------------------
log "restoring $KIND $ID on $NETWORK"
stellar contract restore \
  --id "$CONTRACT_ID" \
  --key-xdr "$KEY_XDR" \
  --durability persistent \
  --network "$NETWORK" \
  --source-account "$SOURCE"

log "RESTORE OK: $KIND $ID on $NETWORK"
log "check it with: stellar contract read --id $CONTRACT_ID --network $NETWORK --durability persistent --key-xdr $KEY_XDR --output json"
