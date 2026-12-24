---
name: verify-ios
description: "Build, install, and drive the real Lumenfin native iOS app (com.juanix.lumenfin) on the local iOS Simulator with a deterministic loopback Stremio + video/subtitle fixture server and agent-device. Use whenever proving Lumenfin iOS builds, SwiftUI navigation, add-on installation, search, details, stream picking, downloads, calendar, settings, or KSPlayer video/subtitle playback."
---

# Verify Lumenfin iOS

Drive the real native iOS app (`ios/`, Swift 6, `com.juanix.lumenfin`, `KSMEPlayer`) on a local macOS iOS Simulator using a deterministic loopback Stremio + media fixture server and `agent-device`.

Read [features/README.md](features/README.md) before driving a feature; each sibling file under `features/` is the maintained recipe for that user-facing area.

## Surface & Isolation

- **Primary surface:** Native iOS SwiftUI app (`ios/Lumenfin`, bundle ID `com.juanix.lumenfin`, deployment target iOS 18.0) running on a local iOS Simulator. (The repo also has a Linux/desktop Rust app under `src/` and a Cloudflare sync worker under `sync-server/`; those are outside this skill.)
- **Isolation:**
  - Each `--run-id` gets an isolated loopback fixture server (`127.0.0.1:0` ephemeral port), scratch dir `/tmp/lumenfin-verify-ios-<run-id>/`, state JSON `/tmp/lumenfin-verify-ios-<run-id>.json`, and durable evidence dir `.audit/verify-ios-evidence/<run-id>/`.
  - **Shared simulator boundary:** Two concurrent runs against the same simulator UDID share `com.juanix.lumenfin`'s app container (`UserDefaults`, profiles, installed add-ons, downloads). Drive one run serially per simulator UDID, or pass a distinct `--sim-id <udid>` per run. Never target a physical iPhone during automated simulator verification.

## Launch

1. Build `Lumenfin.app`, boot the target simulator, install the app, generate a deterministic 12-second `1280x720` 24fps H.264 + AAC test clip (`.mkv` when `ffmpeg` is on `PATH`, otherwise native macOS AVFoundation `.mp4`), and start the loopback Stremio + video/subtitle fixture server:

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios launch --run-id <run-id>
```

Options:
- `--sim-id <udid>` — target a specific iOS Simulator UDID (defaults to `LUMENFIN_VERIFY_IOS_SIM`, an already-booted simulator, or `iPhone 18 Pro`).
- `--skip-build` — reuse existing `Debug-iphonesimulator/Lumenfin.app` without running `xcodegen`/`xcodebuild`.
- `--keep-data` — preserve the existing simulator app container instead of uninstalling before install (by default `launch` performs a clean install so stale ephemeral-port fixture add-ons and prior test state cannot leak across runs).
- `--derived-data <path>` — override DerivedData path (default: `~/lumenfin-ios/DerivedData`, keeping KSPlayer SPM packages cached).

**Ready signal:** `launch` exits `0` and prints JSON containing `run_id`, `sim_id`, `fixture_port`, `fixture_pid`, `clip_url`, `subtitles_url`, `manifest_url`, and `evidence_dir` after `GET /health` returns `{"ok": true}` and `simctl install` succeeds. It also records `<run-id>` in `.audit/verify-ios-current-run`.

2. Bind the interactive simulator driver so the user can watch live in T3 Code's Device panel:
   - Call `device_list` to confirm `hostId` and `deviceId` (matching `sim_id` from `launch`).
   - Call `device_open` with `hostId` and `deviceId`; save the returned bound `agent-device` command path as `$AD`.
   - Always launch or relaunch the app through `$AD open com.juanix.lumenfin ...` (never `xcrun simctl launch` or `simctl io screenshot` when `device_open` is available).

3. **Teardown:** After the final drive, close the `agent-device` session (`$AD close`) and run `control-lumenfin-ios cleanup --run-id <run-id>` (see [Cleanup](#cleanup)).

## Doctor

Run this read-only check before the first drive and after any unexpected failure:

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios doctor --run-id <run-id>
```

Doctor exits `0` only when all five checks pass:
- `simulator_booted`: target simulator UDID is `Booted`
- `app_installed`: `com.juanix.lumenfin` is installed on that simulator
- `fixture_pid_alive`: the exact `fixture_pid` recorded for `<run-id>` is running
- `fixture_health`: `GET http://127.0.0.1:<fixture_port>/health` returns `{"ok": true}`
- `fixture_manifest_ok`: `GET <manifest_url>` returns `id == "org.lumenfin.ios.fixture"`

## Drive

Use the bound `$AD` command returned by `device_open`. Prefer accessibility refs (`@eN`) and semantic selectors (`label="..."`, `role=...`) over coordinates.

### Launch app with deterministic fixture state

`LumenfinApp` parses launch arguments (`VerifyLaunchOptions`) forwarded by `agent-device open --launch-args`:

```bash
# Baseline launch with the local fixture Stremio add-on installed on the Board tab
"$AD" open com.juanix.lumenfin --relaunch \
  --launch-args --verify-addon --launch-args "<manifest_url>" \
  --launch-args --verify-tab --launch-args home

# Direct playback launch with deterministic clip, WebVTT subtitles, and optional telemetry overlay
"$AD" open com.juanix.lumenfin --relaunch \
  --launch-args --verify-play-url --launch-args "<clip_url>" \
  --launch-args --verify-play-title --launch-args "Fixture MKV Test" \
  --launch-args --verify-sub-url --launch-args "<subtitles_url>" \
  --launch-args --verify-show-stats
```

