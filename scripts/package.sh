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
install -m644 assets/lumenfin.svg dist/Lumenfin/lumenfin.svg
install -m644 assets/lumenfin-256.png dist/Lumenfin/lumenfin-256.png
install -m644 assets/lumenfin.desktop dist/Lumenfin/lumenfin.desktop
tar -C dist -czf dist/Lumenfin-linux.tar.gz \
  Lumenfin/lumenfin \
  Lumenfin/lumenfin-video \
  Lumenfin/README.md \
  Lumenfin/lumenfin.svg \
  Lumenfin/lumenfin-256.png \
  Lumenfin/lumenfin.desktop
