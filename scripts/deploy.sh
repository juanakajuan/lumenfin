#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

if [[ $(uname -s) != Linux ]]; then
    echo "This script supports Linux only." >&2
    exit 1
fi
if ! command -v desktop-file-install >/dev/null; then
    echo "Install desktop-file-utils and run this script again." >&2
    exit 1
fi

CARGO_TARGET_DIR=target scripts/package.sh

package=dist/Lumenfin
bin_dir="$HOME/.local/bin"
data_dir=${XDG_DATA_HOME:-$HOME/.local/share}
icon="$data_dir/icons/lumenfin.png"

mkdir -p "$bin_dir" "$data_dir/applications"
for name in lumenfin-video lumenfin; do
    staged=$(mktemp "$bin_dir/$name.XXXXXXXX")
    trap 'rm -f -- "$staged"' EXIT
    install -m 755 "$package/$name" "$staged"
    mv -fT -- "$staged" "$bin_dir/$name"
    trap - EXIT
done

install -Dm 644 "$package/lumenfin-256.png" "$icon"
desktop-file-install --dir="$data_dir/applications" \
    --set-key=Exec --set-value="\"${bin_dir//%/%%}/lumenfin\"" \
    --set-key=Icon --set-value="$icon" "$package/lumenfin.desktop"

echo "Installed Lumenfin. Open it from the application menu. If it is open, restart it."
