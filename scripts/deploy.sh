#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

usage() {
    cat <<'EOF'
Usage: scripts/deploy.sh [linux|ios|sync|all ...] [options]

Targets (default: all):
  linux                 Build and install the Linux desktop app to ~/.local/bin.
  ios                   Sync ios/ to the Mac host, build, and deploy to iPhone.
  sync                  Apply D1 schema and deploy sync-server to Cloudflare Workers.
  all                   Deploy sync, linux, and ios.

Options:
  --ios-host <host>     SSH host for macOS iOS builds (default: $LUMENFIN_IOS_HOST or apple)
  --ios-dir <dir>       Remote iOS workspace on Mac host (default: $LUMENFIN_IOS_DIR or ~/lumenfin-ios)
  --ios-device <udid>   Target iPhone UDID (default: $LUMENFIN_IOS_DEVICE or 00008150-000E54910AD9401C)
  --sync-host <host>    SSH host for Cloudflare deploys when cf is not local (default: $LUMENFIN_SYNC_HOST or strawberry)
  --sync-dir <dir>      Remote sync-server workspace on sync host (default: $LUMENFIN_SYNC_DIR or ~/Projects/lumenfin/sync-server)
  --linux-host <host>   SSH host for Linux deploys from macOS (default: $LUMENFIN_LINUX_HOST or strawberry)
  --linux-dir <dir>     Remote repo workspace on Linux host (default: $LUMENFIN_LINUX_DIR or ~/Projects/lumenfin)
  -h, --help            Show this help message
EOF
}

deploy_linux_flag=0
deploy_ios_flag=0
deploy_sync_flag=0
ios_host="${LUMENFIN_IOS_HOST:-apple}"
ios_dir="${LUMENFIN_IOS_DIR:-~/lumenfin-ios}"
ios_device="${LUMENFIN_IOS_DEVICE:-00008150-000E54910AD9401C}"
sync_host="${LUMENFIN_SYNC_HOST:-strawberry}"
sync_dir="${LUMENFIN_SYNC_DIR:-~/Projects/lumenfin/sync-server}"
linux_host="${LUMENFIN_LINUX_HOST:-strawberry}"
linux_dir="${LUMENFIN_LINUX_DIR:-~/Projects/lumenfin}"

