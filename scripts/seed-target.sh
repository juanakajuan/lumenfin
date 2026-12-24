#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

main=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
if [[ "$main" == "$PWD" ]]; then
    echo "Build cache not copied: this is the main checkout."
    exit 0
fi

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

    mkdir -p target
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

seed_profile debug
seed_profile release --release
