# Project Rules

## Shipping Shortcut ("ship it")

When the user says **"ship it"** (case-insensitive):

1. Stage and commit any verified, uncommitted changes on the current branch with a Conventional Commit message (if changes exist).
2. Merge the current branch into `main` (fast-forward when possible; use the `main` checkout if working in a git worktree).
3. Push `main` to `origin`.
4. Run `scripts/deploy.sh all` from the `main` checkout to build and deploy all platforms (Linux desktop to `~/.local/bin` and iOS to iPhone).

Only run this sequence when checks for the current change have already passed. If a check fails or the merge cannot proceed cleanly, stop and report the blocker instead of forcing it.
