---
name: port-to-ios
description: "Port a Lumenfin desktop feature (src/) to the native SwiftUI iOS app (ios/Lumenfin). From Linux, launches a fresh worktree thread on the linked macOS environment (apple) targeting the desktop commit on origin/main. On macOS, reads the desktop commit, implements the Swift port with unit tests, and verifies on the iOS Simulator via verify-ios."
---

# Port Desktop Feature to iOS

Use this skill whenever the user says "port to ios" or asks to port a desktop commit or feature under `src/` to `ios/Lumenfin`. Follow the section matching your current OS (`uname -s`).

## On Linux (Launch a Mac Thread)

1. **Resolve the desktop commit(s):**
   - Use the SHA or range the user named, or default to `HEAD`.
   - Confirm the commit is reachable from `origin/main` (`git fetch origin main && git merge-base --is-ancestor <sha> origin/main`).
   - If the commit is not on `origin/main` yet, include `git diff --binary origin/main..HEAD` in the launch prompt or tell the user to run `ship it` first so the Mac worktree starts cleanly from `origin/main`.
2. **Filter out Linux-only changes:**
   - Run `git show --stat <sha>`.
   - Ignore Linux-only subsystems (`src/mpris.rs`, `src/discord.rs`, `src/video.c`, `crates/wayland-video/`). If every changed file is Linux-only, tell the user and stop.
3. **Locate the linked Mac environment and project:**
   - Call `t3_environment_links` and pick the linked macOS environment (usually `apple`). If none is linked, call `t3_environment_link` with `hint: "apple"` and stop until the user approves it.
   - Call `t3_project_list` with that `environmentId` and find the `lumenfin` project (`github.com/juanakajuan/lumenfin`).
4. **Launch a top-level worktree thread on macOS:**
   - Call `t3_thread_launch` with:
     - `environmentId`: the Mac `environmentId`
     - `projectId`: the Mac `lumenfin` `projectId`
     - `title`: `"Port <short feature name> to iOS"`
     - `workspaceStrategy`: `{"type": "worktree", "baseRef": "origin/main", "startFromOrigin": true}`
     - `message`: a tight kickoff containing:
       1. Instruction to read `.agents/skills/port-to-ios/SKILL.md` (On macOS section) and `.agents/skills/verify-ios/SKILL.md`.
       2. The exact desktop commit SHA(s) to inspect via `git show <sha>`.
       3. A concise summary of the user-facing goal, edge cases, and mapped `ios/` target files.
       4. Instruction to run `LumenfinTests`, verify on the iOS Simulator, commit cleanly on the worktree branch, and stop without running `scripts/ship.sh`.
5. **Reply with the thread link:**
   - Output the returned `link` verbatim so the user can open and watch the Mac thread.

## On macOS (Implement and Verify the iOS Port)

1. **Read the desktop source commit:**
   - Run `git show <sha>` and extract the exact user-facing behavior, data shapes, caching, error handling, and test cases.
2. **Map desktop Rust modules to iOS Swift files:**

| Desktop (`src/`) | iOS (`ios/Lumenfin/`) |
|---|---|
| `src/addon.rs` | `Core/AddonClient.swift`, `Core/Models.swift` |
| `src/details_enrichment.rs` | `Core/DetailsEnrichmentService.swift` |
| `src/ui/details.rs` | `Views/DetailView.swift` |
| `src/main.rs`, `src/store.rs` | `Core/AppStore.swift`, `Core/Models.swift` |
| `src/i18n.rs` | `Core/LumenfinI18n.swift` |
| `src/calendar.rs`, `src/downloads.rs` | `Views/CalendarView.swift`, `Core/DownloadManager.swift`, `Views/DownloadsView.swift` |
| `src/player.rs`, `src/ui/player.rs` | `Player/` |

   Search `ios/Lumenfin/` when a feature spans additional views or services.
3. **Implement idiomatic Swift 6 + SwiftUI:**
   - Match the desktop contract and edge cases while following existing iOS patterns (`actor`, `async/await`, `LumenfinTheme`, `LumenfinI18n`).
   - Do not add disallowed comments (`tests/no_comments.rs` scans `.swift` files too).
4. **Add unit tests:**
   - Add or extend tests in `ios/LumenfinTests/` covering the same edge cases as the Rust unit tests.
5. **Verify on the real iOS Simulator:**
   - Follow `.agents/skills/verify-ios/SKILL.md`.
   - Run unit tests:
     ```bash
     .agents/skills/verify-ios/scripts/control-lumenfin-ios test --run-id <run-id> --suite unit
     ```
   - Launch and drive the affected screen on the iOS Simulator via `device_list`, `device_open`, and `device_screenshot` to prove the ported UI works visually.
   - Run teardown (`$AD close` and `control-lumenfin-ios cleanup --run-id <run-id>`).
6. **Commit and hand back:**
   - Commit the verified `ios/` changes on the worktree branch with a Conventional Commit message (`feat(ios): ...` or `fix(ios): ...`).
   - Do not run `scripts/ship.sh` until the user says "ship it".
