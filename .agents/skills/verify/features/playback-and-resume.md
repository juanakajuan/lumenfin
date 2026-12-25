# Playback and resume

Playback streams local or remote video inside the embedded libmpv player with proxy-header forwarding, clean subtitle fetching, keyboard and overlay controls, intro skip buttons, next-episode autoplay, and persistent watch progress.

## Sub-features

- `playback-embedded-and-headers` plays a stream via `/resolve` forwarding `X-Fixture: ok`, redirects to `/clip.mp4`, and downloads `/demo.vtt` without leaking `X-Fixture`.
- `playback-transport-and-seek` pauses and resumes with `Space`, seeks via keyboard (`Left` / `Right`) or progress bar click, and changes the rendered video frame.
- `playback-menus-and-pip` toggles Audio (`A`, including **Volume Leveling**), Subtitles (`S` with **Appearance** controls, and `J`/`C`), Speed (`R`, `[`, `]`), Subtitle delay (`G`/`H`) and size (`-`/`=`), Episode Drawer (`I` on series), **Cast** and **More Options** popups (Copy Stream Link, Download Video/Subtitles, Switch to External mpv), and Picture-in-Picture (`P` to enter and expand back, plus PiP play/pause, mute, corner cycling, expand, and close).
- `playback-debug-hud` opens the live telemetry overlay with `D` and copies a diagnostic report.
- `playback-skip-segment` fetches `/segments` for `tt0903747` S01E01, displays the **Skip Intro** pill during `[0.5s, 5.15s)` (`0.35s` edge margin before `5.5s`), and jumps past the intro on `Enter` or click.
- `playback-resume-and-rewatch` saves mid-playback progress (`!watched`, `last_stream` stored) on stop (`Q`), resumes from the saved position, marks `watched: true` and increments `times_watched` on completion (`Ended`), updates `watch_periods` on repeat watches, and runs Watch Later auto-transitions.
- `playback-post-finish-rating-prompt` automatically opens the **Rate** modal (`"You finished <name>. How was it?"`, `1`–`5` to rate, `Esc` or **Not now** to dismiss) when an unrated non-local movie or the final listed episode of a series finishes via playback auto-watch.
- `playback-next-episode-autoplay` advances automatically to `tt0903747:1:2` when `autoplay` is enabled (off by default) and S01E01 ends, matching `bingeGroup` first.

## How to get to it (user POV)

- Open Details for a movie or series episode and click a stream row in the Streams dock (or click **Play** / **Resume**).
- Click a Continue Watching card on Board or the **Continue Watching** page to resume with the saved `last_stream`.
- Paste a direct media URL or `magnet:` link into Search (`0` or `Ctrl+K`) or click **Play URL / Magnet link** in the Profile Menu.
- During embedded playback (not external mpv and not in PiP): `Space` pause, `Left`/`Right` seek (add `Shift` for fine seek), `Up`/`Down` volume, `M` mute, `F` fullscreen, `P` PiP (also works globally while in PiP to expand back), `D` debug HUD, `A` audio menu, `S` subtitles menu, `R` speed menu, `I` episode drawer, `J`/`C` cycle subtitle track, `G`/`H` subtitle delay, `[`/`]` speed, `-`/`=` subtitle size, `Enter` skip intro or recap, `Q` stop, `Esc` dismiss layer or stop. Pointer controls include video click (wake/close menu/toggle pause, double-click fullscreen), scrub bar click, remaining-time toggle, volume scroll, and Mouse Back to stop or cancel a pending episode transition.

## Driving it with control-lumenfin

Preconditions:

- Run `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>` and confirm `doctor` passes.
- `launch` sets `LUMENFIN_INTRODB_URL`, `LUMENFIN_THEINTRODB_URL`, `LUMENFIN_ANISKIP_URL`, and `LUMENFIN_ARM_URL` to the local fixture server and generates an 8-second `clip.mp4`.

