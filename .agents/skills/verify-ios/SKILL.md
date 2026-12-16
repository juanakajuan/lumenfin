---
name: verify-ios
description: "Build, install, and verify the real Lumenfin iOS app (`com.juanix.lumenfin`) on the iOS Simulator via SSH to `apple`, using an isolated local HTTP/1.1 Stremio and Matroska (`.mkv`) fixture server. Use whenever proving iOS builds, simulator UI flows, add-on installation, or real `.mkv` video playback after code changes."
---

# Verify Lumenfin iOS

Use this skill to build `Lumenfin.app`, boot the iOS Simulator on `apple`, serve a deterministic Matroska (`.mkv`) + Stremio fixture add-on on loopback, and capture durable screenshot and request-log proof.

## Surface & Isolation

- **Primary surface:** Native iOS app (`ios/`, Swift 6, bundle ID `com.juanix.lumenfin`) running on the iOS Simulator on `apple` (`apple.local`, user `juanix`).
- **Playback engine:** `KSPlayer 2.3.4` (`AVSampleBufferDisplayLayer` + `VideoToolbox` + `FFmpegKit` `KSMEPlayer`, with `KSAVPlayer` native fallback, native Apple HDR/EDR, Picture-in-Picture, and AirPlay).
- **Default simulator:** `iPhone 18 Pro` (`83FFF757-3127-43FD-9985-C964F9447B0B`), overridable with `--sim-id <udid>`.
- **Per-run isolation:** Each `--run-id` gets its own remote scratch directory `apple:/tmp/lumenfin-verify-ios-<run-id>/`, an ephemeral loopback fixture server (`127.0.0.1:0`), a local scratch directory `/tmp/lumenfin-verify-ios-<run-id>/`, and a local state file `/tmp/lumenfin-verify-ios-<run-id>.json`.
- **Fixture server endpoints (on `apple` loopback):**
  - `GET /health` -> HTTP `200` `{"ok": true}`
  - `GET /requests` -> HTTP `200` JSON array of `{method, path, status, range}`
  - `GET|HEAD /clip.mkv` -> SDR BT.709 `video/x-matroska` with `Accept-Ranges: bytes` and `206 Partial Content` support
  - `GET|HEAD /clip-hdr10.mkv` -> HDR10 10-bit PQ `video/x-matroska` with `Accept-Ranges: bytes` and `206 Partial Content` support (when `--hdr-mkv-path` is provided)
  - `GET /stremio/fixture/manifest.json` -> `Lumenfin iOS Fixture` Stremio manifest
  - `GET /stremio/fixture/catalog/movie/fixture-movies.json` -> deterministic movie `tt9999001` (`Fixture MKV Test`)
  - `GET /stremio/fixture/meta/movie/tt9999001.json` -> full metadata for `tt9999001`
  - `GET /stremio/fixture/stream/movie/tt9999001.json` -> direct `.mkv` streams: `TorBox · 1080p MKV` (`http://127.0.0.1:<port>/clip.mkv`) and `TorBox · 4K HDR10 MKV` (`http://127.0.0.1:<port>/clip-hdr10.mkv`)
- **Hard boundaries:** Never target a physical iPhone during automated simulator verification, and never delete `.audit/verify-ios-evidence/`.

## Launch

Generate two deterministic 12-second `1280x720` 24fps `.mkv` test clips (`clip.mkv` SDR BT.709 H.264 + AAC, and `clip-hdr10.mkv` HDR10 10-bit HEVC BT.2020 SMPTE 2084 PQ + AAC, both using `testsrc2` color bars and live frame counter), sync `ios/` to `apple:~/lumenfin-ios/`, resolve `KSPlayer` SPM dependencies and build `Lumenfin.app` for `iphonesimulator`, boot the simulator, install the app, and start the fixture server serving both clips:

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios launch --run-id <run-id>
```

Options:
- `--sim-id <udid>` — override the default `iPhone 18 Pro` simulator UDID.
- `--skip-build` — reuse the existing `~/lumenfin-ios/DerivedData/Build/Products/Debug-iphonesimulator/Lumenfin.app` on `apple` without running `xcodegen` or `xcodebuild`.

`launch` records `<run-id>` in `.audit/verify-ios-current-run` and writes full state (including `fixture_port`, `fixture_pid`, `mkv_url`, `hdr_mkv_url`, and `manifest_url`) to `/tmp/lumenfin-verify-ios-<run-id>.json`.

## Verify MKV Playback

Prove real `.mkv` playback and landscape-only video framing end to end on the simulator:

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios verify-mkv --run-id <run-id>
```

What `verify-mkv` does:
1. Terminates any prior `com.juanix.lumenfin` instance and launches the app with `--verify-play-url http://127.0.0.1:<port>/clip.mkv --verify-play-title "Fixture MKV Test"`.
2. Waits 4 seconds, captures `mkv-frame-1.png` via `xcrun simctl io <sim> screenshot`, waits 3 seconds, and captures `mkv-frame-2.png`.
3. Copies both screenshots into `.audit/verify-ios-evidence/<run-id>/` (override with `--evidence-dir <dir>`).
4. Queries `/requests` on the fixture server to verify `/clip.mkv` was fetched with HTTP `200` or `206`.
5. Compares `mkv-frame-1.png` and `mkv-frame-2.png` to confirm frames are non-blank and advanced during playback.
6. Runs `measure_video_framing` on `mkv-frame-2.png` (after the HUD hides) to verify landscape orientation (`W > H`), full height fill (`height_fill_ratio >= 0.94`), horizontal centering (`center_offset_ratio <= 0.03`), and unstretched `16:9` aspect geometry (`1.65 <= rendered_aspect <= 1.92`).
7. Prints a JSON verdict (`pass`, `mkv_requests`, `frames_differ`, `frames_non_blank`, `is_landscape`, `framing_ok`, `framing`, `frame_diff`, `screenshots`) and exits `0` only when all checks pass.

