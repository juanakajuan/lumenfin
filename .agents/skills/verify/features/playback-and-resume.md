# Playback and resume

Playback streams local or remote video inside the embedded libmpv player with proxy-header forwarding, clean subtitle fetching, keyboard and overlay controls, intro skip buttons, next-episode autoplay, and persistent watch progress.

## Sub-features

- `playback-embedded-and-headers` plays a stream via `/resolve` forwarding `X-Fixture: ok`, redirects to `/clip.mp4`, and downloads `/demo.vtt` without leaking `X-Fixture`.
- `playback-transport-and-seek` pauses and resumes with `Space`, seeks via keyboard (`Left` / `Right`) or progress bar click, and changes the rendered video frame.
- `playback-menus-and-pip` toggles Audio (`A`), Subtitles (`S` and `J`/`C`), Speed (`R`, `[`, `]`), Subtitle delay (`G`/`H`) and size (`-`/`=`), Episode Drawer (`I` on series), and Picture-in-Picture (`P`).
- `playback-debug-hud` opens the live telemetry overlay with `D` and copies a diagnostic report.
- `playback-skip-segment` fetches `/segments` for `tt0903747` S01E01, displays the **Skip Intro** pill during `0.5s` to `5.5s`, and jumps past the intro on `Enter` or click.
- `playback-resume-and-rewatch` saves mid-playback progress (`!watched`, `last_stream` stored) on stop (`Q`), resumes from the saved position, marks `watched: true` and increments `times_watched` on completion (`Ended`), and updates `watch_periods` on repeat watches.
- `playback-next-episode-autoplay` advances automatically to `tt0903747:1:2` when `autoplay` is enabled and S01E01 ends, matching `bingeGroup` first.

## How to get to it (user POV)

- Open Details for a movie or series episode and click a stream row in the Streams dock (or click **Play** / **Resume**).
- Click a Continue Watching card on Board or the **Continue Watching** page to resume with the saved `last_stream`.
- Paste a direct media URL or `magnet:` link into Search (`0` or `Ctrl+K`) or click **Play URL / Magnet link** in the Profile Menu.
- During embedded playback (not external mpv and not in PiP): `Space` pause, `Left`/`Right` seek (add `Shift` for fine seek), `Up`/`Down` volume, `M` mute, `F` fullscreen, `P` PiP, `D` debug HUD, `A` audio menu, `S` subtitles menu, `R` speed menu, `I` episode drawer, `J`/`C` cycle subtitle track, `G`/`H` subtitle delay, `[`/`]` speed, `-`/`=` subtitle size, `Enter` skip intro or recap, `Q` stop, `Esc` dismiss layer or stop.

## Driving it with control-lumenfin

Preconditions:

- Run `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>` and confirm `doctor` passes.
- `launch` sets `LUMENFIN_INTRODB_URL`, `LUMENFIN_THEINTRODB_URL`, `LUMENFIN_ANISKIP_URL`, and `LUMENFIN_ARM_URL` to the local fixture server and generates an 8-second `clip.mp4`.

