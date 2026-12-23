# Lumenfin iOS verification map

This directory is the maintained source for verifying the user-facing behavior of Lumenfin iOS (`com.juanix.lumenfin`). Read this index before driving the app, then follow the matching feature file as the recipe.

## Baseline preconditions

- Run `.agents/skills/verify-ios/scripts/control-lumenfin-ios launch --run-id <run-id>` so `Lumenfin.app` is cleanly installed (fresh empty app container by default; pass `--keep-data` only for upgrade tests) and the local Stremio + media fixture server is running.
- Run `.agents/skills/verify-ios/scripts/control-lumenfin-ios doctor --run-id <run-id>` and require `ok: true` before driving.
- Bind `agent-device` via `device_list` and `device_open` for the same simulator UDID (`sim_id`), and set `$AD` to the returned bound command path.
- Start baseline UI sessions with the local fixture add-on installed (`--launch-args --verify-addon --launch-args "<manifest_url>"`), which deterministically provides movie `Fixture MKV Test` (`lumenfix:movie-1`), series `Fixture Series Test` (`lumenfix:series-1`, with episodes dated `-2d`, `0d`, and `+2d` relative to local device date), byte-range video streams, and WebVTT subtitles.
- Never drive two runs concurrently against the same simulator UDID.

## Driving conventions

- Start every recipe from the baseline state unless its preconditions state otherwise.
- Prefer `agent-device` snapshot `@eN` refs, exact semantic selectors (`label="..."`, `role=...`), and `find "<substring>" click` (for composite labels or `PlayerView`/`popupbutton` targets) over screen coordinates. Never use `~=` regex syntax in `agent-device` selectors.
- Before calling `fill` on a non-empty iOS search/text field, clear it via its UI button (`'label="Clear text"'`, `'label="Clear search"'`, or `'label="Clear episode search"'`) so iOS 27 Simulator does not hit HID backspace errors.
- Use `"$AD" back --settle` to pop a `NavigationStack` view rather than tapping a nav-bar back button whose label collides with a tab bar button (e.g. `"Board"`).
- Treat quoted UI labels, tab names, and flags as literal strings matching the SwiftUI English defaults.
- Run every UI launch, tap, text entry, scroll, and PNG capture through `$AD` (`agent-device`); use `device_screenshot` when inspecting visually.
- Use `.agents/skills/verify-ios/scripts/control-lumenfin-ios requests --run-id <run-id>` to prove HTTP side effects against the fixture server.
- Restore or clear mutated app state (extra profiles, PIN locks, custom themes, downloads) when moving to an unrelated recipe, and never delete `.audit/verify-ios-evidence/<run-id>/` during cleanup.

## Proof and skip reporting

- Capture both the user action and the resulting state, not only the final screen.
- UI proof includes `snapshot -i` output (or settled action diff) plus a PNG screenshot saved under `.audit/verify-ios-evidence/<run-id>/`.
- Network and playback proof includes the fixture server request log (`control-lumenfin-ios requests --run-id <run-id>`) confirming expected `200`/`206` responses.
- Persistence proof checks the mutated value from a second view or after an app relaunch (`$AD open com.juanix.lumenfin --relaunch`).
- Record the feature ID and entry point used alongside saved artifacts.
- Report any unreachable path with the attempted command and exact unmet precondition (for example: no Cloud Sync server running, iPhone Simulator lacks PiP support, or offline environment lacks external Official/Community directory).
- Never claim a skipped entry point was verified through a different path.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the user-visible behavior. It then uses exactly four H2 sections in this order:

1. `Sub-features` lists short IDs with one line for each behavior.
2. `How to get to it (user POV)` lists every user entry point.
3. `Driving it with agent-device` starts with `Preconditions:` and uses labeled bullets pairing each user action with an exact command and observable result.
4. `Gotchas` lists traps that can waste or invalidate a verification run.

Keep implementation details out of the map. Name only user paths, stable handles, required state, commands, and observable proof.

## Features

- [Board, Search, and Discover](./board-search-and-discover.md) covers the Board catalog rails, inline search (catalog search, media-type filters, smart URL/IMDb inputs), and Discover type/catalog/genre browsing.
- [Details and Stream Picker](./details-and-stream-picker.md) covers Movie and Series detail screens, Watch Later/Following/Favorites/custom lists, episode and digital release notifications, per-title watch stats, episode search and season navigation, and the Stream Picker sheet into playback.
- [Playback and Player Controls](./playback-and-player-controls.md) covers landscape KSPlayer playback, timeline scrubbing, speed/aspect/lock controls, Audio & Subtitles drawers (Tracks, Style, Sync, Audio Channels), Playback Settings, Up Next/Skip overlays, telemetry overlay, and clean portrait return.
- [Watchlist, Downloads, Calendar, and Watch Stats](./library-downloads-and-calendar.md) covers Watchlist lists (Watch Later, Following, Favorites, Watched, custom lists), Watch Stats, Continue Watching history, offline Downloads management, and the Calendar episode schedule.
- [Add-ons, Profiles, and Settings](./addons-profiles-and-settings.md) covers Settings search, Stremio add-on install/filter/detail/remove, profile creation/switching/PIN lock, Watch Stats access, themes and interface language, player/subtitle preferences (including Background Play), and Cloud Sync account boundaries.
