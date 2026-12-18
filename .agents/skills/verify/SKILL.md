---
name: verify
description: "Drive and verify the real Lumenfin Linux desktop app (Rust + GPUI + embedded libmpv video renderer) and its --import-addon CLI in an isolated Xvfb session with a local HTTP/1.1 Stremio fixture server. Use whenever proving UI flows, add-on installation, search, embedded playback, seek/resume, library/calendar, settings persistence, or CLI behavior after code changes."
---

# Verify Lumenfin

Use this skill to drive the real `lumenfin` desktop binary and CLI the way a user does and capture durable proof artifacts. Read [features/README.md](features/README.md) before driving a user journey, then follow the matching feature recipe under `features/`.

## Surface and isolation

- **Primary surface:** Native Linux desktop GUI (`Rust`, `GPUI 0.3`, embedded `libmpv` via native Wayland GPU subsurface `crates/wayland-video` on Wayland by default or `lumenfin-video` over SHM `LF3` / pipe `LF2` on X11/Xvfb and when `LUMENFIN_VIDEO_BACKEND=shm`, plus optional external `mpv` window).
- **Secondary surfaces:** CLI (`lumenfin --import-addon [--check]` reading a manifest URL from stdin), local profile store (`$XDG_DATA_HOME/lumenfin/profile.json`, mode `0600`), built-in Rust BitTorrent HTTP engine (`librqbit` on ephemeral `127.0.0.1:0`, cache under `$XDG_CACHE_HOME/lumenfin/torrents`), and optional DLNA / Stremio Service casting (`127.0.0.1:11470`).
- **Concurrent isolation:** Multiple verification instances can run side by side. Each run allocates its own `--run-id`, scratch directory `/tmp/lumenfin-verify-<run-id>`, dynamic `Xvfb` display (`-displayfd 1`), ephemeral loopback fixture server (`127.0.0.1:0`), isolated `XDG_DATA_HOME`, `XDG_CONFIG_HOME` (with `user-dirs.dirs` redirecting `XDG_DOWNLOAD_DIR` into `/tmp/lumenfin-verify-<run-id>/downloads`), and `XDG_CACHE_HOME`.
- **Hard boundaries:** Never drive an instance started outside this harness, never read or write `~/.local/share/lumenfin/profile.json`, and never run live TorBox playback (`--features live-torbox`) unless the user explicitly asks to start a real stream.
- **Host execution requirement:** Under a restricted sandbox, `Xvfb` cannot bind `/tmp/.X11-unix` and DRM acceleration (`amdgpu_query_info`) returns `EACCES` (`-13`). Run `control-lumenfin` commands that start or talk to `Xvfb` outside the sandbox. `cargo test --locked`, `cargo clippy`, and `cargo build --locked` run cleanly inside the sandbox.
- **Bundled X11 tools:** This host keeps `Xvfb` and `xdotool` in `.audit/usr/bin` (with `.audit/usr/lib`). `control-lumenfin` prepends those directories automatically from the current checkout, the main git checkout (resolved via `.git` `gitdir`/`commondir` in worktrees), or `LUMENFIN_VERIFY_TOOLS_DIR`, and uses system `import`, `identify`, `compare`, `ffmpeg`, `mpv`, and `python3` (with `PyQt6` for X11 clipboard actions).

## Launch

Build the binary and C video renderer (`lumenfin-video`) first when code changed:

```bash
cargo build --locked
```

Launch a fresh isolated instance from an empty data directory:

```bash
.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>
```

What `launch` does to reach a usable state from an empty `XDG_DATA_HOME`:

