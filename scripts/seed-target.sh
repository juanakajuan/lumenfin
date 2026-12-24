#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."

skip() {
    echo "Build cache not copied: $1"
    exit 0
}

main=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
seed="$main/target/debug"

[[ "$main" != "$PWD" ]] || skip "this is the main checkout."
[[ ! -e target/debug ]] || skip "target/debug already exists."
[[ -f "$seed/.cargo-lock" ]] || skip "build the main checkout first."

for name in .cargo-lock .cargo-build-lock .cargo-artifact-lock; do
    [[ -e "$seed/$name" ]] || continue
    exec {lock}<"$seed/$name"
    flock --shared --nonblock "$lock" || skip "the main checkout is building."
done

mkdir -p target
staged=$(mktemp -d target/seed.XXXXXXXX)
trap 'rm -rf -- "${staged:?}"' EXIT

cp -a --reflink=always "$seed" "$staged/debug" 2>/dev/null ||
    skip "this filesystem cannot share file blocks."
rm -rf -- "${staged:?}/debug/incremental"
cp -- "$main/target/CACHEDIR.TAG" "$staged/"
cargo clean --quiet --locked --target-dir "$staged" --workspace
cp -n -- "$staged/CACHEDIR.TAG" target/
mv -T -- "$staged/debug" target/debug
echo "Copied dependency builds from $main."
