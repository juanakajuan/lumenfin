# Search and inspect titles

Search and Details let a user search installed catalogs by title, inspect persisted search history, open a movie or series Details screen, browse streams or episodes, filter streams to `TorBox`, and return cleanly.

## Sub-features

- `search-open` opens Search from both `0` and `Ctrl+K` with focus in the search pill (and opens the `Recent searches` dropdown when `search_history` is non-empty).
- `search-suggestions-edit` supports caret/selection editing (`Left`/`Right`/`Home`/`End`/`Delete`, `Ctrl+A`/`C`/`X`/`V`) and displays live title suggestions in the Search dropdown (`Up`/`Down` + `Enter` opens Details or runs a recent search).
- `search-query` queries searchable add-ons, displays poster rows, and records the query in `search_history`.
- `search-clear` clears the active query and returns to the empty Search view.
- `details-open` opens Details from a Search poster and loads metadata and streams (or series episodes).
- `details-torbox-filter` toggles between `All` and `TorBox` stream lists on Details.

## How to get to it (user POV)

- Press `0` when focus is outside a text input or modal.
- Press `Ctrl+K` from any non-player, non-pending-episode screen without an open modal or active profile PIN lock.
- Click the search icon in the Minimalistic floating pill bar (or click the top search bar in Standard layout).
- Select any poster card on Board, Discover, Library, or Search results to open Details.

## Driving it with control-lumenfin

Preconditions:

- `control-lumenfin doctor --run-id <run-id>` reports `healthy: true` at `1280x820`, `100%` scale, `Minimalistic` nav.
- `Lumenfin Fixture` is installed (baseline `launch`).

- **Open Search via `Ctrl+K`.** Run `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+k` and `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> search/empty.png`. The Search empty state appears with the floating search pill focused.
- **Return and open via `0`.** Press `Escape` then `0`. Run `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.3 Escape` and `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 0`. The same Search screen opens with input focus.
- **Edit query and check live suggestions.** Type `matrx`, move left, insert `i`, and wait for catalog suggestions:
  - `.agents/skills/verify/scripts/control-lumenfin type --run-id <run-id> --wait 0.4 matrx`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.2 Left`
  - `.agents/skills/verify/scripts/control-lumenfin type --run-id <run-id> --wait 0.5 i`
  - `.agents/skills/verify/scripts/control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/catalog/movie/verify-top/search=matrix.json" --status 200`
  - Capture `search/suggestions.png` with `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> search/suggestions.png`. The Search dropdown lists matching titles with `Press Enter for all results`.
- **Submit query.** Press `Return`, wait for `search_history` persistence and poster delivery, then capture `search/results.png`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 1.2 Return`
  - `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr '"matrix" in data.get("search_history", [])'`
  - `.agents/skills/verify/scripts/control-lumenfin wait-request --run-id <run-id> --path-contains "/art/matrix-poster.png" --status 200`
  - Capture `search/results.png` with `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> search/results.png`.
- **Confirm history persistence.** Run `.agents/skills/verify/scripts/control-lumenfin profile --run-id <run-id>`. `search_history` starts with `"matrix"`.
- **Open movie Details.** Click the first `The Matrix` poster card at `(115, 300)`. Run `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.5 115 300` and wait for stream lookup with `.agents/skills/verify/scripts/control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/stream/movie/tt0133093.json" --status 200`. Capture `search/details-all.png`. Details shows `The Matrix` metadata on the left and the right streams panel with `All (2)`, `TorBox (1)`, `TorBox test`, and `Direct 1080p`.
- **Filter to TorBox.** Click the `TorBox (1)` pill at `(955, 110)`. Run `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.4 955 110` and capture `search/details-torbox.png`. Run `.agents/skills/verify/scripts/control-lumenfin diff-images --run-id <run-id> search/details-all.png search/details-torbox.png`. `TorBox (1)` is active and `Direct 1080p` is hidden.
- **Restore All, clear Search, and check Recent searches dropdown.** Click `All (2)` at `(875, 110)`, press `Escape` to return to Search results, click `Clear` at `(1200, 110)`, and capture `search/cleared.png`. The empty Search view (four hint cards) returns. Reopen Search with `Ctrl+K` (`control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+k`) and capture `search/recent-dropdown.png` to confirm the `Recent searches` dropdown lists `matrix` alongside `Clear history`.

## Gotchas

- Typing `1`–`6` while on Search types characters into the search box instead of switching tabs. When the Search dropdown (`Recent searches` or live suggestions) is open, the first `Escape` closes the dropdown and a second `Escape` leaves Search.
- Entering an `http://`, `https://`, `stremio://`, or `magnet:` string in Search does not run a catalog query: any `stremio://` URL or `http(s)://.../manifest.json` URL installs an add-on, and other HTTP/magnet URLs start direct playback. Pasting (`Ctrl+V`) such a URL into Search triggers install or direct playback immediately without pressing `Return`.
- Online runs have both `Cinemeta` and `Lumenfin Fixture` installed, so `Popular - Movie` appears above `Verify Movies`. Searching `matrix` places `The Matrix` (`tt0133093`) in slot 1 `(115, 300)` both online and offline.
- The `All` / `TorBox` pills only appear when more than one stream is returned and at least one matches TorBox (`Lumenfin Fixture` returns two streams for `tt0133093` to satisfy this precondition).
