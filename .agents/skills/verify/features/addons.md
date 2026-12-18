# Manage add-ons

Add-on management lets a user view installed Stremio add-ons, install new add-ons by manifest URL from the Add-ons modal, Search bar, or CLI, remove non-core add-ons, and protect core Cinemeta from accidental removal.

## Sub-features

- `addons-view` opens the Add-ons screen and lists installed add-ons with `Core` or `Uninstall` actions.
- `addons-install-modal` installs a manifest URL through `+ Add Add-on` using keyboard paste (`Ctrl+V`) or direct typing.
- `addons-install-search` installs a manifest URL submitted directly from the Search bar.
- `addons-uninstall` removes a non-core installed add-on and updates `profile.json`.
- `addons-cli-import` imports and checks a stream add-on through `lumenfin --import-addon --check`.

## How to get to it (user POV)

- Press `5` when focus is outside a text input, modal, embedded player, or profile PIN lock.
- Open the top-right profile menu and choose `Add-ons` (or click `Add-ons` in the Standard left side rail).
- Open Search (`0` or `Ctrl+K`), type a `stremio://`, `https://.../manifest.json`, or loopback `http://.../manifest.json` URL and press `Enter` (or paste with `Ctrl+V`, which installs immediately without pressing `Enter`).
- Run `lumenfin --import-addon [--check] < link.txt` in a terminal.

## Driving it with control-lumenfin

Preconditions:

- `control-lumenfin doctor --run-id <run-id>` reports `healthy: true` at `1280x820`, `100%` scale, `Minimalistic` nav.
- `extra_manifest` is read from `control-lumenfin info --run-id <run-id>` and `Fixture Nightly` is not yet installed.

- **Open Add-ons.** Press `5`. Run `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.5 5` and capture `addons/before.png` with `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> addons/before.png`. The screen lists `Lumenfin Fixture` (and `Cinemeta` with a `Core` badge when online).
- **Prepare clipboard and open modal.** Copy `extra_manifest` to the run clipboard and click `+ Add Add-on`. Run `.agents/skills/verify/scripts/control-lumenfin clipboard-set --run-id <run-id> "<extra_manifest>"` and `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.4 908 110`. The `Add Add-on` modal opens with focus in the URL field.
- **Paste and install.** Press `Ctrl+V` then `Return`. Run `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.3 ctrl+v` and `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.5 Return`, then wait with `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'any(a.get("name") == "Fixture Nightly" for a in data.get("addons", []))'`. The modal closes, a toast confirms installation, and `Fixture Nightly` appears in the installed list.
- **Capture installed proof.** Run `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> addons/installed.png` and `.agents/skills/verify/scripts/control-lumenfin profile --run-id <run-id>`. Both the screenshot and `profile.json` show `Fixture Nightly`, and mode is `0o600`.
- **Verify uninstall.** Inspect card order in `addons/installed.png` and uninstall `Fixture Nightly` so the next CLI step proves a fresh add rather than an in-place refresh: click `(1170, 480)` when `Fixture Nightly` is the third card (online, after `Cinemeta` and `Lumenfin Fixture`) or `(1170, 336)` when it is the second card (offline). Wait with `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'not any(a.get("name") == "Fixture Nightly" for a in data.get("addons", []))'` and confirm removal in `control-lumenfin profile --run-id <run-id>`. If you ever uninstall `Lumenfin Fixture` instead, re-install it via Search (`0`, `type --enter "<fixture_manifest>"`, `wait-profile` for `Lumenfin Fixture`, then `Escape`, `1`) before continuing.
- **Verify CLI import and check.** Run `printf '%s\n' "<extra_manifest>" | .agents/skills/verify/scripts/control-lumenfin cli --run-id <run-id> -- --import-addon --check`. Exit code is `0`; stdout prints `Saved and verified the configured add-on. Movie streams supported: true. Series streams supported: true.` and `Direct streams: 1. TorBox labels, hosts or paths: 1. No video requested.`; fixture log records `/stremio/extra/stream/movie/tt0133093.json` with no `/clip.mp4` request.
- **Reload GUI after CLI edit.** Run `.agents/skills/verify/scripts/control-lumenfin relaunch --run-id <run-id>`, press `5`, and capture `addons/after-cli.png`. The running GUI displays `Fixture Nightly` loaded from `profile.json`.

## Gotchas

- Pressing `5` while a text input or modal is open types `5` instead of opening Add-ons. Press `Escape` first to clear focus.
- Running `lumenfin --import-addon` edits `profile.json` on disk without notifying an already-running GUI window. Run `control-lumenfin relaunch` right after CLI import so the GUI does not overwrite the imported add-on on its next save.
- On an empty profile without internet access, `lumenfin --import-addon` tries to bootstrap public Cinemeta first and fails offline. Seed an add-on first (baseline `launch`) or run online when testing empty-profile CLI import.
- Card vertical positions shift depending on whether online Cinemeta is installed as card 1; always inspect `addons/before.png` before clicking a card's `Uninstall` button.
