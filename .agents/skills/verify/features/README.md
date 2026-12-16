# Lumenfin verification map

This directory is the maintained source for verifying the user-facing behavior of Lumenfin. Read this index before driving the app, then follow the matching feature file as the recipe.

## Baseline preconditions

- Build the current binary with `cargo build --locked` (or pass `--build` to `launch`).
- Launch an isolated instance with `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>` outside the sandbox so `Xvfb` can bind `/tmp/.X11-unix` and render at `1280x820`.
- Keep state inside `/tmp/lumenfin-verify-<run-id>` (`XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, and isolated `downloads/`). Never touch `~/.local/share/lumenfin/profile.json`.
- Confirm baseline seeding installed `Lumenfin Fixture` (providing movies `The Matrix` and `Interstellar`, series `Breaking Bad` and `Lumenfin Fixture Show` (`lfx-calendar-show`) with current-month episodes, TorBox and direct streams, WebVTT subtitles, and a secondary `Fixture Nightly` manifest).
- Run `.agents/skills/verify/scripts/control-lumenfin doctor --run-id <run-id>` and require `healthy: true`, `build_matches_disk: true`, `profile_mode: "0o600"`, and `1280x820` geometry.
- Never drive a Lumenfin instance that was not started by this verification run.

## Driving conventions

- Start every recipe from the baseline Board state (`1`, `100%` UI scale, `Minimalistic` nav style) unless its preconditions say otherwise.
- Prefer keyboard shortcuts and the `--import-addon` CLI over pointer clicks. Use window-relative `control-lumenfin click <x> <y>` only when no keyboard shortcut exists.
- Treat every command as literal. Keep quoted strings, keysyms, and flags unchanged.
- Read live fixture URLs (`fixture_manifest`, `extra_manifest`, `direct_clip_url`, `downloads_dir`) from `control-lumenfin info --run-id <run-id>` instead of guessing ports.
- Wait on observable state (`wait-profile`, `wait-request`) rather than blind sleeps wherever a persisted or HTTP side effect occurs.
- Restore altered preferences or uninstall temporary test add-ons when chaining recipes in one run. Always finish with `control-lumenfin cleanup --run-id <run-id>`, which removes scratch state while keeping `.audit/verify-evidence/<run-id>/`.

## Proof and skip reporting

- Capture both the user action and the resulting state, not only the final screen.
- UI proof includes before/after screenshots with Lumenfin UI visible plus `diff-images` when verifying frame motion, pause stillness, or seek jumps.
- Persistence proof includes `control-lumenfin profile` output (confirming `0o600` mode and saved JSON fields) and, for restart-durable settings or CLI imports, a `relaunch` check.
- Protocol proof includes `control-lumenfin requests` confirming expected HTTP paths, status codes, `Range` delivery (`206`), and subtitle header isolation (`x_fixture: null` on `/demo.vtt`).
- CLI proof includes the command, stdout, stderr, and exit code.
- Record the feature ID and entry point used with every artifact.
- Report an unreachable path with the attempted command and the unmet precondition. Do not claim a skipped entry point was verified through another path.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the user-visible behavior. It then uses exactly four H2 sections in this order:

1. `Sub-features` lists short IDs with one line for each behavior.
2. `How to get to it (user POV)` lists every user entry point.
3. `Driving it with control-lumenfin` starts with `Preconditions:` and uses labeled bullets pairing each user action with an exact command and observable result.
4. `Gotchas` lists traps that can waste or invalidate a verification run.

Keep implementation details out of the map. Name only user paths, stable handles, required state, commands, and observable proof.

## Features

- [Manage add-ons](./addons.md) covers opening Add-ons, installing via modal or Search bar, uninstalling non-core add-ons, core Cinemeta protection, and the `--import-addon` CLI.
- [Search and inspect titles](./search-and-details.md) covers keyboard search, query results and history persistence, clearing search, opening Details, and filtering streams with `All` / `TorBox`.
- [Play, seek, control, and resume video](./playback-and-resume.md) covers embedded libmpv playback, pause stillness, SeekBar and keyboard seeking, headerless subtitles, debug telemetry, volume persistence, and resume to watched completion.
- [Save to Library and track Calendar](./library-and-calendar.md) covers toggling Library and Watched status, viewing Library and Continue Watching, browsing Calendar episodes, and exporting `.ics` schedules.
- [Configure Settings and UI zoom](./settings-and-zoom.md) covers Settings navigation and search, Account Cloud Sync, switching Minimalistic/Standard navigation styles, UI zoom shortcuts and presets, Keyboard Shortcuts modal, and persistence across relaunch.
