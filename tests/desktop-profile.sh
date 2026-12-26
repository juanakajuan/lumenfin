#!/usr/bin/env bash
set -euo pipefail
control=.agents/skills/verify/scripts/control-lumenfin
evidence=$(mktemp -d)
export LUMENFIN_VERIFY_RUN="profile-$$-$RANDOM"
"$control" launch --run-id "$LUMENFIN_VERIFY_RUN" --evidence-dir "$evidence" "$@"
trap '"$control" cleanup; rm -rf "$evidence"' EXIT
"$control" batch <<'BATCH'
doctor
key --wait 0.05 ctrl+k
type --wait 0.05 matrx
key --wait 0.05 Left
type --wait 0.05 i
wait-request --path-contains /stremio/fixture/catalog/movie/verify-top/search=matrix.json --status 200
key --wait 0.05 Return
wait-profile --check search-saved
key --wait 0.05 Escape
key --wait 0.05 6
click --wait 0.05 860 650
wait-profile --check standard-nav
key --wait 0.05 ctrl+equal ctrl+equal
wait-profile --check zoom-120
relaunch
wait-profile --check zoom-120
wait-profile --check standard-nav
key --wait 0.05 ctrl+0
wait-profile --check zoom-reset
wait-profile --check addon-removed
BATCH
"$control" info | python3 -c 'import json, sys; print(json.load(sys.stdin)["extra_manifest"])' |
    "$control" cli -- --import-addon --check
"$control" batch <<'BATCH'
wait-request --path-contains /stremio/extra/stream/movie/tt0133093.json --status 200
wait-profile --check addon-installed
BATCH
