# Playback and Player Controls

Playback and Player Controls render full-screen landscape video via KSPlayer (`KSMEPlayer`) with play/pause, timeline scrubbing, seek gestures, speed and aspect controls, Audio & Subtitles drawers (Tracks, Style, Sync), Playback Settings, optional live telemetry overlay, and clean portrait return on close.

## Sub-features

- `player-landscape-playback` opens full-screen landscape playback, fetches byte-range media (`200`/`206`), advances frames, and returns to portrait on `"Close Player"`.
- `player-transport-and-scrub` toggles `"Pause"` / `"Play"`, switches `"Time Remaining"` / `"Total Duration"`, adjusts `"Playback timeline"` scrubbing, and changes `"Playback Speed"` (`0.25x`–`2.5x` in the HUD popover; `0.5x`–`2.5x` in `Playback Settings`).
- `player-audio-subtitles-drawer` opens `"Audio & Subtitles"` from `"Audio"` or `"Subtitles"`, switches `"Audio"` / `"Subtitles"`, selects tracks, edits `"Style"` presets (`"Classic"`, `"Cinema"`, `"Boxed"`, `"Minimal"`), and adjusts `"Sync"` timing offset.
- `player-settings-and-telemetry` opens `"Playback Settings"` (speed, seek step, aspect ratio `"Fit"`/`"Fill"`, HDR mode, background play, stats overlay, downloads, external player handoff), opens `"Episodes"` / `"Streams"`, and toggles `"Show Stats"` / `"Hide Stats"` (`PlayerTelemetryOverlay`).
- `player-lock-and-gestures` locks/unlocks HUD controls (`"Lock Screen"` -> `"Unlock"`), switches aspect (`"Fill Screen"` / `"Fit Video"` toolbar button or `"Fill Screen"` / `"Fit Original"` pinch toast), double-taps left/right edges for `±10s` seek feedback (`player-seek-feedback`), double-taps center to play/pause, and long-presses for `"2.0x Speed"`.

## How to get to it (user POV)

- Select any stream in `StreamPickerSheet` or tap `"Resume"` on a `DetailView` / `"Continue Watching"` card.
- Paste a direct stream URL into Board Search and tap `"Play Stream URL"`.
- Tap `"Play Offline"` on a completed video download in Library -> Downloads or Details `"More Options"`.
- For isolated player verification, launch with `--verify-play-url "<clip_url>" --verify-play-title "Fixture MKV Test" --verify-sub-url "<subtitles_url>"`.

## Driving it with agent-device

Preconditions:

- `control-lumenfin-ios doctor --run-id <run-id>` reports `ok: true`.
- Launch directly into playback with fixture video and WebVTT subtitles (omit `--verify-show-stats` so `"Show Stats"` <-> `"Hide Stats"` toggling works): `"$AD" open com.juanix.lumenfin --relaunch --launch-args --verify-play-url --launch-args "<clip_url>" --launch-args --verify-play-title --launch-args "Fixture MKV Test" --launch-args --verify-sub-url --launch-args "<subtitles_url>"`.