- **Start movie stream and verify header isolation.** Open `The Matrix` (`tt0133093`) Details and click the **TorBox test** stream row (`1020 255` on `1280x820` at `100%` scale) via `control-lumenfin click --run-id <run-id> --wait 0.8 1020 255`. Confirm `/resolve` returned `302` with `x_fixture: "ok"`, `/clip.mp4` returned `200` or `206`, and `/demo.vtt` returned `200` with `x_fixture: null`: run `control-lumenfin wait-request --run-id <run-id> --path-contains "/resolve" --status 302`, `control-lumenfin wait-request --run-id <run-id> --path-contains "/demo.vtt" --status 200`, and inspect `control-lumenfin requests --run-id <run-id>`.
- **Pause and prove frames hold.** Pause with `control-lumenfin key --run-id <run-id> --wait 0.4 space`, capture `paused-1.png`, wait 0.8s and capture `paused-2.png`, and prove frames match with `control-lumenfin diff-images --run-id <run-id> --expect-same paused-1.png paused-2.png`.
- **Seek and prove frame change.** Click the scrub bar (around `800 746` at `1280x820`, `100%` scale) via `control-lumenfin click --run-id <run-id> --wait 0.7 800 746`, capture `after-seek.png`, and prove the frame changed with `control-lumenfin diff-images --run-id <run-id> paused-2.png after-seek.png`.
- **Debug telemetry overlay.** Press `control-lumenfin key --run-id <run-id> --wait 0.4 d`, capture `debug-hud.png`, and confirm the overlay appears over the video frame via `control-lumenfin diff-images --run-id <run-id> after-seek.png debug-hud.png`.
- **Stop mid-clip and verify saved resume state.** Stop with `control-lumenfin key --run-id <run-id> --wait 0.8 q`. Confirm `profile.json` records an unwatched entry with `position > 1.0` and a saved stream via `control-lumenfin wait-profile --run-id <run-id> --expr 'any(h.get("video_id") == "tt0133093" and not h.get("watched") and h.get("position", 0) > 1.0 and h.get("last_stream") is not None for h in data.get("history", []))'`.
- **Resume to completion.** Resume the stream and let the remaining seconds finish until playback ends. Confirm completion with `control-lumenfin wait-profile --run-id <run-id> --check movie-watched` and save `control-lumenfin profile --run-id <run-id> > .audit/verify-evidence/<run-id>/profile-after-playback.json`.
- **Skip intro on series episode.** Open `Breaking Bad` (`tt0903747`), play Episode 1 (`Pilot`), and confirm `control-lumenfin wait-request --run-id <run-id> --path-contains "/segments" --status 200`. After 1s (inside `0.5s` to `5.5s`), capture `skip-intro-pill.png` showing **Skip Intro**, press `control-lumenfin key --run-id <run-id> --wait 0.5 Return`, capture `after-skip-intro.png`, and verify the frame jumped with `diff-images`.

## Gotchas

- **Short fixture clip completion and Up Next rules:** `clip.mp4` is 8 seconds long. Mid-playback watched thresholds and the **Up Next** countdown card require `duration > 60.0` seconds, so the 8-second clip marks `watched: true` only when `Event::Ended` fires (and never shows the countdown card, though `Event::Ended` still triggers automatic next-episode switching when `autoplay` is enabled).
- **`A` opens the Audio popup:** unlike `J` or `C` (which directly cycle subtitle tracks), `A` opens the Audio track popup menu.
- **HUD auto-hide and coordinate math:** the player overlay hides after 3 seconds of idle playback (it stays visible while paused or while a popup is open). The scrub bar click maps directly from viewport width (`inset = 106 * scale`, `track_w = viewport_width - 218 * scale`), so coordinates assume `1280x820` at `100%` scale.
- **X11 SHM versus Wayland EGL:** `control-lumenfin` forces X11 (`XDG_SESSION_TYPE=x11`, `WAYLAND_DISPLAY` unset) so embedded playback runs through `lumenfin-video` SHM or pipe. Native Wayland EGL subsurface rendering requires a real Wayland compositor outside Xvfb.
- **External mpv disables embedded shortcuts:** enabling `external_player` spawns standalone `mpv` and replaces the embedded player view with the bottom `#ext-mpv-bar`; embedded keyboard shortcuts, PiP, and skip-segment overlays do not apply in external mode.
- **First watch versus rewatch `watch_periods`:** `watch_periods` (`month_ms`, `year_ms`) is omitted on the very first history write for a `(kind, video_id)` and populated on subsequent updates or rewatches.
- **MPRIS and Discord require host services:** verifying MPRIS requires a session D-Bus (`org.mpris.MediaPlayer2.lumenfin*`), and verifying Discord Rich Presence requires a running Discord IPC socket plus a 17-to-22-digit Application ID.
