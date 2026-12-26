#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

main=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
if [[ "$main" == "$PWD" ]]; then
    echo "Build cache not copied: this is the main checkout."
    exit 0
fi

mkdir -p target

seed_profile() (
    profile=$1
    shift
    seed="$main/target/$profile"

    skip() {
        echo "$profile build cache not copied: $1"
        exit 0
    }

    [[ ! -e "target/$profile" ]] || skip "target/$profile already exists."
    [[ -f "$seed/.cargo-lock" ]] || skip "build the main checkout first."

    for name in .cargo-lock .cargo-build-lock .cargo-artifact-lock; do
        [[ -e "$seed/$name" ]] || continue
        exec {lock}<"$seed/$name"
        flock --shared --nonblock "$lock" || skip "the main checkout is building."
    done

    staged=$(mktemp -d target/seed.XXXXXXXX)
    trap 'rm -rf -- "${staged:?}"' EXIT

    cp -a --reflink=always "$seed" "$staged/$profile" 2>/dev/null ||
        skip "this filesystem cannot share file blocks."
    rm -rf -- "${staged:?}/$profile/incremental"
    cp -- "$main/target/CACHEDIR.TAG" "$staged/"
    cargo clean --quiet --locked --target-dir "$staged" --workspace "$@"
    cp -n -- "$staged/CACHEDIR.TAG" target/
    mv -T -- "$staged/$profile" "target/$profile"
    echo "Copied $profile dependency builds from $main."
)

seed_sync_node_modules() (
    seed="$main/sync-server/node_modules"

    skip() {
        echo "sync-server node_modules not copied: $1"
        exit 0
    }

    [[ -d sync-server ]] || exit 0
    [[ ! -e sync-server/node_modules ]] || skip "sync-server/node_modules already exists."
    [[ -d "$seed" ]] || skip "install sync-server dependencies in the main checkout first."
    cmp -s "$main/sync-server/package-lock.json" sync-server/package-lock.json 2>/dev/null ||
        skip "sync-server/package-lock.json differs from $main."

    staged=$(mktemp -d sync-server/.seed-node-modules.XXXXXXXX)
    trap 'rm -rf -- "${staged:?}"' EXIT

    cp -a --reflink=always "$seed" "$staged/node_modules" 2>/dev/null ||
        skip "this filesystem cannot share file blocks."
    mv -T -- "$staged/node_modules" sync-server/node_modules
    echo "Copied sync-server node_modules from $main."
)

pids=()
seed_profile debug &
pids+=("$!")
seed_profile release --release &
pids+=("$!")
seed_sync_node_modules &
pids+=("$!")

status=0
for pid in "${pids[@]}"; do
    wait "$pid" || status=$?
done
exit "$status"
