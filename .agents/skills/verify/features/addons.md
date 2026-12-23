# Add-ons and CLI import

Add-ons let a user install, refresh, filter, inspect, share, and uninstall Stremio add-ons from the desktop UI, the Search bar, or the `--import-addon` CLI command.

## Sub-features

- `addons-page-and-filters` opens the Add-ons screen (`5`), filters installed add-ons by catalog (`Installed`, `Official`, `Community`), content type (`All`, `Movie`, `Series`, `Channel`, `TV`, `Other`), and inline search text.
- `addons-modal-install` opens the **Add Add-on** modal, pastes or types a manifest URL (`https://`, `stremio://`, or loopback `http://.../manifest.json`), and installs the add-on into `profile.json`.
- `addons-searchbar-install` installs an add-on directly when a manifest URL is pasted (`Ctrl+V`) or submitted (`Return`) in Search (`0` or `Ctrl+K`).
- `addons-card-actions` opens Add-on Details on card click, refreshes a manifest, shares the URL, and uninstalls non-core add-ons (protecting Cinemeta with a **Core** badge).
- `addons-cli-import` imports a manifest URL from `stdin` via `lumenfin --import-addon [--check]`, verifies persistence in `profile.json`, and with `--check` validates movie stream availability for `tt0133093`.

## How to get to it (user POV)

- Press `5` (with no input focused) or open the Profile Menu and select **Add-ons**.
- On the Add-ons page, click **Add Add-on** to open the URL install modal (supports typing, `Ctrl+V`, **Paste from clipboard**, **Cinemeta**, and **OpenSubtitles v3** pills).
- Press `0` or `Ctrl+K` anywhere in the app and paste or submit a `manifest.json` or `stremio://` URL.
- Run `lumenfin --import-addon` or `lumenfin --import-addon --check` in a terminal with the manifest URL on `stdin`.

## Driving it with control-lumenfin

Preconditions:

- Run `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>` and confirm `doctor` passes.
- `Lumenfin Fixture` is already installed; `extra_manifest` from `control-lumenfin info --run-id <run-id>` points to `Fixture Nightly` (`/stremio/extra/manifest.json`).

- **Open Add-ons page.** Press `control-lumenfin key --run-id <run-id> --wait 0.5 5` and capture `addons-initial.png`. Confirm `Lumenfin Fixture` is visible and `Fixture Nightly` is not yet installed with `control-lumenfin wait-profile --run-id <run-id> --check addon-removed`.
- **Install via Add Add-on modal and clipboard.** Read `extra_manifest` from `control-lumenfin info --run-id <run-id>`, set clipboard with `control-lumenfin clipboard-set --run-id <run-id> "<extra_manifest>"`, click **Add Add-on** (check `addons-initial.png` for the top-right button coordinates), press `control-lumenfin key --run-id <run-id> --wait 0.3 ctrl+v Return`, and confirm installation via `control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/extra/manifest.json" --status 200` and `control-lumenfin wait-profile --run-id <run-id> --check addon-installed`. Capture `addons-installed.png`.
- **Uninstall via UI.** Click **Uninstall** on the `Fixture Nightly` card in `addons-installed.png` and confirm removal via `control-lumenfin wait-profile --run-id <run-id> --check addon-removed`. Capture `addons-after-uninstall.png`.
- **Install and check via CLI.** Pipe `extra_manifest` into the isolated CLI:
  ```bash
  .agents/skills/verify/scripts/control-lumenfin info --run-id <run-id> \
    | python3 -c 'import json, sys; print(json.load(sys.stdin)["extra_manifest"])' \
    | .agents/skills/verify/scripts/control-lumenfin cli --run-id <run-id> -- --import-addon --check
  ```
  Confirm exit code `0`, stdout reports movie (`tt0133093`) and series (`tt0903747:1:1`) stream support plus direct and TorBox stream counts, `/stremio/extra/stream/movie/tt0133093.json` returns `200` (`wait-request`), and `wait-profile --check addon-installed` passes.
- **Verify CLI persistence in the GUI.** Run `control-lumenfin relaunch --run-id <run-id>`, confirm `doctor` passes, press `5`, capture `addons-after-cli-relaunch.png`, and confirm `Fixture Nightly` is rendered in the UI.

## Gotchas

- **Official and Community catalogs require live internet:** switching the catalog dropdown to **Official** or **Community** fetches hardcoded `https://v3-cinemeta.stremio.io/addon_catalog/all/{official|community}.json` URLs and cannot be redirected to `fixture-server.py`.
- **Loopback HTTP is allowed only for local hosts:** `Addon::install` accepts `https://.../manifest.json`, `stremio://.../manifest.json`, or loopback `http://` (`127.0.0.1`, `localhost`, `::1`). Manifests with `behaviorHints.configurationRequired: true` are rejected.
- **Cinemeta core protection:** on an empty add-on list (such as `--no-seed`), Lumenfin attempts to auto-install Cinemeta (`https://v3-cinemeta.strem.io/manifest.json`). Once installed, Cinemeta displays a **Core** badge and cannot be uninstalled.
- **No UI reorder control:** add-on ordering is fixed by install order; there is no reorder button in the desktop UI.
- **CLI `--import-addon --check` requires direct streams for `tt0133093`:** `--check` exits non-zero unless the add-on advertises `stream` for movie `tt0133093` and returns at least one direct HTTP stream.