- **Confirm live landscape playback and pause.** Wait for playback controls and capture two frames 2 seconds apart. Run `"$AD" wait 'label="Pause"'`, `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/player-playing-1.png" --pixel-density 3`, wait 2 seconds, capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/player-playing-2.png" --pixel-density 3`. If the HUD auto-hid during the wait, tap center (`"$AD" press 437 201`), then pause via `"$AD" find 'label="Pause"' click` and confirm `"$AD" wait 'label="Play"'`. Verify landscape orientation (`width > height`) and frame advancement.
- **Toggle telemetry overlay (`Show Stats` <-> `Hide Stats`).** Run `"$AD" find 'label="Show Stats"' click`, `"$AD" wait text "FPS"`, `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/player-telemetry.png" --pixel-density 3`, then `"$AD" find 'label="Hide Stats"' click`.
- **Toggle duration readout, speed, and screen lock.** Run `"$AD" find 'label="Time Remaining"' click` and `"$AD" wait 'label="Total Duration"'`. Open `"$AD" find 'label="Playback Speed"' click`, choose `"$AD" find 'label="2.0x"' click`, then reset to `"1.0x"` (tapping `'label="1.0x"'` directly if the popover stayed open, or reopening `"Playback Speed"` first). Test screen lock via `"$AD" find 'label="Lock Screen"' click`, `"$AD" wait 'label="Unlock"'`, `"$AD" find 'label="Unlock"' click`, `"$AD" wait 'label="Play"'`.
- **Drive Audio & Subtitles drawer.** Run `"$AD" find 'label="Subtitles"' click` and `"$AD" wait text "Audio & Subtitles"`. Switch to `"Style"` (`"$AD" find 'label="Style"' click`), tap `"Cinema"` (`"$AD" find 'label="Cinema"' click`), capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/player-subtitles-style.png" --pixel-density 3`, reset to `"Classic"` (`"$AD" find 'label="Classic"' click`), switch to `"Sync"` (`"$AD" find 'label="Sync"' click`), tap `"+0.25s"` then `"Reset"`, and close (`"$AD" find 'label="Close"' click`).
- **Drive Playback Settings drawer.** Run `"$AD" find 'label="Playback Settings"' click`, `"$AD" wait text "Playback Settings"`, capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/player-settings.png" --pixel-density 3`, and close via `"$AD" find 'label="Close"' click`.
- **Close player and confirm portrait return.** Wait briefly for the drawer to clear (`"$AD" wait 'label="Close Player"'`), run `"$AD" find 'label="Close Player"' click`, `"$AD" wait text "Board"`, and `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/player-closed-portrait.png" --pixel-density 3`. Confirm orientation returns to portrait (`height > width`).
- **Optional XCTest deep coverage.** Run `.agents/skills/verify-ios/scripts/control-lumenfin-ios test --run-id <run-id> --suite ui --only LumenfinUITests/PlayerTests/testPlaybackControls` (and `testScrubBarDrag`, `testDoubleTapSeekAndNoVerticalMeters`) for pixel-exact drag scrubbing and double-tap gesture verification.
- **Proof.** Run `.agents/skills/verify-ios/scripts/control-lumenfin-ios requests --run-id <run-id> > ".audit/verify-ios-evidence/<run-id>/playback-requests.json"` and confirm HTTP `200` or `206` requests for `/clip.mp4` (or `/clip.mkv`) and `/subtitles.vtt`.

## Gotchas

- The HUD auto-hides after 4.0 seconds while playing (2.5 seconds when locked). Tap the center of the video (`press 437 201`) to reveal it, or pause playback (`"Pause"`) before pressing HUD controls; pausing cancels auto-hide.
- Launching with `--verify-show-stats` permanently pins `store.verifyShowTelemetry = true`, so `"Hide Stats"` cannot hide the overlay. Omit `--verify-show-stats` when testing `"Show Stats"` <-> `"Hide Stats"` toggling.
- Selecting a preset inside the `"Playback Speed"` popover can leave the popover open briefly; check whether `'label="1.0x"'` is already visible before tapping `"Playback Speed"` again.
- `"Picture-in-Picture"` is hidden on iPhone Simulator because `AVPictureInPictureController.isPictureInPictureSupported()` returns `false`; PiP verification requires an iPad Simulator (`iPad Pro 11-inch (M5)`) or physical iPhone.
- `"Skip Intro"` / `"Skip Recap"` (`skip-segment-button`) only appear for streams with chapter markers or IntroDB skip segments; local clips generated without chapters will not display skip pills unless a chaptered clip is supplied (`LUMENFIN_SKIP_FIXTURE_URL`).
- Player drawers are trailing-aligned glass side overlays rather than modal sheets; dismiss them via their `"Close"` button.
- Inside full-screen landscape `PlayerView`, SwiftUI keeps underlying view containers in the AX tree at full-screen bounds, which causes `agent-device press` to reject HUD buttons as covered. Use `"$AD" find 'label="..."' click` for player HUD buttons.
