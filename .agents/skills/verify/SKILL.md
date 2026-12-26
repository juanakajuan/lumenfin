---
name: verify
description: "Build, launch, and drive the real Lumenfin Linux desktop app (Rust GPUI and libmpv) on an isolated Xvfb display with a deterministic loopback Stremio, media, subtitle, and skip-segment server. Use whenever proving Lumenfin desktop navigation, add-on installation, search, discover, details, library lists, watch stats, calendar, settings, profiles, zoom, or video and subtitle playback."
---

# Verify Lumenfin desktop

Drive the real Lumenfin Linux desktop app (`src/`, Rust GPUI 0.3, `libmpv`) on an isolated `1280x820` Xvfb display backed by a local HTTP fixture server.

Read [features/README.md](features/README.md) before driving a feature. Each sibling file under `features/` is the maintained recipe for that user-facing area.

## Surface and isolation

- **Primary app:** Linux desktop Rust GPUI application (`target/debug/lumenfin`) with embedded video rendering (`lumenfin-video` over SHM or raw pipe on X11, and Wayland EGL subsurface on Wayland desktops) plus the `--import-addon` CLI command. The repository also contains an iOS app under `ios/` (verified by `.agents/skills/verify-ios/`) and a Cloudflare sync worker under `sync-server/`.
- **Run isolation:** Each `--run-id` gets a dedicated Xvfb display (`1280x820x24`), a loopback fixture HTTP server on an ephemeral `127.0.0.1` port, and isolated `XDG_DATA_HOME`, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, and `XDG_DOWNLOAD_DIR` directories inside `/tmp/lumenfin-verify-<run-id>/`.
- **Concurrent safety:** Multiple runs with distinct `--run-id` values can run side by side without touching `~/.local/share/lumenfin/profile.json`. Never reuse an active `--run-id`, and never target a live user session outside `/tmp/lumenfin-verify-<run-id>/`.
- **Tool discovery across git worktrees:** `control-lumenfin` prepends `.audit/usr/bin` and `.audit/usr/lib` from the current checkout, the main git repository root (when running in a worktree), and optional `LUMENFIN_VERIFY_TOOLS_DIR` to locate `Xvfb` and `xdotool`. ImageMagick (`import`, `identify`, `compare`), `ffmpeg`, and Python `PyQt6` are resolved from the host environment.

## Launch

Build the debug binary once (or pass `--build` to `launch`), then start one long-lived isolated verification instance:

```bash
cargo build --locked
.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>
```

Options for `launch`:

- `--run-id <id>`: explicit run identifier. Defaults to a timestamped ID and is saved in `.audit/verify-current-run` (or overridden per command with `LUMENFIN_VERIFY_RUN` or `--run-id`).
- `--build`: run `cargo build --locked` before starting.
- `--bin <path>`: path to an alternate binary (defaults to `target/debug/lumenfin`).
- `--evidence-dir <path>`: custom proof directory outside `/tmp/lumenfin-verify-<run-id>/` (defaults to `.audit/verify-evidence/<run-id>/`).
- `--no-seed`: start with an empty profile instead of installing `Lumenfin Fixture` and opening Board.

What `launch` does from an empty data directory:

1. Creates `/tmp/lumenfin-verify-<run-id>/{data,config,cache,downloads}` and `.audit/verify-evidence/<run-id>/`, and writes `user-dirs.dirs` pointing `XDG_DOWNLOAD_DIR` to the isolated downloads folder.
2. Generates a deterministic 8-second `1280x720` 24fps H.264 and AAC test clip with `ffmpeg`.
3. Starts Xvfb (`1280x820x24`, `-nolisten tcp`) and `fixture-server.py`, then waits for `GET /health` to return HTTP `200`.
4. Launches `lumenfin` with `XDG_SESSION_TYPE=x11`, `QT_QPA_PLATFORM=xcb`, `WAYLAND_DISPLAY` unset, `CARGO_MANIFEST_DIR` unset, and all four skip-segment base URLs (`LUMENFIN_INTRODB_URL`, `LUMENFIN_THEINTRODB_URL`, `LUMENFIN_ANISKIP_URL`, `LUMENFIN_ARM_URL`) pointed at the loopback fixture server.
5. Waits for the `Lumenfin` window to map on Xvfb and paint more than 8 distinct colors.
6. Unless `--no-seed` is passed, presses `0`, types the loopback `fixture_manifest` URL and `Return`, waits for `Lumenfin Fixture` in `profile.json`, presses `Escape` then `1`, and waits for an HTTP `200` on `/stremio/fixture/catalog/`.

**Ready signal:** `launch` exits `0` and prints the JSON run state containing `run_id`, `display`, `window_id`, `xvfb_pid`, `fixture_pid`, `app_pid`, `fixture_url`, `fixture_manifest`, `extra_manifest`, `direct_clip_url`, `profile_path`, `requests_log`, and `evidence_dir`. If launch fails at any step, it terminates every PID it started and deletes `/tmp/lumenfin-verify-<run-id>/`.

