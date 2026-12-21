#!/usr/bin/env bash
set -euo pipefail
control=.agents/skills/verify/scripts/control-lumenfin
export LUMENFIN_VERIFY_RUN="profile-$$-$RANDOM"
"$control" launch --run-id "$LUMENFIN_VERIFY_RUN" "$@"
trap '"$control" cleanup' EXIT
"$control" doctor
"$control" key --wait 0.4 ctrl+k
"$control" type --wait 0.4 matrx
"$control" key --wait 0.2 Left
"$control" type --wait 0.5 i
"$control" wait-request --path-contains '/stremio/fixture/catalog/movie/verify-top/search=matrix.json' --status 200
"$control" key --wait 0.5 Return
"$control" wait-profile --check search-saved
"$control" key --wait 0.5 Escape
"$control" key --wait 0.5 6
"$control" click --wait 0.5 860 650
"$control" wait-profile --check standard-nav
"$control" key --wait 0.4 ctrl+equal ctrl+equal
"$control" wait-profile --check zoom-120
"$control" relaunch
"$control" wait-profile --check zoom-120
"$control" wait-profile --check standard-nav
"$control" key --wait 0.4 ctrl+0
"$control" wait-profile --check zoom-reset
"$control" wait-profile --check addon-removed
"$control" info | python3 -c 'import json, sys; print(json.load(sys.stdin)["extra_manifest"])' |
    "$control" cli -- --import-addon --check
"$control" wait-request --path-contains '/stremio/extra/stream/movie/tt0133093.json' --status 200
"$control" wait-profile --check addon-installed
