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

## Visual Changes (Before & After Screenshots)

Whenever making UI, layout, styling, icon, or other visual changes in either the Linux desktop app or the iOS app:

1. Capture **before** and **after** screenshots of the affected screens/elements (using the `verify` skill for Linux desktop and `verify-ios` for iOS, or before/after asset renders when changing standalone icons/artwork).
2. Show the before and after images directly inline in the conversation (for example, side-by-side in an `html_render` visual or embedded Markdown images) so the user can inspect the visual difference immediately without opening the app themselves.
3. If a screenshot cannot be captured in the current environment (for example, a simulator or display host is unreachable), state the exact blocker instead of skipping silently.
