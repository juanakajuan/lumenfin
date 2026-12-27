# Add-ons and CLI import

Add-ons let a user install, refresh, filter, inspect, share, and uninstall Stremio add-ons from the desktop UI, the Search bar, or the `--import-addon` CLI command.

## Sub-features

- `addons-page-and-filters` opens the Add-ons screen (`5`), switches source with the **Installed** / **Official** / **Community** chips (with **Load again** and **Clear filters** empty-state buttons), and filters by content type (**All types**, `Movie`, `Series`, `Channel`, `TV`, `Other`) and inline search text.
- `addons-modal-install` opens the **Install from URL** modal, pastes or types a manifest URL (`https://`, `stremio://`, or loopback `http://.../manifest.json`), and installs or refreshes the add-on into `profile.json`.
- `addons-searchbar-install` installs an add-on directly when a manifest URL is pasted (`Ctrl+V`, installs immediately without pressing `Return`) or submitted (`Return`) in Search (`0` or `Ctrl+K`).
- `addons-card-actions` opens Add-on Details on row click, opens **Configure** in the browser for configurable add-ons, installs directly from directory listings, refreshes a manifest, shares the URL, and uninstalls non-core add-ons (Cinemeta shows **Built in** instead).
- `addons-cli-import` imports a manifest URL from `stdin` via `lumenfin --import-addon [--check]`, verifies persistence in the active profile of `profile.json`, and with `--check` validates movie stream availability for `tt0133093`.

## How to get to it (user POV)

- Press `5` (with no input focused), click **Add-ons** in the **Standard** left side rail, open the Profile Menu and select **Add-ons**, or click **Browse Addons** / **Install Cinemeta** on an empty Board.
- On the Add-ons page, click **Install from URL** to open the install modal (supports typing, `Ctrl+V`, **Paste from clipboard**, **Cinemeta**, **OpenSubtitles v3**, and conditional **Clear** pills).
- Press `0` or `Ctrl+K` anywhere in the app and paste (`Ctrl+V` installs immediately) or type and submit (`Return`) a `manifest.json` or `stremio://` URL.
- Run `lumenfin --import-addon` or `lumenfin --import-addon --check` in a terminal with the manifest URL on `stdin`.

## Driving it with control-lumenfin

Preconditions:

- Run `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>` and confirm `doctor` passes.
- `Lumenfin Fixture` is already installed; `extra_manifest` from `control-lumenfin info --run-id <run-id>` points to `Fixture Nightly` (`/stremio/extra/manifest.json`).

- **Open Add-ons page.** Press `control-lumenfin key --run-id <run-id> --wait 0.5 5` and capture `addons-initial.png`. Confirm `Lumenfin Fixture` is visible and `Fixture Nightly` is not yet installed with `control-lumenfin wait-profile --run-id <run-id> --check addon-removed`.
- **Install via the Install from URL modal and clipboard.** Read `extra_manifest` from `control-lumenfin info --run-id <run-id>`, set clipboard with `control-lumenfin clipboard-set --run-id <run-id> "<extra_manifest>"`, click **+ Install from URL** (top right in `addons-initial.png`, around `1168 108`), press `control-lumenfin key --run-id <run-id> --wait 0.3 ctrl+v Return`, and confirm installation via `control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/extra/manifest.json" --status 200` and `control-lumenfin wait-profile --run-id <run-id> --check addon-installed`. The modal closes on success, so do not press `Escape` (it navigates back). Capture `addons-installed.png`.
- **Inspect Details and uninstall via UI.** Click the `Fixture Nightly` row in `addons-installed.png`, capture `addon-details.png`, press `Escape`, then click **Uninstall** on `Fixture Nightly` and confirm removal via `control-lumenfin wait-profile --run-id <run-id> --check addon-removed`. Capture `addons-after-uninstall.png`.
- **Install immediately via Search paste.** With `extra_manifest` still on the clipboard, press `control-lumenfin key --run-id <run-id> --wait 0.3 ctrl+k` then `control-lumenfin key --run-id <run-id> --wait 0.6 ctrl+v` (no `Return` needed). Confirm `wait-profile --check addon-installed`, press `Escape Escape 5`, and uninstall `Fixture Nightly` back to baseline.
- **Install and check via CLI.** Pipe `extra_manifest` into the isolated CLI:
  ```bash
  .agents/skills/verify/scripts/control-lumenfin info --run-id <run-id> \
    | python3 -c 'import json, sys; print(json.load(sys.stdin)["extra_manifest"])' \
    | .agents/skills/verify/scripts/control-lumenfin cli --run-id <run-id> -- --import-addon --check
  ```
  Confirm exit code `0`, stdout reports `Movie streams supported: true. Series streams supported: true.` plus direct and TorBox stream counts, `/stremio/extra/stream/movie/tt0133093.json` returns `200` (`wait-request`), and `wait-profile --check addon-installed` passes.
- **Verify CLI persistence in the GUI.** Run `control-lumenfin relaunch --run-id <run-id>` immediately (before making any GUI changes that would overwrite `profile.json`), confirm `doctor` passes, press `5`, capture `addons-after-cli-relaunch.png`, and confirm `Fixture Nightly` is rendered in the UI.

## Gotchas

- **Official and Community catalogs require live internet:** choosing the **Official** or **Community** chip fetches hardcoded `https://v3-cinemeta.strem.io/addon_catalog/all/{official|community}.json` URLs and cannot be redirected to `fixture-server.py`.
- **Loopback HTTP is allowed only for local hosts:** `Addon::install` accepts `https://.../manifest.json`, `stremio://.../manifest.json`, or loopback `http://` (`127.0.0.0/8`, `0.0.0.0`, `::1`, `::`, `localhost`, `*.localhost`). Manifests with `behaviorHints.configurationRequired: true` are rejected.
- **Cinemeta core protection and empty-profile CLI bootstrap:** on an empty add-on list (such as `--no-seed`), both GUI startup and `--import-addon` attempt to auto-install Cinemeta (`https://v3-cinemeta.strem.io/manifest.json`) first — so `--import-addon` on an empty profile fails offline. Once installed, Cinemeta displays **Built in** and cannot be uninstalled.
- **CLI arg order and live-GUI overwrite:** `--import-addon` must be arg 1 and `--check` must be arg 2. Because the running GUI keeps `profile.json` in memory, `relaunch` right after `--import-addon` before triggering GUI saves.
- **No UI reorder control and single-install lock:** add-on ordering is fixed by install order, and only one install or refresh runs at a time (`Installing…`).
- **CLI `--import-addon --check` requires direct streams for `tt0133093`:** `--check` exits non-zero unless the add-on advertises `stream` for movie `tt0133093` and returns at least one direct HTTP stream.
