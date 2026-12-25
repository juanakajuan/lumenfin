#!/usr/bin/env bash
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
branch=$(git symbolic-ref --short HEAD)
main=$(git worktree list --porcelain | awk '/^worktree / {path=substr($0,10)} /^branch refs\/heads\/main$/ {print path}')
[[ -n "$main" ]] || { echo 'Check out main first.' >&2; exit 1; }
if [[ "$branch" != main && -n "$(git -C "$main" status --porcelain)" ]]; then
    echo 'The main checkout has changes.' >&2
    exit 1
fi
base=$(git rev-parse main)
if [[ "$branch" == main ]]; then base=$(git rev-parse origin/main); fi
if [[ -n "$(git status --porcelain)" ]]; then
    [[ ${1:-} =~ ^[a-z]+(\([[:alnum:]_./-]+\))?\!?:[[:space:]][^[:space:]] ]] || {
        echo 'Supply a Conventional Commit message.' >&2
        exit 1
    }
    git add -A
    git commit -m "$1"
fi
tip=$(git rev-parse HEAD)
cd "$main"
[[ $(git branch --show-current) == main && ( "$branch" == main || $(git rev-parse HEAD) == "$base" ) ]]
git merge-tree --write-tree HEAD "$tip" >/dev/null
git merge --ff --no-edit "$tip"
git push origin main
linux=0
ios=0
sync=0
while IFS= read -r -d '' path; do
    case "$path" in
        ios/*) ios=1 ;;
        sync-server/*) sync=1 ;;
        src/*/tests.rs|src/*/tests_*.rs|src/*/*/tests.rs|src/*/*/tests_*.rs) ;;
        src/*|crates/*|assets/*|Cargo.*|build.rs) linux=1 ;;
    esac
done < <(git diff --no-renames --name-only -z "$base" HEAD)
targets=()
(( sync == 1 )) && targets+=(sync)
(( linux == 1 )) && targets+=(linux)
(( ios == 1 )) && targets+=(ios)
if (( ${#targets[@]} > 0 )); then
    scripts/deploy.sh "${targets[@]}"
fi
