#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
archive=1
if [[ "${1:-}" == "--no-archive" ]]; then
  archive=0
  shift
fi
if (( $# > 0 )); then
  echo "Unknown argument: $1" >&2
  exit 2
fi
mkdir -p dist/Lumenfin
IFS=$'\t' read -r executable renderer < <(
  cargo build --locked --release --message-format=json | python3 -c '
import json, sys
from pathlib import Path

executable = ""
renderer = ""
for message in map(json.loads, sys.stdin):
    reason = message.get("reason")
    if reason == "build-script-executed":
        env = dict(message.get("env") or [])
        if "LUMENFIN_RENDERER" in env:
            renderer = str(Path(message["out_dir"]) / "lumenfin-video")
    elif reason == "compiler-artifact" and message.get("executable"):
        target = message.get("target") or {}
        if target.get("name") == "lumenfin" and "bin" in (target.get("kind") or []):
            executable = message["executable"]
if not executable or not renderer:
    raise SystemExit("Failed to locate lumenfin build outputs")
print(f"{executable}\t{renderer}")
'
)
install -m755 "$renderer" dist/Lumenfin/lumenfin-video
install -m755 "$executable" dist/Lumenfin/lumenfin
install -m644 README.md dist/Lumenfin/README.md
install -m644 assets/lumenfin.svg dist/Lumenfin/lumenfin.svg
install -m644 assets/lumenfin-256.png dist/Lumenfin/lumenfin-256.png
install -m644 assets/lumenfin.desktop dist/Lumenfin/lumenfin.desktop
if (( archive == 1 )); then
  tar -C dist -czf dist/Lumenfin-linux.tar.gz \
    Lumenfin/lumenfin \
    Lumenfin/lumenfin-video \
    Lumenfin/README.md \
    Lumenfin/lumenfin.svg \
    Lumenfin/lumenfin-256.png \
    Lumenfin/lumenfin.desktop
fi