## Verify Quality, Landscape Framing & HDR Tone-Mapping

Prove SDR and HDR10 10-bit `.mkv` playback, landscape-only orientation lock, centered `16:9` bounding-box framing (catching stretched or bottom-left corner regressions), live telemetry overlay, and `MPVKit`/`libplacebo` HDR tone-mapping luminance (catching dark or crushed HDR regressions):

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios verify-quality --run-id <run-id>
```

What `verify-quality` does:
1. Launches `com.juanix.lumenfin` with `--verify-play-url http://127.0.0.1:<port>/clip.mkv --verify-play-title "Fixture SDR MKV" --verify-show-stats` and captures `sdr-frame-1.png` (at 5 seconds) and `sdr-frame-2.png` (3 seconds later, after the HUD hides).
2. Relaunches with `--verify-play-url http://127.0.0.1:<port>/clip-hdr10.mkv --verify-play-title "Fixture HDR10 MKV" --verify-show-stats` and captures `hdr-frame-1.png` and `hdr-frame-2.png` 3 seconds apart.
3. Copies all four screenshots into `.audit/verify-ios-evidence/<run-id>/` (override with `--evidence-dir <dir>`).
4. Runs `measure_video_framing` on each stream's `frame_2` screenshot via a cross-scan (`y = 50%..85%` for horizontal edges, `x = 48%..78%` for vertical edges, clear of the top-left telemetry card) to locate `video_box` (`[video_left, video_top, video_right, video_bottom]`) and assert:
   - `is_landscape == true` (`W > H`)
   - `height_fill_ratio >= 0.94` (video fills the landscape height)
   - `center_offset_ratio <= 0.03` (video stays horizontally centered)
   - `1.65 <= rendered_aspect <= 1.92` (`16:9` within `+-7%`, catching horizontal stretch or squish)
5. Measures luminance (`mean_luma`, `p95_luma`) inside the central `x = 20%..80%`, `y = 20%..80%` interior of the detected `video_box` so black pillarboxes stay excluded.
6. Asserts that both SDR (`/clip.mkv`) and HDR10 (`/clip-hdr10.mkv`) streams pass `http_ok` (HTTP `200`/`206`), `frames_differ`, `frames_non_blank`, `is_landscape`, `framing_ok`, and `brightness_ok` (`mean_luma >= 65` and `p95_luma >= 180`).
7. Prints a structured JSON report (`pass`, `is_landscape`, `framing_ok`, `thresholds`, `sdr`, `hdr10`, `screenshots`, with full `framing` metrics `image_size`, `is_landscape`, `video_box`, `height_fill_ratio`, `center_offset_ratio`, `rendered_aspect`, `framing_ok` per stream) and exits `0` only when both streams pass.

## Doctor

Run a read-only health check before driving flows or whenever something looks wrong:

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios doctor --run-id <run-id>
```

`doctor` exits `0` only when all checks pass:
- `ssh_ok`: SSH to `apple` succeeds.
- `simulator_booted`: target simulator state is `Booted`.
- `fixture_pid_alive`: recorded `fixture_pid` is running on `apple`.
- `fixture_health`: `http://127.0.0.1:<port>/health` returns HTTP `200` `{"ok": true}`.
- `app_installed`: `com.juanix.lumenfin` is installed on the target simulator.

## Evidence

- `verify-mkv` writes `mkv-frame-1.png` and `mkv-frame-2.png` to `.audit/verify-ios-evidence/<run-id>/`.
- `verify-quality` writes `sdr-frame-1.png`, `sdr-frame-2.png`, `hdr-frame-1.png`, and `hdr-frame-2.png` (with the live `--verify-show-stats` telemetry overlay enabled) to `.audit/verify-ios-evidence/<run-id>/`.
- Capture additional UI screenshots at any point with:

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios screenshot --run-id <run-id> --out .audit/verify-ios-evidence/<run-id>/screen.png
```

## Cleanup

Always tear down the run after finishing verification:

```bash
.agents/skills/verify-ios/scripts/control-lumenfin-ios cleanup --run-id <run-id>
```

Pass `--shutdown-sim` to also shut down the simulator. `cleanup` terminates `com.juanix.lumenfin`, kills `fixture_pid`, and removes `/tmp/lumenfin-verify-ios-<run-id>` on both `apple` and the local host, while always preserving `.audit/verify-ios-evidence/`.

## Helpers

- `scripts/control-lumenfin-ios` — Linux CLI orchestrator over SSH (`launch`, `verify-mkv`, `verify-quality`, `screenshot`, `doctor`, `cleanup`).
- `scripts/fixture-server-ios.py` — HTTP/1.1 Stremio + Range-capable SDR (`/clip.mkv`) and HDR10 (`/clip-hdr10.mkv`) fixture server deployed to `apple`.
