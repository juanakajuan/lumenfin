# Settings, profiles, and zoom

Settings, Profiles, and Zoom let a user configure interface language, theme, navigation layout, UI scale, player and streaming defaults, multiple local profiles with optional 4-digit PIN locks, and Cloud Sync accounts, persisted in mode `0600` `profile.json`.

## Sub-features

- `settings-sections-and-search` navigates the 8 Settings sections (**Account**, **Interface**, **Player**, **Playback & App**, **Streaming**, **Manage Profiles**, **Shortcuts**, **Help & About** including **Copy Details** diagnostics) and filters settings via the inline search box (an empty result shows **No matching settings** and **Clear search**). Single-choice settings are dropdown selects; colors and themes are swatch chips.
- `settings-nav-style-and-theme` switches **Interface Language** (6 locales: `English`, `Español`, `Français`, `Deutsch`, `Português`, `日本語`), **Navigation Style** (**Minimalistic** floating pill bar versus **Standard** top bar and `84px` left rail), **Theme** (`Monochrome`, `Blueberry`, `Night`, `Ocean`, `Lime`, `Vulcano`, `Paper`), and toggles **Show Spotlight** or **Blur unwatched episode images**.
- `settings-zoom-and-persistence` adjusts UI scale across `50%`–`200%` in `10%` steps via `Ctrl+=`, `Ctrl+-`, `Ctrl+0`, and the Settings `-`/`+` stepper, persisting `ui_scale` and `nav_style` in mode `0600` `profile.json` inside a mode `0700` data directory.
- `settings-player-and-streaming` configures subtitle styling, audio leveling and channels, seek seconds, playback speed, player clock and debug overlay defaults, **Skip Intro & Recap**, **Auto-Play Next Episode** + Next Video Popup Duration, **External mpv**, hardware decoding, **Pause on Minimize**, **Custom MPV Config**, **Discord Rich Presence** + Application ID, and built-in torrent cache or profile options.
- `profiles-crud-and-pin` opens **Switch profile** (`Who's watching?`) or **Manage Profiles**, creates/edits/deletes profiles, clones add-ons (`Merge` or `Replace`), configures **Profile Lock Timeout** (`Never`, `5 min`, `15 min`, `30 min`, `1 hour`), and sets or verifies 4-digit PBKDF2 PIN locks including **Lock Now** and the startup lock gate.
- `shortcuts-modal` opens and closes the Keyboard Shortcuts reference modal via `Ctrl+/`.
- `account-cloud-sync` configures per-profile Cloud Sync against an `https://` or loopback `http://127.0.0.1:<port>` worker (syncing watch history, custom lists and list items, digital release alerts, and 1–5 star ratings with one-time `ratings_backfilled` backfill), supports sign-in/register, sync on demand, **Change Password**, session management (these, **Clear Cloud History**, and **Delete Account** appear only when signed in), sanitized `0600` **Export JSON** (works even when signed out), **Clear Cloud History**, and **Delete Account**.

## How to get to it (user POV)

- Press `6` (with no input focused) or open the top-right Profile Menu and click **Settings**.
- Press `Ctrl+=` (`Ctrl++`), `Ctrl+-`, or `Ctrl+0` anywhere in the app to zoom in, zoom out, or reset zoom to `100%`.
- Press `Ctrl+/` (or open Profile Menu then **Keyboard Shortcuts**) to open the Shortcuts modal.
- Open the top-right Profile Menu (`float-profile-btn` / `std-profile-btn`) and click **Switch profile** to open **Who's watching?**, **Log in / Sign up** to open **Settings -> Account**, or **Lock Profile** (when the active profile has a PIN).

## Driving it with control-lumenfin

Preconditions:

- Run `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>` and confirm `doctor` passes.
- Baseline profile has `ui_scale: 100`, `nav_style: "Minimalistic"`, and `profile_mode: "0o600"`.

- **Open Settings and switch Navigation Style to Standard.** Press `control-lumenfin key --run-id <run-id> --wait 0.5 6`, capture `settings-interface.png`, and click the **Standard** navigation preview card (`890 620` at `1280x820`, `100%` scale; verify on `settings-interface.png` if layout shifted): `control-lumenfin click --run-id <run-id> --wait 0.5 890 620`. Confirm persistence with `control-lumenfin wait-profile --run-id <run-id> --check standard-nav` and capture `settings-standard-nav.png` showing the left rail and top bar.
- **Zoom in and verify persistence across relaunch.** Zoom to `120%` with `control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+equal ctrl+equal`. Confirm with `control-lumenfin wait-profile --run-id <run-id> --check zoom-120` and capture `settings-zoom-120.png`. Verify pixel change via `control-lumenfin diff-images --run-id <run-id> settings-standard-nav.png settings-zoom-120.png`.
- **Relaunch and confirm settings survive restart.** Run `control-lumenfin relaunch --run-id <run-id>` followed by `control-lumenfin doctor --run-id <run-id>`. Confirm both `zoom-120` and `standard-nav` still match via `wait-profile` and `profile_mode` remains `0o600`.
- **Reset zoom.** Press `control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+0` and confirm with `control-lumenfin wait-profile --run-id <run-id> --check zoom-reset`.
- **Shortcuts modal.** Press `control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+slash`, capture `shortcuts-modal.png`, and close with `control-lumenfin key --run-id <run-id> --wait 0.3 Escape`.
- **Create a secondary profile.** Open Settings (`6`), click **Manage Profiles** in the left sidebar (inspect `settings-standard-nav.png` — not `settings-interface.png` — because **Standard** nav shifts the sidebar right by `84px`, to around `194 550`), click **+ Add Profile** (around `1078 104`), type `"Guest"` and submit (`Return`). Confirm `Guest` appears via `control-lumenfin wait-profile --run-id <run-id> --expr 'any(p.get("name") == "Guest" for p in data.get("profiles", []))'` and capture `profiles-created.png`.

## Gotchas

- **Inline search boxes ignore `ctrl+a`:** Settings and Add-ons search append only. Clear them with one `BackSpace` per character or the box's clear button.
- **Coordinate shifts at non-100% zoom or Standard nav:** UI scale multiplies layout coordinates, and **Standard** navigation adds an `84px` left rail. Reset zoom to `100%` (`Ctrl+0`) before running recipes that use baseline `Minimalistic` coordinates.
- **Spotlight autoplay toggle is not in Settings:** Settings -> Interface toggles **Show Spotlight** (`show_spotlight`), while **Spotlight Autoplay** (`spotlight_autoplay`) is toggled on the Board spotlight pager button.
- **Skip Intro & Recap lives in Player settings:** `skip_segments_enabled` is under **Settings -> Player -> Controls**, not Interface.
- **State-gated controls:** toggling **Use Separate External mpv Window** and clicking **Clear Cache** in **Streaming** are blocked while video playback is active.
- **Cloud Sync server prerequisite:** `fixture-server.py` does not implement `/v1/auth/*` or `/v1/sync/*`. Testing Cloud Sync requires either a running local `sync-server` (`http://127.0.0.1:<port>`, permitted by `normalize_server_url`) or an explicit test account on the configured HTTPS sync worker.
- **Profile PIN lock gate on relaunch:** setting a PIN on the active profile causes the next `relaunch` to open on the full-screen PIN lock gate (`LockReason::AppLaunch`), blocking normal navigation until the 4-digit PIN is entered or another profile is chosen.
- **Read-only fallback on corrupt `profile.json`:** if `profile.json` fails to parse on startup, Lumenfin enters read-only mode and refuses to overwrite disk.
