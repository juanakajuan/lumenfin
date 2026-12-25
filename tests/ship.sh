#!/usr/bin/env bash
set -euo pipefail
sandbox=$(mktemp -d)
trap 'rm -rf "$sandbox"' EXIT
mkdir -p "$sandbox/main/scripts"
cp scripts/ship.sh "$sandbox/main/scripts"
cd "$sandbox/main"
git init -qb main
git config user.name Test
git config user.email test@example.invalid
git init --bare -q ../origin
git remote add origin ../origin
printf '%s\n' '#!/bin/sh' 'echo "$*" >> ../deployments' >scripts/deploy.sh
chmod +x scripts/deploy.sh
git add .
git commit -qm initial
git worktree add -qb topic ../topic
cd ../topic
mkdir -p src ios
touch docs
if scripts/ship.sh invalid; then exit 1; fi
scripts/ship.sh 'docs: test'
test ! -e ../deployments
mkdir -p src/app
touch src/app/tests_nav.rs
scripts/ship.sh 'test: unit test only'
test ! -e ../deployments
touch ios/a
scripts/ship.sh 'feat(ios): test'
touch src/b
scripts/ship.sh 'feat: test'
git mv src/b ios/b
scripts/ship.sh 'feat: move'
diff -u <(printf 'ios\nlinux\nlinux ios\n') ../deployments
test "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)"
echo main >../main/docs
git -C ../main commit -qam change
echo other >docs
if scripts/ship.sh 'docs: conflict'; then exit 1; fi
test -z "$(git -C ../main status --porcelain)"
cd ../main
touch Cargo.lock
scripts/ship.sh 'build: lock'
test "$(tail -1 ../deployments)" = linux
