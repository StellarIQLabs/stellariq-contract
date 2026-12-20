#!/usr/bin/env bash
#
# Fail when a test snapshot no longer has a matching test function, which
# happens after a test is renamed or deleted.
#
#   ./scripts/check-snapshots.sh
#
# Snapshots are named test_snapshots/<module path>/<test name>.<n>.json.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ORPHANS=0

for crate in "$REPO_ROOT"/contracts/*; do
  [ -d "$crate/test_snapshots" ] || continue

  # Names of every #[test] function in the crate.
  tests="$(find "$crate/src" -name '*.rs' -exec awk '
    /^[[:space:]]*\/\// { next }
    /#\[test\]/ { pending = 1 }
    pending && match($0, /fn [A-Za-z0-9_]+/) {
      print substr($0, RSTART + 3, RLENGTH - 3)
      pending = 0
    }
  ' {} +)"

  while IFS= read -r snapshot; do
    name="$(basename "$snapshot" .json)"
    name="${name%.*}"
    if ! grep -qxF -- "$name" <<<"$tests"; then
      echo "orphan snapshot: ${snapshot#"$REPO_ROOT"/}" >&2
      ORPHANS=$((ORPHANS + 1))
    fi
  done < <(find "$crate/test_snapshots" -name '*.json' | sort)
done

if [ "$ORPHANS" -gt 0 ]; then
  echo "ERROR: $ORPHANS snapshot(s) have no matching test; delete or regenerate them" >&2
  exit 1
fi
echo "==> every snapshot has a matching test"