while (( $# > 0 )); do
    case "$1" in
        linux)
            deploy_linux_flag=1
            shift
            ;;
        ios)
            deploy_ios_flag=1
            shift
            ;;
        sync)
            deploy_sync_flag=1
            shift
            ;;
        all)
            deploy_sync_flag=1
            deploy_linux_flag=1
            deploy_ios_flag=1
            shift
            ;;
        --ios-host)
            if (( $# < 2 )); then
                echo "Missing value for --ios-host" >&2
                usage >&2
                exit 2
            fi
            ios_host="$2"
            shift 2
            ;;
        --ios-dir)
            if (( $# < 2 )); then
                echo "Missing value for --ios-dir" >&2
                usage >&2
                exit 2
            fi
            ios_dir="$2"
            shift 2
            ;;
        --ios-device)
            if (( $# < 2 )); then
                echo "Missing value for --ios-device" >&2
                usage >&2
                exit 2
            fi
            ios_device="$2"
            shift 2
            ;;
        --sync-host)
            if (( $# < 2 )); then
                echo "Missing value for --sync-host" >&2
                usage >&2
                exit 2
            fi
            sync_host="$2"
            shift 2
            ;;
        --sync-dir)
            if (( $# < 2 )); then
                echo "Missing value for --sync-dir" >&2
                usage >&2
                exit 2
            fi
            sync_dir="$2"
            shift 2
            ;;
        --linux-host)
            if (( $# < 2 )); then
                echo "Missing value for --linux-host" >&2
                usage >&2
                exit 2
            fi
            linux_host="$2"
            shift 2
            ;;
        --linux-dir)
            if (( $# < 2 )); then
                echo "Missing value for --linux-dir" >&2
                usage >&2
                exit 2
            fi
            linux_dir="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if (( deploy_linux_flag == 0 && deploy_ios_flag == 0 && deploy_sync_flag == 0 )); then
    deploy_sync_flag=1
    deploy_linux_flag=1
    deploy_ios_flag=1
fi

is_lumenfin_running() {
    local bin="$1"
    local resolved_bin pid exe
    resolved_bin=$(realpath -m -- "$bin")

    while IFS= read -r pid; do
        [[ -n "$pid" ]] || continue
        exe=$(readlink "/proc/$pid/exe" 2>/dev/null || true)
        if [[ "$exe" == "$resolved_bin" || "$exe" == "$resolved_bin (deleted)" ]]; then
            return 0
        fi
    done < <(pgrep -u "$UID" -x lumenfin 2>/dev/null || true)

    return 1
}

deploy_linux() {
    echo "==> Deploying Lumenfin for Linux..."
    if [[ $(uname -s) != Linux ]]; then
        if ! command -v ssh >/dev/null; then
            echo "Linux deploy requires a Linux host or ssh access to ${linux_host}." >&2
            exit 1
        fi
        ssh "$linux_host" "bash -lc 'set -euo pipefail; cd ${linux_dir} && git fetch origin main && git merge --ff-only origin/main && scripts/deploy.sh linux'"
        return 0
    fi
    if ! command -v desktop-file-install >/dev/null; then
        echo "Install desktop-file-utils and run this script again." >&2
        exit 1
    fi

    scripts/package.sh --no-archive

    local package=dist/Lumenfin
    local bin_dir="$HOME/.local/bin"
    local data_dir=${XDG_DATA_HOME:-$HOME/.local/share}
    local icon="$data_dir/icons/lumenfin.png"
    local name staged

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

    if is_lumenfin_running "$bin_dir/lumenfin"; then
        echo "Installed Lumenfin update. Restart Lumenfin from the in-app banner to apply."
    else
        echo "Installed Lumenfin. Open it from the application menu."
    fi
}

deploy_ios() {
    echo "==> Deploying Lumenfin for iOS..."
    if [[ $(uname -s) == Darwin ]]; then
        ios/scripts/deploy-to-iphone.sh "$ios_device"
        return 0
    fi

    if ! command -v rsync >/dev/null; then
        echo "Install rsync and run this script again." >&2
        exit 1
    fi
    if ! command -v ssh >/dev/null; then
        echo "Install ssh and run this script again." >&2
        exit 1
    fi

    local ssh_ctl_dir ssh_ctl_path cleanup_cmd
    ssh_ctl_dir=$(mktemp -d "${TMPDIR:-/tmp}/lumenfin-ssh-ios.XXXXXXXX")
    ssh_ctl_path="$ssh_ctl_dir/ctl"
    printf -v cleanup_cmd 'ssh -o ControlPath=%q -O exit %q >/dev/null 2>&1 || true; rm -rf -- %q' \
        "$ssh_ctl_path" "$ios_host" "$ssh_ctl_dir"
    trap "$cleanup_cmd" RETURN

    local ssh_mux_opts=(-o ControlMaster=auto -o "ControlPath=$ssh_ctl_path" -o ControlPersist=60)
    local rsync_rsh
    printf -v rsync_rsh 'ssh %q %q %q %q %q %q' "${ssh_mux_opts[@]}"

    echo "Syncing ios/ to ${ios_host}:${ios_dir}/..."
    rsync -az --delete \
        -e "$rsync_rsh" \
        --exclude DerivedData \
        --exclude Lumenfin.xcodeproj \
        --exclude .DS_Store \
        ios/ "${ios_host}:${ios_dir}/"

    local ssh_flags=("${ssh_mux_opts[@]}")
    if [[ -t 0 && -t 1 ]]; then
        ssh_flags+=(-t)
    fi

    local quoted_device
    printf -v quoted_device '%q' "$ios_device"
    ssh "${ssh_flags[@]}" "$ios_host" "bash ${ios_dir}/scripts/deploy-to-iphone.sh ${quoted_device}"
}

deploy_sync() {
    echo "==> Deploying Lumenfin Sync Server..."
    local d1_id="ed5fe164-f3b5-4a5a-a804-5191424238bd"
    if [[ -x sync-server/node_modules/.bin/cf ]]; then
        (cd sync-server && bash apply-schema.sh "$d1_id" && ./node_modules/.bin/cf deploy)
        return 0
    fi

    if ! command -v rsync >/dev/null || ! command -v ssh >/dev/null; then
        echo "Install rsync and ssh (or run npm ci in sync-server/) and try again." >&2
        exit 1
    fi

    if [[ -n "$(git status --porcelain -- sync-server 2>/dev/null)" ]] || [[ "$(git rev-parse HEAD 2>/dev/null)" != "$(git rev-parse origin/main 2>/dev/null)" ]]; then
        echo "Syncing sync-server/ to ${sync_host}:${sync_dir}/..."
        rsync -az --delete \
            --exclude node_modules \
            --exclude .cloudflare \
            sync-server/ "${sync_host}:${sync_dir}/"
    else
        ssh "$sync_host" "bash -lc 'set -euo pipefail; cd ${sync_dir}/.. && git fetch origin main && git merge --ff-only origin/main'"
    fi

    ssh "$sync_host" "bash -lc 'set -euo pipefail; cd ${sync_dir} && bash apply-schema.sh ${d1_id} && ./node_modules/.bin/cf deploy'"
}

run_targets=()
(( deploy_sync_flag == 1 )) && run_targets+=(sync)
(( deploy_linux_flag == 1 )) && run_targets+=(linux)
(( deploy_ios_flag == 1 )) && run_targets+=(ios)

if (( ${#run_targets[@]} == 1 )); then
    "deploy_${run_targets[0]}"
else
    log_dir=$(mktemp -d "${TMPDIR:-/tmp}/lumenfin-deploy-logs.XXXXXXXX")
    trap 'rm -rf -- "$log_dir"' EXIT
    pids=()
    for target in "${run_targets[@]}"; do
        ( "deploy_${target}" ) >"$log_dir/$target.log" 2>&1 &
        pids+=("$!")
    done
    status=0
    for i in "${!run_targets[@]}"; do
        target="${run_targets[$i]}"
        target_rc=0
        wait "${pids[$i]}" || target_rc=$?
        cat "$log_dir/$target.log"
        if (( target_rc != 0 && status == 0 )); then
            status=$target_rc
        fi
    done
    exit "$status"
fi