1. Creates `/tmp/lumenfin-verify-<run-id>/{data,config,cache,downloads}` and writes `config/user-dirs.dirs` to isolate `XDG_DOWNLOAD_DIR`.
2. Generates an 8-second `1280x720` 24 fps H.264 + silent AAC `faststart` clip (`clip.mp4`) with `ffmpeg` (`testsrc2` live frame counter and timecode).
3. Starts `Xvfb` at `1280x820x24` (`-displayfd 1 -nolisten tcp`).
4. Starts `scripts/fixture-server.py` on `127.0.0.1:0` (HTTP/1.1 with `Accept-Ranges: bytes` + `206 Partial Content`, header-checked `/resolve` -> `302` -> `/clip.mp4`, header-isolation-checked `/demo.vtt`, local artwork PNGs, a full catalog/meta/stream/subtitle add-on `Lumenfin Fixture`, and a secondary stream add-on `Fixture Nightly`), waiting until `/health` returns `200`.
5. Starts `target/debug/lumenfin` (override with `--bin target/release/lumenfin` or `--bin dist/Lumenfin/lumenfin`; pass `--build` to run `cargo build --locked` first).
6. Waits until the `Lumenfin` X11 window is mapped and GPUI paints a non-blank frame (`identify -format %k` > 8 colors).
7. Lets startup Cinemeta bootstrap settle (succeeds online, fails harmlessly offline), then drives the real UI (`0` -> type `fixture_manifest` -> `Return` -> wait for `Lumenfin Fixture` in `profile.json` -> `Escape` -> `1` -> wait for `/stremio/fixture/catalog/` HTTP `200`) so Board is populated with deterministic local catalogs. Pass `--no-seed` only when specifically testing an unseeded cold start.
8. Writes `/tmp/lumenfin-verify-<run-id>/state.json` and records `<run-id>` in `.audit/verify-current-run` (override per command with `--run-id <id>` or `LUMENFIN_VERIFY_RUN=<id>`).

If `launch` fails at any step, it terminates every PID it started and deletes `/tmp/lumenfin-verify-<run-id>`.

