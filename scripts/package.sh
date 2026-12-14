#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p dist/Lumenfin
renderer=$(cargo build --locked --release --message-format=json | python3 -c '
import json,sys
from pathlib import Path
for message in map(json.loads,sys.stdin):
    if message.get("reason")=="build-script-executed" and "LUMENFIN_RENDERER" in dict(message["env"]):
        print(Path(message["out_dir"])/"lumenfin-video")
')
install -m755 "$renderer" dist/Lumenfin/lumenfin-video
install -m755 target/release/lumenfin dist/Lumenfin/lumenfin
install -m644 README.md dist/Lumenfin/README.md
tar -C dist -czf dist/Lumenfin-linux.tar.gz Lumenfin/lumenfin Lumenfin/lumenfin-video Lumenfin/README.md
