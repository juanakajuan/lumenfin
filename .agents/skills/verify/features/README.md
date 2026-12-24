# Lumenfin desktop verification map

This directory is the maintained source for verifying the user-facing behavior of the Lumenfin Linux desktop app. Read this index before driving the app, then follow the matching feature file as your recipe.

## Baseline preconditions

- Build the current checkout with `cargo build --locked` (or pass `--build` to `launch`).
- Start an isolated session with `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>`.
- Confirm `control-lumenfin doctor --run-id <run-id>` exits `0` with `healthy: true`, `isolated_profile: true`, `profile_mode: "0o600"`, and `Lumenfin Fixture` present in `profile_summary.addons`.
- Keep the viewport at `1280x820`, `100%` UI scale, and `Minimalistic` navigation unless a recipe explicitly changes them.
- Never drive an instance outside `/tmp/lumenfin-verify-<run-id>/`, and never touch `~/.local/share/lumenfin/profile.json`.

## Driving conventions

- Start each recipe from the seeded baseline state unless its `Preconditions:` section specifies otherwise.
- Prefer keyboard shortcuts (`1`-`6`, `0`, `Ctrl+K`, `Ctrl+=`, `Ctrl+-`, `Ctrl+0`, `Ctrl+/`, `Esc`, and playback keys) over coordinate clicks whenever a keyboard path exists.
- Wait on real state transitions with `wait-request` and `wait-profile` instead of long fixed sleeps.
- Inspect a screenshot before retrying a coordinate click if layout geometry shifts.
- Run CLI checks through `control-lumenfin cli --run-id <run-id> -- <args>` so they share the isolated `XDG_DATA_HOME`.
- Run `control-lumenfin cleanup --run-id <run-id>` after every run, including failed runs. Cleanup removes scratch state and tracked processes while keeping `.audit/verify-evidence/<run-id>/`.

## Proof and skip reporting

- Capture both the user action and the resulting state, not only the final screen.
- UI proof includes before and after screenshots in `.audit/verify-evidence/<run-id>/`, `diff-images` output when proving visual or video-frame change, and matching `profile` or `requests` JSON snapshots.
- Persistence proof includes `relaunch` followed by `doctor` and a fresh `profile` check.
- CLI proof includes the exact command, stdout, stderr, and exit code.
- Record the feature ID and entry point used with each artifact.
- Report an unreachable path with the attempted route and the exact unmet prerequisite (live internet catalog, Cloud Sync server, LAN DLNA renderer, local Discord IPC, or Wayland compositor).
- Never report a skipped entry point as verified through a different path.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the user-visible behavior. It then uses four H2 sections in this order.

1. `Sub-features` lists short IDs with one line for each behavior.
2. `How to get to it (user POV)` lists every user entry point.
3. `Driving it with control-lumenfin` starts with `Preconditions:` and uses labeled bullets that pair each user action with an exact command and observable result.
4. `Gotchas` lists traps that can waste or invalidate a verification run.

Keep implementation details out of the map. Name only user paths, stable handles, required state, commands, and observable proof.

## Features

- [Board, search, discover, and details](./board-search-and-details.md) covers spotlight hero, catalog shelves, search history and URL paste, discover filters, and movie or series details with streams.
- [Playback and resume](./playback-and-resume.md) covers embedded libmpv video, proxy-header and subtitle isolation, player controls, debug HUD, skip segments, autoplay, and watch progress persistence.
- [Library, calendar, watch stats, and downloads](./library-calendar-and-stats.md) covers watchlist built-in and custom lists, derived Watched and Rated tabs (1–5 star ratings), Continue Watching, Watch Stats, Downloads, Calendar, and release alerts.
- [Add-ons and CLI import](./addons.md) covers the Add-ons screen, URL modal, search-bar manifest install, uninstall, and `--import-addon --check`.
- [Settings, profiles, and zoom](./settings-profiles-and-zoom.md) covers Settings sections, navigation styles, themes, UI zoom, user profiles with PIN lock, Cloud Sync prerequisites, and `profile.json` persistence.
