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

restart_if_running() {
    local bin="$1"
    local resolved_bin pid exe i
    local pids=() remaining=()
    resolved_bin=$(realpath -m -- "$bin")

    while IFS= read -r pid; do
        [[ -n "$pid" ]] || continue
        exe=$(readlink "/proc/$pid/exe" 2>/dev/null || true)
        if [[ "$exe" == "$resolved_bin" || "$exe" == "$resolved_bin (deleted)" ]]; then
            pids+=("$pid")
        fi
    done < <(pgrep -u "$UID" -x lumenfin 2>/dev/null || true)

    if (( ${#pids[@]} == 0 )); then
        return 1
    fi

    kill -TERM "${pids[@]}" 2>/dev/null || true

    for (( i = 0; i < 50; i++ )); do
        remaining=()
        for pid in "${pids[@]}"; do
            if kill -0 "$pid" 2>/dev/null; then
                remaining+=("$pid")
            fi
        done
        if (( ${#remaining[@]} == 0 )); then
            break
        fi
        sleep 0.1
    done

    if (( ${#remaining[@]} > 0 )); then
        kill -KILL "${remaining[@]}" 2>/dev/null || true
        sleep 0.1
    fi

    if command -v systemd-run >/dev/null && systemd-run --user --collect --quiet "$bin" >/dev/null 2>&1; then
        return 0
    fi

    if command -v setsid >/dev/null; then
        setsid -f "$bin" </dev/null >/dev/null 2>&1
    else
        nohup "$bin" </dev/null >/dev/null 2>&1 &
    fi
}

if restart_if_running "$bin_dir/lumenfin"; then
    echo "Installed and restarted Lumenfin."
else
    echo "Installed Lumenfin. Open it from the application menu."
fi
