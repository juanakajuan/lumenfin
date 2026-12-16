# Configure Settings and UI zoom

Settings and UI zoom let a user browse or search configuration sections, switch between `Minimalistic` and `Standard` navigation layouts, zoom the interface with keyboard shortcuts or Settings controls, inspect keyboard shortcuts, and keep changes across app restarts.

## Sub-features

- `settings-open` opens Settings (`6`) on the `Interface` section.
- `settings-search` filters Settings entries by keyword and jumps to a matching section.
- `settings-nav-style` switches between `Minimalistic` floating pill bar and `Standard` top bar + left icon rail.
- `zoom-shortcuts` adjusts UI scale via `Ctrl++`, `Ctrl+-`, and `Ctrl+0` and persists `ui_scale`.
- `shortcuts-modal` opens and closes the `Keyboard Shortcuts` reference modal via `Ctrl+/`.
- `settings-account-sync` opens `Settings -> Account` to inspect or sign in to Lumenfin Cloud Sync (`Sync server URL`, `Email`, `Password`, `Sync now`, `Sign out`).
- `settings-persistence` preserves `nav_style` and `ui_scale` across a full app relaunch.

## How to get to it (user POV)

- Press `6` when focus is outside a text input or modal.
- Open the top-right profile menu and choose `Settings` (or click `Settings` in the Standard left side rail).
- Click the top-left Account card in the Settings sidebar (or search `sync` in Settings search) to open `Lumenfin Cloud Sync`.
- Press `Ctrl++` (`Ctrl+=`), `Ctrl+-`, or `Ctrl+0` from any screen (including player, modals, and text inputs) to zoom in, zoom out, or reset to `100%`.
- Press `Ctrl+/` (or open the profile menu -> `Keyboard Shortcuts`) to open the shortcuts dialog.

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
- **Search Settings.** Click `Search settings...` (with Standard rail active, x shifts right by ~84 px, or restore `Minimalistic` first before using baseline `(150, 170)`), type `torrent`, and capture `settings/search-torrent.png`. Results show `Streaming Server`.
- **Open Account Cloud Sync.** With `Minimalistic` nav restored, press `Escape` to clear Settings search, click the Account header card at `(120, 115)`, and capture `settings/account-sync.png`. `Account` displays the `Lumenfin Cloud Sync` card (`Sign in` / `Create account`, `Sync server URL`, `Email`, `Password`). (Live sign-in requires a reachable sync server or local `sync-server/dev-server.mjs` over loopback `http://`.)

## Gotchas

- Switching `Navigation Style` to `Standard` adds an `84 px` left side rail and shifts main content right by `84 px`. Reset to `Minimalistic` and `100%` UI scale (`Ctrl+0`) before running baseline click coordinates from other feature files.
- Clicking `Log in / Sign up` in the top-right profile menu currently lands on `Settings -> Interface` rather than `Settings -> Account`; open `Account` via the Settings sidebar header card `(120, 115)` or Settings search (`sync`).
- `Interface Language` and non-Monochrome `Theme` options are marked `Not yet implemented` in the UI and do not mutate `profile.json`.
- `Ctrl++`, `Ctrl+-`, and `Ctrl+0` step by `10%` (`50%`–`200%`), whereas the Settings quick-select pills jump to `75%`, `100%`, `125%`, `150%`, `175%`. Assert the exact value written to `ui_scale`.
- `Ctrl+/` toggles the `Keyboard Shortcuts` modal; pressing `1`–`6` while the modal is open is blocked until `Escape` or `Ctrl+/` closes it.
