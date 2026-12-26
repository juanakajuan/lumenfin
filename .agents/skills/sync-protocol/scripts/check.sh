#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SKILL_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
SPEC="${1:-$SKILL_DIR/model/LumenfinSync.tla}"
CFG="${2:-$SKILL_DIR/model/LumenfinSync.cfg}"

TLA_VERSION="1.7.4"
TLA_SHA256="936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88"
TLA_URL="https://github.com/tlaplus/tlaplus/releases/download/v${TLA_VERSION}/tla2tools.jar"
CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/tla2tools/${TLA_VERSION}"
JAR="${TLA2TOOLS:-$CACHE_DIR/tla2tools.jar}"
JAVA_BIN="${JAVA:-java}"

if [ ! -f "$JAR" ]; then
  mkdir -p "$CACHE_DIR"
  TMP_JAR="$(mktemp "$CACHE_DIR/tla2tools.jar.XXXXXX")"
  trap 'rm -f "$TMP_JAR"' EXIT
  curl -fsSL "$TLA_URL" -o "$TMP_JAR"
  ACTUAL_SHA256="$(sha256sum "$TMP_JAR" | awk '{print $1}')"
  if [ "$ACTUAL_SHA256" != "$TLA_SHA256" ]; then
    echo "Checksum mismatch for tla2tools.jar: expected $TLA_SHA256, got $ACTUAL_SHA256" >&2
    exit 2
  fi
  mv "$TMP_JAR" "$JAR"
fi

META_DIR="$(mktemp -d "${TMPDIR:-/tmp}/lumenfin-sync-tlc.XXXXXX")"
trap 'rm -rf "$META_DIR"' EXIT

exec "$JAVA_BIN" -XX:+UseParallelGC -cp "$JAR" tlc2.TLC \
  -workers "${TLC_WORKERS:-auto}" \
  -fp 0 \
  -lncheck final \
  -metadir "$META_DIR" \
  -config "$CFG" \
  "$SPEC"