**Sandbox note:** Xvfb binds a Unix socket in `/tmp/.X11-unix`, and git worktrees read bundled X11 binaries from the main checkout's `.audit/usr/bin`. Run `control-lumenfin` outside a restricted sandbox when `/tmp/.X11-unix` or cross-worktree paths are blocked.

**Teardown:** Always run `control-lumenfin cleanup --run-id <run-id>` after the final drive and after any failed run. See [Cleanup](#cleanup).

## Doctor

Run this read-only health check before the first drive, after every `relaunch`, and after any unexpected failure:

```bash
.agents/skills/verify/scripts/control-lumenfin doctor --run-id <run-id>
```

`doctor` exits `0` only when `healthy` is `true` and every check passes:

- `isolated_profile`: `profile.json` lives inside `/tmp/lumenfin-verify-<run-id>/` and is not `~/.local/share/lumenfin/profile.json`.
- `xvfb_alive`, `fixture_alive`, `app_alive`: each tracked PID is alive and its `/proc/<pid>/cmdline` contains the expected token (`Xvfb`, `fixture-server.py`, `lumenfin`).
- `build_matches_disk`: the binary mtime matches the build launched for this run.
- `fixture_http_ok`: `GET <fixture_url>/health` returns HTTP `200`.
- `window_geometry`: `window_id` is mapped on `display` with width and height above `100`.
- `profile_mode` and `profile_valid_json`: when `profile.json` exists, its file mode is `0o600` and it parses as valid JSON. A seeded run fails `doctor` if `profile.json` is missing.

## Drive

Drive the single running instance serially with `.agents/skills/verify/scripts/control-lumenfin`. Omit `--run-id` only when `.audit/verify-current-run` or `LUMENFIN_VERIFY_RUN` targets the run you own.

Prefer keyboard shortcuts and state waits over coordinates and fixed sleeps:

```bash
# Batch multiple steps into a single process (avoids repeated Python startup and tool round-trips)
.agents/skills/verify/scripts/control-lumenfin batch --run-id <run-id> <<'EOF'
key --wait 0.15 ctrl+k
type --enter --wait 0.15 "matrix"
wait-request --path-contains "/stremio/fixture/catalog/movie/verify-top/search=matrix.json" --status 200
wait-profile --check search-saved
screenshot "search-matrix.png"
EOF

# Global navigation (no text input focused): 1 Board, 2 Discover, 3 Library, 4 Calendar, 5 Add-ons, 6 Settings, 0 Search
.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 3

# Open Search, type a query, submit, and wait for the fixture HTTP request and profile write
.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+k
.agents/skills/verify/scripts/control-lumenfin type --run-id <run-id> --enter --wait 0.4 "matrix"
.agents/skills/verify/scripts/control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/catalog/movie/verify-top/search=matrix.json" --status 200
.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --check search-saved

# Window-relative click (default left button 1; pass --button 3 for right-click context menus)
.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.5 200 430
.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --button 3 --wait 0.4 200 430

# Set X11 clipboard for Ctrl+V paste flows (owned by a tracked PyQt6 helper PID)
.agents/skills/verify/scripts/control-lumenfin clipboard-set --run-id <run-id> "<text>"

# Inspect isolated profile state, custom predicates, and fixture HTTP requests
.agents/skills/verify/scripts/control-lumenfin profile --run-id <run-id>
.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'data.get("ui_scale") == 120'
.agents/skills/verify/scripts/control-lumenfin requests --run-id <run-id> --path-contains "/stremio/"

# Capture screenshots into the evidence directory and compare frames with ImageMagick AE
.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> "step-before.png"
.agents/skills/verify/scripts/control-lumenfin diff-images --run-id <run-id> "step-before.png" "step-after.png"

# Run the CLI against the same isolated XDG profile
.agents/skills/verify/scripts/control-lumenfin info --run-id <run-id> | python3 -c 'import json, sys; print(json.load(sys.stdin)["extra_manifest"])' | .agents/skills/verify/scripts/control-lumenfin cli --run-id <run-id> -- --import-addon --check

# Restart the app on the same Xvfb display and profile to prove persistence across restarts
.agents/skills/verify/scripts/control-lumenfin relaunch --run-id <run-id>
```

Built-in `--check` names for `wait-profile`: `addon-installed`, `addon-removed`, `series-saved`, `series-watched`, `movie-watched`, `search-saved`, `standard-nav`, `zoom-120`, `zoom-reset`. Custom `--expr` predicates support Python literals, boolean and comparison operators, indexing, generator expressions, `any()`, `all()`, `len()`, `bool()`, and `dict` methods `get()`, `values()`, `keys()`, and `items()` against the root `data` object.

Coordinates in feature recipes assume the `1280x820` Xvfb viewport at `100%` UI scale with `Minimalistic` navigation unless a recipe states otherwise. When a GPUI layout changes and a coordinate click misses, take a screenshot to inspect the current button position before retrying.

## Evidence

Store every proof artifact inside `.audit/verify-evidence/<run-id>/` (gitignored and preserved across `cleanup`). Pass relative filenames to `screenshot` so they land directly inside `evidence_dir`.

Proof standards:

- **Exercise the real user path:** drive keyboard shortcuts, clicks, paste flows, and CLI flags. Never edit `profile.json` by hand to fake a UI mutation.
- **Capture action and resulting state:** save screenshots before and after key transitions, `diff-images` results for visual or video-frame changes, `profile` JSON snapshots, and filtered `requests` JSON logs.
- **Verify side effects:** confirm `profile.json` keeps mode `0o600`, mutations persist across `relaunch`, and fixture HTTP requests prove wire behavior (including `X-Fixture: ok` on `/resolve` and absence of `X-Fixture` on `/demo.vtt`).
- **Keep mocks at external boundaries:** `fixture-server.py` mocks only remote Stremio add-ons, media and subtitle hosts, and skip-segment APIs. Features that require external services not started by this run (live Cinemeta or Official/Community add-on directory, TVMaze/JustWatch/IMDb enrichment, a remote Cloud Sync worker, LAN DLNA renderers, local Discord IPC, Wayland EGL compositor) must be reported with their concrete prerequisite rather than weakened.
- **Record CLI runs verbatim:** capture the command, stdout, stderr, and exit code for `--import-addon` checks.

Save the profile and request logs to evidence before cleanup:

```bash
.agents/skills/verify/scripts/control-lumenfin profile --run-id <run-id> > ".audit/verify-evidence/<run-id>/profile.json"
.agents/skills/verify/scripts/control-lumenfin requests --run-id <run-id> > ".audit/verify-evidence/<run-id>/requests.json"
```

## Cleanup

Run `cleanup` after every passing or failed run so no Xvfb, fixture server, clipboard helper, or app process outlives the run:

```bash
.agents/skills/verify/scripts/control-lumenfin cleanup --run-id <run-id>
```

Cleanup guarantees:

- Stops only the exact tracked PIDs (`app_pid`, `clipboard_pid`, `fixture_pid`, `xvfb_pid`) after checking each `/proc/<pid>/cmdline` token. Never kills processes by name.
- Removes `/tmp/lumenfin-verify-<run-id>/` and deletes `.audit/verify-current-run` when it matches `<run-id>`.
- Preserves `.audit/verify-evidence/<run-id>/` and prints `evidence_files_preserved`. Confirm your proof files still exist on disk after cleanup completes.

## Helpers

Both scripts in `.agents/skills/verify/scripts/` are executable directly:

- `.agents/skills/verify/scripts/control-lumenfin` — isolated Xvfb, fixture, input, state, and screenshot driver:
  - `launch [--run-id <id>] [--bin <path>] [--evidence-dir <path>] [--no-seed] [--build]`
  - `info [--run-id <id>]`
  - `doctor [--run-id <id>]`
  - `key [--run-id <id>] [--wait <sec>] <keysym> [<keysym> ...]`
  - `type [--run-id <id>] [--enter] [--wait <sec>] <text>`
  - `click [--run-id <id>] [--button 1|2|3] [--wait <sec>] <x> <y>`
  - `clipboard-set [--run-id <id>] <text>`
  - `screenshot [--run-id <id>] [--window] <path>`
  - `diff-images [--run-id <id>] [--expect-same] <image_a> <image_b>`
  - `wait-profile [--run-id <id>] [--timeout <sec>] (--check <name> | --expr <expr>)`
  - `wait-request [--run-id <id>] [--timeout <sec>] --path-contains <substr> [--status <code>]`
  - `profile [--run-id <id>] [--raw]`
  - `requests [--run-id <id>] [--path-contains <substr>]`
  - `cli [--run-id <id>] -- <lumenfin-args...>`
  - `relaunch [--run-id <id>]`
  - `batch [--run-id <id>] [<file>|-]`
  - `cleanup [--run-id <id>]`
- `.agents/skills/verify/scripts/fixture-server.py` — local HTTP/1.1 Stremio add-on, byte-range MP4, WebVTT subtitle, artwork PNG, and skip-segment fixture server. Launched automatically by `control-lumenfin launch`, or standalone via:
  - `python3 .agents/skills/verify/scripts/fixture-server.py --clip <clip.mp4> --log <requests.jsonl> --state <state.json>`
  - Serves `Lumenfin Fixture` (`/stremio/fixture/manifest.json`, `idPrefixes: ["tt", "lf-"]`: movies `The Matrix` `tt0133093` and `Interstellar` `tt0816692`; series `Breaking Bad` `tt0903747` and `Fixture Chronicles` `lf-cal-01`, each with `S01E01` airing today and `S01E02` airing tomorrow — `lf-cal-01` bypasses live Cinemeta `/meta/` interception for deterministic Calendar checks), `Fixture Nightly` (`/stremio/extra/manifest.json`), `/resolve` (requires `X-Fixture: ok`, redirects `302` to `/clip.mp4`), `/clip.mp4` (supports `Range` `206`), `/demo.vtt` (returns `403` if `X-Fixture` leaks), `/segments` (returns `0.5s` to `5.5s` intro for `tt0903747` S01E01), and `/health`.

## Feature map

- [features/README.md](features/README.md) — index, baseline preconditions, driving conventions, and proof contract for all mapped desktop features.
