# Project Rules

## Shipping Shortcut ("ship it")

When the user says **"ship it"** (case-insensitive):

1. Stage and commit any verified, uncommitted changes on the current branch with a Conventional Commit message (if changes exist).
2. Merge the current branch into `main` (fast-forward when possible; use the `main` checkout if working in a git worktree).
3. Push `main` to `origin`.
4. Deploy only the platform(s) touched by the shipped changes from the `main` checkout:
   - iOS-only changes (`ios/`): run `scripts/deploy.sh ios`.
   - Linux desktop-only changes (`src/`, `crates/`, `assets/`, `Cargo.*`, `build.rs`): run `scripts/deploy.sh linux`.
   - Changes affecting both platforms: run `scripts/deploy.sh all`.
   - Changes affecting neither platform (for example docs or `sync-server/` only): skip `scripts/deploy.sh`.

Only run this sequence when checks for the current change have already passed. If a check fails or the merge cannot proceed cleanly, stop and report the blocker instead of forcing it.

## Visual Progress Screenshots (Required)

For any UI, visual, HUD, shader, or layout work in Deepvein:

1. **Share progress screenshots** whenever there is visual progress to show (at milestones and when changes are ready), embedded using Markdown image syntax with absolute file paths. Do not capture or compare before/after screenshots.
2. **Inspect every screenshot yourself** (`read_file` on the `.png`) before showing it to the user to catch clipping, overlap, low contrast, or unreadable text.
