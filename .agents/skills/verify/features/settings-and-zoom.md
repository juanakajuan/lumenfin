# Configure Settings and UI zoom

Settings and UI zoom let a user browse or search configuration sections, switch between `Minimalistic` and `Standard` navigation layouts, zoom the interface with keyboard shortcuts or Settings controls, inspect keyboard shortcuts, and keep changes across app restarts.

## Sub-features

- `settings-open` opens Settings (`6`) on the `Interface` section.
- `settings-search` filters Settings entries by keyword and jumps to a matching section.
- `settings-nav-style` switches between `Minimalistic` floating pill bar and `Standard` top bar + left icon rail.
- `zoom-shortcuts` adjusts UI scale via `Ctrl++`, `Ctrl+-`, and `Ctrl+0` and persists `ui_scale`.
- `shortcuts-modal` opens and closes the `Keyboard Shortcuts` reference modal via `Ctrl+/`.
- `settings-persistence` preserves `nav_style` and `ui_scale` across a full app relaunch.
- `settings-device-profiles-account` navigates to `Playback & App` (Audio Channels, HW decoding, Pause on Minimize, Custom `mpv.conf`, Discord Rich Presence), `Manage Profiles` (multi-profile CRUD and PIN lock), and `Account` (Lumenfin Cloud Sync).

## How to get to it (user POV)

- Press `6` when focus is outside a text input or modal.
- Open the top-right profile menu and choose `Settings` (or click `Settings` in the Standard left side rail).
- Press `Ctrl+=` (`Ctrl++`), `Ctrl+-`, or `Ctrl+0` from anywhere in the app (including player, modals, text inputs, and PIN lock) to zoom in, zoom out, or reset to `100%`.
- Press `Ctrl+/` from any non-player, non-pending-episode screen without an active PIN lock (even when a text input is focused), open the profile menu -> `Keyboard Shortcuts`, or open Settings sidebar `HELP -> Shortcuts` to view the shortcut reference.

## Driving it with control-lumenfin

Preconditions:

- `control-lumenfin doctor --run-id <run-id>` reports `healthy: true` at `1280x820`, `100%` scale, `Minimalistic` nav.

- **Open Settings.** Press `6` and capture `settings/interface-default.png`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.5 6`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> settings/interface-default.png`
  - `Interface` shows `100%` selected under `UI Scale` and `Minimalistic` selected under `Navigation Style`.
- **Switch to Standard navigation.** Click the `Standard` card at `(860, 650)` and confirm persistence:
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.5 860 650`
  - `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'data.get("nav_style") == "Standard"'`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> settings/standard-nav.png`
  - The left vertical icon rail (`Board`, `Discover`, `Library`, `Calendar`, `Add-ons`, `Settings`) replaces the floating top pill.
- **Test keyboard UI zoom.** Press `Ctrl+=` twice to reach `120%`, then confirm in `profile.json`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+equal ctrl+equal`
  - `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'data.get("ui_scale") == 120'`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> settings/zoom-120.png`
  - `.agents/skills/verify/scripts/control-lumenfin diff-images --run-id <run-id> settings/standard-nav.png settings/zoom-120.png`
- **Verify persistence across relaunch.** Restart Lumenfin on the same isolated profile and capture `settings/after-relaunch.png`:
  - `.agents/skills/verify/scripts/control-lumenfin relaunch --run-id <run-id>`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.5 6`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> settings/after-relaunch.png`
  - `.agents/skills/verify/scripts/control-lumenfin profile --run-id <run-id>`
  - Both the relaunched screenshot and `profile.json` retain `nav_style: "Standard"` and `ui_scale: 120`.
- **Reset zoom and verify Shortcuts modal.** Press `Ctrl+0` to reset to `100%`, open and close `Keyboard Shortcuts` with `Ctrl+/` and `Escape`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+0`
  - `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'data.get("ui_scale") == 100'`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+slash`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> settings/shortcuts-modal.png`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.3 Escape`
- **Search Settings.** Restore `Minimalistic` first (click `(584, 650)` while the `84 px` Standard rail is active and wait for `nav_style == "Minimalistic"`), click `Search settings...` at `(150, 170)`, type `torrent`, and capture `settings/search-torrent.png`. Results show `Streaming Server`.
- **Inspect Playback & App, Manage Profiles, and Account.** Click sidebar `Playback & App` `(120, 404)` -> `settings/playback-and-app.png`, `Manage Profiles` `(120, 540)` -> `settings/manage-profiles.png`, and `Account` `(120, 106)` -> `settings/account.png`. Each section renders its controls cleanly (`Account` live sign-in requires external Lumenfin Cloud Sync credentials).

## Gotchas

- Switching `Navigation Style` to `Standard` adds an `84 px` left side rail and shifts main content right by `84 px`. Reset to `Minimalistic` and `100%` UI scale (`Ctrl+0`) before running baseline click coordinates from other feature files.
- `Interface Language` and non-Monochrome `Theme` options are marked `Not yet implemented` in the UI and do not mutate `profile.json`.
- `Ctrl+=` (`Ctrl++`), `Ctrl+-`, `Ctrl+0`, and the `−`/`+` UI Scale stepper buttons step by `10%` (`50%`–`200%`), whereas the Settings quick-select pills jump to `75%`, `100%`, `125%`, `150%`, `175%`. Assert the exact value written to `ui_scale`.
- `Ctrl+/` toggles the `Keyboard Shortcuts` modal (and works even when a text input is focused, though it is blocked during embedded playback and pending-episode transitions); pressing `1`–`6` while the modal is open is blocked until `Escape` or `Ctrl+/` closes it. When a profile PIN lock is active, all non-zoom shortcuts (`1`–`6`, `0`, `Ctrl+K`, `Ctrl+/`) are blocked until unlocked.