After driving an instance, always run teardown (see [Cleanup](#cleanup)).

## Doctor

Run this single read-only check before driving a feature and whenever anything looks off:

```bash
.agents/skills/verify/scripts/control-lumenfin doctor --run-id <run-id>
```

`doctor` exits `0` only when all of these hold:

- `profile_path` lives inside `/tmp/lumenfin-verify-<run-id>/data/lumenfin` (never `~/.local/share/lumenfin`).
- `xvfb_pid`, `fixture_pid`, and `app_pid` are alive with matching `/proc/<pid>/cmdline`.
- The binary on disk matches the launched binary's `mtime_ns` (catches stale instances after a rebuild).
- Fixture `/health` answers HTTP `200`.
- The `Lumenfin` window is mapped on the run's `DISPLAY` with non-zero geometry (`1280x820`).
- `profile.json` is valid JSON with POSIX mode `0o600` (and reports installed add-on names, library/history counts, `ui_scale`, and `nav_style`).

If `doctor` reports `build_matches_disk: false`, run `control-lumenfin relaunch --run-id <run-id>` (or clean up and launch fresh) before driving.

## Drive

GPUI renders directly via wgpu/X11 and exposes no DOM or AT-SPI tree. Prefer handles in this strict order:

1. **Keyboard shortcuts (no coordinates):**
   - Global navigation (only when no text input, modal, player, or PIN lock is active): `1` Board, `2` Discover, `3` Library, `4` Calendar, `5` Add-ons, `6` Settings, `0` Search, `f` fullscreen, `BackSpace` previous screen. `Escape` closes an open dropdown, modal, or series episode streams first, then navigates back.
   - `ctrl+k` opens Search and `ctrl+slash` toggles the `Keyboard Shortcuts` modal from any non-player, non-pending-episode screen when no PIN lock is active (both work even when a text input is focused; `ctrl+k` also requires no open modal).
   - UI zoom (`ctrl+equal` / `ctrl+plus` zoom in, `ctrl+minus` zoom out, `ctrl+0` reset to `100%`) works everywhere (including player, modals, text inputs, and PIN lock); prefer `ctrl+equal` in `xdotool` so Shift is not required.
   - Text inputs (`Search`, `Add Add-on` modal URL, `Add-ons` filter, `Settings` search): `control-lumenfin type [--enter] "<text>"`, `ctrl+v` (after `clipboard-set`), `BackSpace`, `Return`. Search also supports `Left`/`Right`/`Home`/`End`/`Delete`, `Ctrl+A`/`C`/`X`, and `Up`/`Down`+`Return` in the suggestions/recent-searches dropdown.
   - Embedded video player: `space` play/pause, `Left`/`Right` seek, `Shift+Left`/`Shift+Right` half-step seek, `Up`/`Down` volume +/-5%, `m` mute, `a` Audio menu, `s` Subtitles menu, `j`/`c` cycle subtitles, `g`/`h` sub delay -/+0.25s, `minus`/`equal` sub scale -/+10%, `r` Speed menu, `bracketleft`/`bracketright` speed -/+0.25x, `i` episode drawer (series), `d` Debug Telemetry overlay, `f` fullscreen, `q` or `Escape` exit player / close menu. During a seamless next-episode transition (`pending_episode`), only `q` / `Escape` (cancel back to Details) and `f` (fullscreen) are handled.
2. **CLI surface:**
   - `control-lumenfin cli --run-id <run-id> -- --import-addon --check < manifest-url.txt`
   - Note: `cli` edits `profile.json` on disk; run `control-lumenfin relaunch --run-id <run-id>` afterward so the running GUI reloads the updated profile instead of overwriting it on the next GUI save.
3. **Window-relative clicks at `1280x820`, `ui_scale: 100`, `nav_style: Minimalistic` (only where no shortcut exists):**
   - `control-lumenfin click` queries live window origin `(X, Y)` via `xdotool getwindowgeometry --shell` before clicking `(X + x, Y + y)`.
   - Verified targets at `1280x820` (`100%` scale, `Minimalistic` nav):
     - Add-ons page (`5`): `+ Add Add-on` `(908, 110)`, `Search add-ons…` `(1120, 110)`, second add-on `Uninstall` `(1170, 336)`, third add-on `Uninstall` `(1170, 480)`.
     - Search results (`0` -> query -> `Return`): `Clear` `(1200, 110)`, first movie poster `(115, 300)`.
     - Movie Details (1 stream provider, with `All` / `TorBox` filter pills): `All` `(875, 110)`, `TorBox` `(955, 110)`, first stream row `(1020, 210)`, second stream row `(1020, 290)` (Series Details adds the episode header row above streams, e.g. first stream row `(1020, 215)` when filter pills are absent, and multiple stream providers add an `All Addons` dropdown above filter pills); bottom-left `Library` / `Watched` icons `(173, 770)` / `(220, 770)` when `Trailer` is present and no `Resume` button is shown, or `(58, 770)` / `(105, 770)` when `Trailer` is absent.
     - Embedded Player HUD: SeekBar ~65% `(800, 746)`.
     - Calendar (`4`): `Today` `(80, 102)`, `Refresh` `(800, 102)`.
     - Settings (`6`, `Interface` section): sidebar `Account` `(120, 106)`, `Search settings...` `(150, 170)`, `UI Scale 125%` `(490, 460)`, `UI Scale 100%` `(425, 460)`, `Standard` nav card `(860, 650)`, `Minimalistic` nav card `(500, 650)`, sidebar `Player` `(120, 315)`, sidebar `Playback & App` `(120, 404)`, sidebar `Streaming` `(120, 452)`, sidebar `Manage Profiles` `(120, 540)`.
4. **Synchronization (no blind sleeps for async state):**
   - `control-lumenfin wait-profile --expr '<python-bool-on-data>'`
   - `control-lumenfin wait-request --path-contains '<substr>' [--status 200]`
   - `control-lumenfin diff-images [--expect-same] <img-a> <img-b>`

## Evidence

- **Location:** `.audit/verify-evidence/<run-id>/` by default (override with `--evidence-dir <path>` on `launch`, always outside `/tmp/lumenfin-verify-<run-id>`). `.audit/` is gitignored so proof artifacts do not dirty `git status`.
- **Proof standards:**
  - Exercise the real user path (UI shortcuts/clicks or real `--import-addon` CLI). Never hand-edit `profile.json` to fake a user action.
  - Capture both the action and the resulting state: before/after screenshots with the Lumenfin UI visible, pixel diffs (`diff-images`) for pause/seek/frame progression, and a second readback view (`profile`, `relaunch`, or `requests`).
  - Verify side effects alongside pixels: `profile.json` fields and `0o600` file permissions, fixture HTTP request logs (confirming `X-Fixture: ok` on `/resolve`, `X-Fixture` absent on `/demo.vtt`, HTTP `206` range delivery on `/clip.mp4`), and CLI stdout/stderr/exit code.
  - Mock only at production external boundaries (the local loopback `fixture-server.py` stands in for remote Stremio add-ons and video CDNs). If you run `--check` or a local fixture instead of live TorBox or live Stremio account sync, state explicitly that live external services remain unverified.
  - Do not claim a skipped entry point is verified through another path; record any unmet precondition in the feature file's `Gotchas`.

## Cleanup

Tear down every verification instance after finishing (and after every failed attempt):

```bash
.agents/skills/verify/scripts/control-lumenfin cleanup --run-id <run-id>
```

- Terminates **only** the PIDs recorded in `/tmp/lumenfin-verify-<run-id>/state.json` (`app_pid`, `clipboard_pid`, `fixture_pid`, `xvfb_pid`) after checking `/proc/<pid>/cmdline`. Never kill by process name (`pkill lumenfin`, `killall Xvfb`).
- Deletes `/tmp/lumenfin-verify-<run-id>` and clears `.audit/verify-current-run` when it matches `<run-id>`.
- **Never deletes** `.audit/verify-evidence/<run-id>/`. Confirm proof artifacts still exist on disk after `cleanup` returns.

## Helpers

Both scripts under `.agents/skills/verify/scripts/` are executable:

| Helper | Purpose | Invocation |
|--------|---------|------------|
| `scripts/control-lumenfin` | Lifecycle, health check, input, screenshots, state assertions, CLI wrapper, relaunch, cleanup | `.agents/skills/verify/scripts/control-lumenfin <subcommand> [--run-id <id>] ...` |
| `scripts/fixture-server.py` | Local HTTP/1.1 Range-capable Stremio add-on, synthetic media, subtitle, and request-logger server (started automatically by `launch`) | `.agents/skills/verify/scripts/fixture-server.py --clip <mp4> --log <jsonl> --state <json>` |

Key `control-lumenfin` subcommands:

```bash
.agents/skills/verify/scripts/control-lumenfin launch [--run-id ID] [--bin PATH] [--evidence-dir PATH] [--build] [--no-seed]
.agents/skills/verify/scripts/control-lumenfin info [--run-id ID]
.agents/skills/verify/scripts/control-lumenfin doctor [--run-id ID]
.agents/skills/verify/scripts/control-lumenfin key [--run-id ID] [--wait SEC] <keysym>...
.agents/skills/verify/scripts/control-lumenfin type [--run-id ID] [--enter] [--wait SEC] <text>
.agents/skills/verify/scripts/control-lumenfin click [--run-id ID] [--wait SEC] <x> <y>
.agents/skills/verify/scripts/control-lumenfin clipboard-set [--run-id ID] <text>
.agents/skills/verify/scripts/control-lumenfin screenshot [--run-id ID] [--window] <path>
.agents/skills/verify/scripts/control-lumenfin wait-profile [--run-id ID] [--timeout SEC] --expr "<py-expr>"
.agents/skills/verify/scripts/control-lumenfin wait-request [--run-id ID] [--timeout SEC] --path-contains "<substr>" [--status CODE]
.agents/skills/verify/scripts/control-lumenfin profile [--run-id ID] [--raw]
.agents/skills/verify/scripts/control-lumenfin requests [--run-id ID] [--path-contains "<substr>"]
.agents/skills/verify/scripts/control-lumenfin diff-images [--run-id ID] [--expect-same] <img-a> <img-b>
.agents/skills/verify/scripts/control-lumenfin cli [--run-id ID] -- <lumenfin-args...>
.agents/skills/verify/scripts/control-lumenfin relaunch [--run-id ID]
.agents/skills/verify/scripts/control-lumenfin cleanup [--run-id ID]
```

Existing repo checks remain complementary:

- Unit and integration tests: `cargo test --locked` (or `cargo test --locked -- --include-ignored` when testing public Cinemeta / device-code endpoints).
- Formatting and lints: `cargo fmt --check` and `cargo clippy --locked --all-targets -- -D warnings`.
- Legacy full-flow shell script: `bash tests/desktop.sh` (requires online Cinemeta; note `tests/nightly.py` serves HTTP/1.0 without `Range` headers, whereas `scripts/fixture-server.py` supports HTTP/1.1 `206 Partial Content` and works offline).