Supported `--verify-tab` values: `home` (`board`), `discover`, `watchlist` (`library`), `calendar`, `addons` (`add-ons`, `settings`). (`search` is also accepted by the parser, but currently maps to the `Board` tab without focusing the inline search bar.)

### Core `agent-device` interactions

```bash
# Inspect interactive accessibility tree with @eN refs
"$AD" snapshot -i

# Tap by ref or semantic selector and wait for UI to settle
"$AD" press "@e5" --settle
"$AD" press 'label="Discover"' --settle

# Type into an empty search bar or text field (fill replaces; type appends)
# Note: on iOS 27 Simulator, press 'label="Clear text"' (or "Clear search") before re-filling a non-empty field
"$AD" fill 'role=search' "Fixture" --settle
"$AD" wait text "Fixture MKV Test"

# Match composite row labels or avoid fullScreenCover/popupbutton AX quirks with `find "<text>" click`
# Never use `~=` regex syntax in agent-device selectors; use exact selectors, `@eN` refs, or `find "<substring>" click`
"$AD" find 'label="Close Player"' click

# Scroll and wait for async catalog/meta/stream responses
"$AD" scroll down --settle

# Capture device-resolution PNG proof
"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/step.png" --pixel-density 3

# Close the agent-device session when done
"$AD" close
```

Call `device_screenshot` whenever you need to visually inspect the live screen in the conversation.

### Automated XCTest / XCUITest suites

Run the repo's built-in unit tests (`LumenfinTests`) or UI tests (`LumenfinUITests`) with fixture env vars wired automatically:

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios test --run-id <run-id> --suite unit
.agents/skills/verify-ios/scripts/control-lumenfin-ios test --run-id <run-id> --suite ui --only LumenfinUITests/PlayerTests/testNativeTabs
```

## Evidence

Save every proof artifact under `.audit/verify-ios-evidence/<run-id>/` (gitignored, preserved across cleanup).

Proof standards:
- **Exercise the real user path** (tabs, search bar, detail screen, stream picker, settings controls, player HUD) rather than calling internal setters. Use `--verify-addon` only to seed the local fixture add-on boundary, and `--verify-play-url` only for isolated player-control recipes; always prove the end-to-end Board/Search -> Details -> Stream Picker -> Player flow through the UI as well.
- **Capture action and resulting state**, not only the final screen: save `snapshot -i` output (or `diff` output) and screenshots before/after key state changes, plus the fixture server HTTP log:

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios requests --run-id <run-id> \
  > ".audit/verify-ios-evidence/<run-id>/fixture-requests.json"
```

- **Verify side effects** alongside UI state: confirm `/stremio/fixture/manifest.json`, `/catalog/...`, `/meta/...`, `/stream/...`, `/subtitles.vtt`, and `/clip.mp4` (or `/clip.mkv`, HTTP `200`/`206`) appear in `fixture-requests.json`, and confirm saved mutations (Watchlist lists, profiles, add-ons, downloads, watch progress) persist across tab switches or app relaunch.
- **Mocks only at production boundaries:** the local Stremio fixture server mocks only external HTTP Stremio add-ons and media hosts. Features requiring external infrastructure not run by this harness (Lumenfin Cloud Sync account server, live Official/Community add-on directory, TVMaze / IMDb Suggestion / JustWatch GraphQL enrichment, IntroDB / TheIntroDB / AniSkip skip segments, iPad/physical-iPhone PiP) must be reported with their concrete prerequisite rather than weakened.

## Cleanup

Always tear down after both passing and failed runs:

```bash
"$AD" close
.agents/skills/verify-ios/scripts/control-lumenfin-ios cleanup --run-id <run-id>
```

Pass `--shutdown-sim` only if you want to shut down the simulator itself (and call `device_close` in T3 Code when finished with the Device panel).

Cleanup guarantees:
- Stops only the exact `fixture_pid` started by `<run-id>` (never kills processes by name).
- Removes `/tmp/lumenfin-verify-ios-<run-id>/`, `/tmp/lumenfin-verify-ios-<run-id>.json`, and `.audit/verify-ios-current-run` (if matching `<run-id>`).
- **Never deletes `.audit/verify-ios-evidence/`** — confirm your proof artifacts still exist at `.audit/verify-ios-evidence/<run-id>/` after cleanup completes.

## Helpers

All helper scripts live in `.agents/skills/verify-ios/scripts/` and are directly executable:

- `.agents/skills/verify-ios/scripts/control-lumenfin-ios` — main local macOS harness:
  - `launch [--run-id <id>] [--sim-id <udid>] [--skip-build] [--keep-data] [--derived-data <path>]`
  - `doctor [--run-id <id>]`
  - `requests [--run-id <id>] [--filter <substring>]`
  - `test [--run-id <id>] [--suite unit|ui] [--only <test-id>]`
  - `cleanup [--run-id <id>] [--shutdown-sim]`
- `.agents/skills/verify-ios/scripts/fixture-server-ios.py` — local HTTP/1.1 Stremio + byte-range video/subtitle fixture server (launched automatically by `control-lumenfin-ios launch`; standalone: `python3 .agents/skills/verify-ios/scripts/fixture-server-ios.py --mkv-path <clip> --port-file <path>`).
- `.agents/skills/verify-ios/scripts/generate-fixture-clip.swift` — zero-dependency macOS AVFoundation 1280x720 24fps H.264 + AAC test-pattern generator (invoked by `control-lumenfin-ios launch` when `ffmpeg` is absent; standalone: `swift .agents/skills/verify-ios/scripts/generate-fixture-clip.swift <out.mp4> [seconds]`).

## Feature Map

- [features/README.md](features/README.md) — index, baseline preconditions, driving conventions, and proof contract for all mapped iOS features.