- **Start movie stream and verify header isolation.** Open `The Matrix` (`tt0133093`) Details and click the **TorBox test** stream row (`1020 255` on `1280x820` at `100%` scale) via `control-lumenfin click --run-id <run-id> --wait 0.8 1020 255`. Confirm `/resolve` returned `302` with `x_fixture: "ok"`, `/clip.mp4` returned `200` or `206`, and `/demo.vtt` returned `200` with `x_fixture: null`: run `control-lumenfin wait-request --run-id <run-id> --path-contains "/resolve" --status 302`, `control-lumenfin wait-request --run-id <run-id> --path-contains "/demo.vtt" --status 200`, and inspect `control-lumenfin requests --run-id <run-id>`.
- **Pause and prove frames hold.** Pause with `control-lumenfin key --run-id <run-id> --wait 0.4 space`, capture `paused-1.png`, wait 0.8s and capture `paused-2.png`, and prove frames match with `control-lumenfin diff-images --run-id <run-id> --expect-same paused-1.png paused-2.png`.
- **Seek and prove frame change.** Click the scrub bar (around `800 746` at `1280x820`, `100%` scale) via `control-lumenfin click --run-id <run-id> --wait 0.7 800 746`, capture `after-seek.png`, and prove the frame changed with `control-lumenfin diff-images --run-id <run-id> paused-2.png after-seek.png`.
- **Debug telemetry overlay and PiP.** Press `control-lumenfin key --run-id <run-id> --wait 0.4 d`, capture `debug-hud.png`, and confirm the overlay appears over the video frame via `control-lumenfin diff-images --run-id <run-id> after-seek.png debug-hud.png`. Close HUD and test PiP round-trip with `control-lumenfin key --run-id <run-id> --wait 0.4 d p`, capture `pip-active.png`, and expand back with `control-lumenfin key --run-id <run-id> --wait 0.4 p`.
- **Stop mid-clip and verify saved resume state.** Stop with `control-lumenfin key --run-id <run-id> --wait 0.8 q`. Confirm `profile.json` records an unwatched entry with `position > 1.0` and a saved stream via `control-lumenfin wait-profile --run-id <run-id> --expr 'any(h.get("video_id") == "tt0133093" and not h.get("watched") and h.get("position", 0) > 1.0 and h.get("last_stream") is not None for h in data.get("history", []))'`.
- **Resume to completion and post-finish rating prompt.** Resume the stream and let the remaining seconds finish until playback ends. Confirm completion with `control-lumenfin wait-profile --run-id <run-id> --check movie-watched` and save `control-lumenfin profile --run-id <run-id> > .audit/verify-evidence/<run-id>/profile-after-playback.json`. If `The Matrix` is unrated, capture `post-finish-rate-modal.png` showing `You finished The Matrix. How was it?`, then dismiss with `Escape` (or press `1`–`5` to rate) before sending global navigation keys.
- **Skip intro on series episode.** Open `Breaking Bad` (`tt0903747`), play Episode 1 (`Pilot`), and confirm `control-lumenfin wait-request --run-id <run-id> --path-contains "/segments" --status 200`. After ~1.2s (inside `[0.5s, 5.15s)`), capture `skip-intro-pill.png` showing **Skip Intro**, press `control-lumenfin key --run-id <run-id> --wait 0.5 Return`, capture `after-skip-intro.png`, and verify the frame jumped with `diff-images`.

## Gotchas

- **Post-finish rating modal intercepts `1`–`5`:** completing an unrated movie or final listed episode opens the **Rate** modal automatically. While it is open, `1`–`5` submits a star rating instead of navigating pages; press `Escape` or click **Not now** before continuing.
- **Short fixture clip completion and Up Next rules:** `clip.mp4` is 8 seconds long. Mid-playback watched thresholds require `duration >= 60.0` seconds and the **Up Next** countdown card requires `duration > 60.0` seconds, so the 8-second clip marks `watched: true` only when `Event::Ended` fires (and never shows the countdown card; `autoplay` also defaults to `false`, and when enabled `Event::Ended` still triggers automatic next-episode switching).
- **Stream-row coordinate shifts with multiple providers:** `1020 255` assumes only one stream add-on (`Lumenfin Fixture`) returned streams; if a second stream add-on such as `Fixture Nightly` is installed, the **All Addons** dropdown pushes the first stream row down ~50px (and single-stream episodes without filter pills sit higher, around `1020 215`).
- **`A` opens the Audio popup:** unlike `J` or `C` (which directly cycle subtitle tracks), `A` opens the Audio track popup menu.
- **HUD auto-hide and coordinate math:** the player overlay hides after 3 seconds of idle playback (it stays visible while paused, loading, hovered, or while a popup is open, and hides immediately on focus loss or mouse exit). The scrub bar click maps directly from viewport width (`inset = 106 * scale`, `track_w = viewport_width - 218 * scale`), so coordinates assume `1280x820` at `100%` scale.
- **X11 SHM versus Wayland EGL:** `control-lumenfin` forces X11 (`XDG_SESSION_TYPE=x11`, `WAYLAND_DISPLAY` unset) so embedded playback runs through `lumenfin-video` SHM or pipe. Native Wayland EGL subsurface rendering requires a real Wayland compositor outside Xvfb.
- **External mpv disables embedded shortcuts:** enabling `external_player` spawns standalone `mpv` and replaces the embedded player view with the bottom `#ext-mpv-bar`; embedded keyboard shortcuts, PiP, and skip-segment overlays do not apply in external mode.
- **First watch versus rewatch `watch_periods`:** `watch_periods` (`month_ms`, `year_ms`) is omitted on the very first history write for a `(kind, video_id)` and populated on subsequent updates or rewatches.
- **MPRIS and Discord require host services:** verifying MPRIS requires a session D-Bus (`org.mpris.MediaPlayer2.lumenfin*`), and verifying Discord Rich Presence requires a running Discord IPC socket plus a 17-to-22-digit Application ID.
