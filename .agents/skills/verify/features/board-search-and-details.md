# Board, search, discover, and details

Board, Search, Discover, and Details let a user browse installed catalogs, filter by type and genre, search titles or paste stream and add-on URLs, inspect movie or series metadata, and pick a playable stream.

## Sub-features

- `board-spotlight-and-shelves` renders the spotlight hero (with Watch, Watch Later, and pager/autoplay controls) above catalog shelves loaded from installed add-ons.
- `search-query-and-history` opens Search, edits queries with live suggestions, saves submitted queries to `search_history`, and displays matching catalog shelves.
- `search-url-classification` installs an add-on when a `manifest.json` or `stremio://` URL is pasted or submitted, and starts direct playback for a media or `magnet:` URL.
- `discover-filters-and-preview` switches Discover type, catalog, and genre filters, selects a title into the right preview panel, and opens Details on a second click or via **Details**.
- `details-movie-and-streams` opens movie Details, auto-fetches streams and subtitles, toggles Watch Later or Release Notifications, and filters streams by provider or **TorBox**.
- `details-series-and-episodes` opens series Details, switches seasons (poster rail or list mode), searches episodes, toggles season or episode watched state via right-click, and loads episode streams on click.

## How to get to it (user POV)

- Press `1` or click the **Board** tab in the floating pill bar (or left rail in **Standard** navigation).
- Press `2` or click the **Discover** tab.
- Press `0`, press `Ctrl+K`, or click the search icon or bar to open **Search**.
- Click any spotlight hero CTA, catalog poster card, search suggestion, search result card, or Discover preview **Details** button to open **Details**.
- Press `Esc`, press `Backspace` (with no input focused), or click the back chevron to navigate back.

## Driving it with control-lumenfin

Preconditions:

- Run `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>` and confirm `doctor` passes.
- `Lumenfin Fixture` is installed and serves `The Matrix` (`tt0133093`), `Interstellar` (`tt0816692`), and `Breaking Bad` (`tt0903747`).

- **Board baseline.** Press `1` via `control-lumenfin key --run-id <run-id> --wait 0.4 1` and capture `control-lumenfin screenshot --run-id <run-id> board.png`. Verify `/stremio/fixture/catalog/movie/verify-top.json` and `/stremio/fixture/catalog/series/verify-series.json` returned HTTP `200` via `control-lumenfin requests --run-id <run-id> --path-contains "/catalog/"`.
- **Search query and editing.** Open Search with `control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+k`, type a misspelled query and fix it with cursor editing: `control-lumenfin type --run-id <run-id> --wait 0.4 "matrx"`, `control-lumenfin key --run-id <run-id> --wait 0.2 Left`, `control-lumenfin type --run-id <run-id> --wait 0.5 "i"`. Confirm live search fires with `control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/catalog/movie/verify-top/search=matrix.json" --status 200`.
- **Search submit and history.** Submit with `control-lumenfin key --run-id <run-id> --wait 0.5 Return`. Confirm `search_history` records `"matrix"` with `control-lumenfin wait-profile --run-id <run-id> --check search-saved` and capture `search-results.png`.
- **Open movie details and auto-fetched streams.** Click the first search result card (`115 320` on the `1280x820` grid; inspect `search-results.png` if coordinates shift) via `control-lumenfin click --run-id <run-id> --wait 1.0 115 320`. Confirm stream and subtitle requests hit the fixture: `control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/stream/movie/tt0133093.json" --status 200` and `control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/subtitles/movie/tt0133093.json" --status 200`. Capture `details-movie.png` showing both **TorBox test** and **Direct 1080p** plus the **TorBox** filter pill.
- **Open series details and episode streams.** Return with `control-lumenfin key --run-id <run-id> --wait 0.4 Escape Escape`, search `"breaking"`, press `Return`, wait for `/stremio/fixture/catalog/series/verify-series/search=breaking.json`, and open `Breaking Bad`. Capture `details-series.png`, click Episode 1 (`Pilot`), and confirm `/stremio/fixture/stream/series/tt0903747:1:1.json` returns `200`.
- **Discover filters.** Navigate with `control-lumenfin key --run-id <run-id> --wait 0.6 2`, capture `discover.png`, click the **Genre** dropdown to filter by `Sci-Fi`, and confirm `/stremio/fixture/catalog/movie/verify-top/genre=Sci-Fi.json` returns `200`. Click a poster once to update the right preview panel, then click the same poster (or **Details**) to open Details.
- **Direct URL classification.** Fetch `direct_clip_url` from `control-lumenfin info --run-id <run-id>`, press `ctrl+k`, set clipboard with `control-lumenfin clipboard-set --run-id <run-id> "<direct_clip_url>"`, and press `ctrl+v`. Confirm playback starts against `/clip.mp4` (`wait-request --path-contains "/clip.mp4"`), then stop with `control-lumenfin key --run-id <run-id> --wait 0.4 q`.

## Gotchas

- **Discover requires two clicks to open Details:** the first click on an unselected poster updates only the right preview panel; click the same poster again or click **Details** in the preview panel.
- **Movie versus series stream fetching:** opening movie Details auto-fetches streams and opens the Streams dock immediately. Series Details waits until you click an episode card or the **Play S1 E1** primary button.
- **TorBox and Provider filter visibility:** the **TorBox** filter pill appears only when at least one TorBox stream and more than one total stream exist. The provider dropdown appears only when streams come from at least two distinct add-ons.
- **Cinemeta auto-installs first on online hosts:** on first launch with an empty profile and internet access, Lumenfin installs Cinemeta before `launch` seeds `Lumenfin Fixture`. Cinemeta then serves `/meta/` for `tt*` titles and appears as the first shelf on Board and Search (`Popular - Movie`), while `Lumenfin Fixture` still serves `/stream/`, `/subtitles/`, and `/catalog/verify-*`.
- **Loopback suppresses third-party enrichment:** when only loopback add-ons (`127.0.0.1`) are installed (such as offline hosts where Cinemeta fails to install), TVMaze, JustWatch, and IMDb cast-photo enrichment calls are intentionally skipped. When Cinemeta is installed, those enrichment calls run normally.
- **DLNA casting requires a LAN renderer:** clicking **Find Cast Devices** in the Streams dock returns no devices in an isolated environment without a UPnP or DLNA renderer on the local network.
- **No Download button on Details:** on Linux desktop, downloading video or subtitles is triggered from the Player **More Options** popup, not from Details.
