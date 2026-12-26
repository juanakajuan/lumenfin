#!/usr/bin/env bash
set -euo pipefail
control=.agents/skills/verify/scripts/control-lumenfin
evidence=$(mktemp -d)
export LUMENFIN_VERIFY_RUN="desktop-$$-$RANDOM"
"$control" launch --run-id "$LUMENFIN_VERIFY_RUN" --evidence-dir "$evidence" "$@"
trap '"$control" cleanup; rm -rf "$evidence"' EXIT
"$control" batch <<'BATCH'
key --wait 0.05 ctrl+k
type --wait 0.05 matrix
wait-request --path-contains /stremio/fixture/catalog/movie/verify-top/search=matrix.json --status 200
key --wait 0.15 Return
click --wait 0.15 115 320
wait-request --path-contains /stremio/fixture/stream/movie/tt0133093.json --status 200
wait-request --path-contains /stremio/fixture/subtitles/movie/tt0133093.json --status 200
click --wait 0.15 1020 255
wait-request --path-contains /resolve --status 302
wait-request --path-contains /clip.mp4
wait-request --path-contains /demo.vtt --status 200
key --wait 0.3 Shift_L
key --wait 0.2 space
screenshot paused-1.png
key --wait 0.2 Shift_L
screenshot paused-2.png
diff-images --expect-same paused-1.png paused-2.png
click --wait 0.45 960 746
screenshot seek.png
diff-images paused-2.png seek.png
key --wait 0.1 d
key --wait 0.1 q
wait-profile --expr 'any(h.get("video_id") == "tt0133093" and not h.get("watched") and 5.0 < h.get("position", 0) < 7.5 and h.get("last_stream") is not None for h in data.get("history", []))'
click --wait 0.2 140 467
wait-profile --check movie-watched
BATCH
"$control" requests | python3 -c '
import json, sys
reqs = json.load(sys.stdin)
assert any(r["path"] == "/resolve" and r["status"] == 302 and r["x_fixture"] == "ok" for r in reqs), reqs
assert any(r["path"] == "/demo.vtt" and r["status"] == 200 and r["x_fixture"] is None for r in reqs), reqs
'
echo "desktop.sh PASSED"
