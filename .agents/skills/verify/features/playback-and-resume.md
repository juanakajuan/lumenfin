# Play, seek, control, and resume video

Embedded playback lets a user launch a stream inside the GPUI window using `lumenfin-video` (`libmpv`), load external subtitles without leaking stream headers, pause and seek video, inspect live telemetry, adjust volume, save progress on exit, resume from the saved timestamp, and mark the title watched upon completion.

## Sub-features

- `play-stream` starts embedded playback from a Details stream row and sends configured stream proxy headers.
- `play-direct-url` starts embedded playback directly from an HTTP stream URL submitted in Search.
- `play-subtitles-isolated` loads external WebVTT subtitles without sending the stream's custom request headers.
- `play-pause-seek` pauses playback (freezing rendered frames) and seeks via the HUD SeekBar and arrow keys.
- `play-debug-volume` toggles the `D` telemetry overlay and persists volume changes (`Up` / `Down`) to `profile.json`.
- `play-resume-watched` saves partial progress on `Q`, resumes near the saved position, and sets `watched: true` with `times_watched: 1` at EOF.

## How to get to it (user POV)

- Open a title's Details page and click a stream row in the right panel (or click `Resume` on a partially watched title).
- Open Search (`0` or `Ctrl+K`), enter or paste a direct HTTP(S) media URL or `magnet:` link, and press `Enter`.
- Copy a stream URL and choose `Play URL / Magnet link` from the top-right profile menu.

## Driving it with control-lumenfin

Preconditions:

- `control-lumenfin doctor --run-id <run-id>` reports `healthy: true` at `1280x820`, `100%` scale, `Minimalistic` nav.
- `Lumenfin Fixture` is installed (baseline `launch`).

- **Open The Matrix Details.** Search `matrix` and click the first poster:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 0`
  - `.agents/skills/verify/scripts/control-lumenfin type --run-id <run-id> --enter --wait 0.5 matrix`
  - `.agents/skills/verify/scripts/control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/catalog/movie/verify-top/search=matrix.json" --status 200`
  - `sleep 1.2`
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.5 115 300`
  - `.agents/skills/verify/scripts/control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/stream/movie/tt0133093.json" --status 200`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> playback/details.png`
- **Start embedded playback and verify pause stillness.** Click `TorBox test` at `(1020, 210)`, wait `0.8` s, press `space`, and capture two screenshots `0.6` s apart:
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.8 1020 210`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.5 space`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> playback/paused-1.png`
  - `sleep 0.6`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> playback/paused-2.png`
  - `.agents/skills/verify/scripts/control-lumenfin diff-images --run-id <run-id> --expect-same playback/paused-1.png playback/paused-2.png`
  - `diff-images` reports `ae: 0` (`different: false`).
- **Seek via HUD SeekBar and confirm frame change.** Click the SeekBar at `(800, 746)` (~65% across the 8 s clip):
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.8 800 746`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> playback/seeked.png`
  - `.agents/skills/verify/scripts/control-lumenfin diff-images --run-id <run-id> playback/paused-2.png playback/seeked.png`
  - `diff-images` reports `different: true` (`ae > 0`), and the video timecode advances to ~`00:05`.
- **Verify subtitle isolation and stream headers.** Run `.agents/skills/verify/scripts/control-lumenfin wait-request --run-id <run-id> --path-contains "/demo.vtt" --status 200` and `.agents/skills/verify/scripts/control-lumenfin requests --run-id <run-id> --path-contains "/resolve"`. `/resolve` received `x_fixture: "ok"` (`302`), while `/demo.vtt` received `x_fixture: null` (`200`) and `Lumenfin subtitle check` renders on screen.
- **Inspect debug telemetry and adjust volume.** Press `d` and `Down` twice, capture `playback/debug.png`, then exit with `q`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 d`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 Down Down`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> playback/debug.png`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 1.0 q`
  - `playback/debug.png` displays the `Playback Debug & Frame Telemetry` card (`1280×720`, `embedded (shm...)`).
- **Confirm persisted partial history and volume.** Run `.agents/skills/verify/scripts/control-lumenfin profile --run-id <run-id>`. `history[0]` has `video_id: "tt0133093"`, `watched: false`, `position` between `4.5` and `6.8`, `duration: 8.0`, and `player_prefs.volume` is `90.0`.
- **Resume and watch to completion.** Click the stream row `(1020, 210)` again, capture `playback/resumed.png`, and wait for EOF:
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.8 1020 210`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> playback/resumed.png`
  - `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --timeout 8 --expr 'any(h.get("video_id") == "tt0133093" and h.get("watched") and h.get("times_watched", 0) >= 1 for h in data.get("history", []))'`
  - `.agents/skills/verify/scripts/control-lumenfin profile --run-id <run-id>`
  - `playback/resumed.png` starts near `00:05`, `/clip.mp4` served HTTP `206`, and `profile.json` records `watched: true`, `times_watched: 1`, `position: 8.0`.
- **Optional direct URL entry point.** From Board, read `direct_clip_url` via `control-lumenfin info --run-id <run-id>`, press `0`, run `control-lumenfin type --run-id <run-id> --enter --wait 0.8 "<direct_clip_url>"`, capture `playback/direct-url.png`, and exit with `q`.

## Gotchas

- The player overlay auto-hides after 3 seconds of unpaused inactivity, and also hides immediately when the pointer leaves the window or the window loses focus (while unpaused, no menu is open, and a frame is rendered). Pause with `space` (or wake the overlay with a key/pointer move inside the window) before clicking the SeekBar at `(800, 746)`.
- Resume accuracy requires HTTP `206 Partial Content` (`Accept-Ranges: bytes`). `scripts/fixture-server.py` implements HTTP/1.1 range requests; the older `tests/nightly.py` server uses HTTP/1.0 without range support and starts resumed playback near `00:00`.
- Pressing `Escape` cascades in order: closes an open player popup menu (`a`, `s`, `r`, `i`, Cast, Options) -> closes the `d` debug telemetry card -> exits fullscreen -> stops playback. Press `q` to stop playback immediately regardless of open overlays.
- Volume changes are debounced (~350 ms) before writing to `profile.json`, or flushed immediately when `q` stops playback.
