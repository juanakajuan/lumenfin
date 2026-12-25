# Board, search, discover, and details

Board, Search, Discover, and Details let a user browse installed catalogs, filter by type and genre, search titles or paste stream and add-on URLs, inspect movie or series metadata, and pick a playable stream.

## Sub-features

- `board-spotlight-and-shelves` renders the spotlight hero (with Watch, Watch Later, and pager/autoplay controls) above catalog shelves loaded from installed add-ons.
- `search-query-and-history` opens Search, edits queries with live suggestions, saves submitted queries to `search_history`, and displays matching catalog shelves.
- `search-url-classification` installs an add-on when a `manifest.json` or `stremio://` URL is pasted or submitted, and starts direct playback for a media or `magnet:` URL.
- `discover-filters-and-preview` switches Discover type, catalog, and genre (`All` / genre) filters, selects a title into the right preview panel (with Watch Later, Watched toggle, clickable genres/cast/directors), and opens Details on a second click or via **Details**.
- `details-movie-and-streams` opens movie Details, auto-fetches streams and subtitles, provides hero actions (**Play** / **Resume**, **Watch Later**, **Save to list**, **Rate** star modal showing `X/5` beside IMDb, **More actions**, **Digital Release Alerts**), shows **Cast**, **Trailers**, and **Movie Details**, and filters streams by provider or **All (N)** / **TorBox (M)**.
- `details-series-and-episodes` opens series Details, provides **Play S# E#** / **Resume S# E#**, **Follow**, **Save to list**, **Rate**, and **More actions** (including **Search Episodes**), switches seasons (**Posters** rail or **List** chips), toggles season or episode watched state via right-click, and loads episode streams on click.

## How to get to it (user POV)

- Press `1`, click the **Board** tab in the floating pill bar (or left rail in **Standard** navigation), or click the top-left brand logo.
- Press `2`, click the **Discover** tab, click **See All** on a Board catalog shelf, or click a genre chip on Details or Discover preview.
- Press `0`, press `Ctrl+K`, click the search icon or bar, or click a cast/director chip on Details or Discover preview to open **Search** (also open Profile Menu -> **Play URL / Magnet link** for direct links).
- Click any spotlight hero CTA or title/logo, catalog poster card, search suggestion, search result card, or Discover preview **Details** button to open **Details**.
- Press `Esc` (layered: closes menus, non-Search inputs, fullscreen, and the Details Streams dock before navigating back), press `Backspace` (with no input focused), use `Alt+Left` / `Alt+Right` or Mouse 4 / 5, or click the back chevron to navigate back and forward.

## Driving it with control-lumenfin

Preconditions:

- Run `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>` and confirm `doctor` passes.
- `Lumenfin Fixture` is installed and serves `The Matrix` (`tt0133093`), `Interstellar` (`tt0816692`), and `Breaking Bad` (`tt0903747`).

- **Board baseline.** Press `1` via `control-lumenfin key --run-id <run-id> --wait 0.4 1` and capture `control-lumenfin screenshot --run-id <run-id> board.png`. Verify `/stremio/fixture/catalog/movie/verify-top.json` and `/stremio/fixture/catalog/series/verify-series.json` returned HTTP `200` via `control-lumenfin requests --run-id <run-id> --path-contains "/catalog/"`.
- **Search query and editing.** Open Search with `control-lumenfin key --run-id <run-id> --wait 0.4 ctrl+k`, type a misspelled query and fix it with cursor editing: `control-lumenfin type --run-id <run-id> --wait 0.4 "matrx"`, `control-lumenfin key --run-id <run-id> --wait 0.2 Left`, `control-lumenfin type --run-id <run-id> --wait 0.5 "i"`. Confirm live search fires with `control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/catalog/movie/verify-top/search=matrix.json" --status 200`.
- **Search submit and history.** Submit with `control-lumenfin key --run-id <run-id> --wait 0.5 Return`. Confirm `search_history` records `"matrix"` with `control-lumenfin wait-profile --run-id <run-id> --check search-saved` and capture `search-results.png`.
- **Open movie details and auto-fetched streams.** Click the first search result card (`115 320` on the `1280x820` grid; inspect `search-results.png` if coordinates shift) via `control-lumenfin click --run-id <run-id> --wait 1.0 115 320`. Confirm stream and subtitle requests hit the fixture: `control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/stream/movie/tt0133093.json" --status 200` and `control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/subtitles/movie/tt0133093.json" --status 200`. Capture `details-movie.png` showing **TorBox test**, **Direct 1080p**, **All (2)** / **TorBox (1)** pills, and the hero star **Rate** button.
- **Open series details and episode streams.** Open a fresh Search with `control-lumenfin key --run-id <run-id> --wait 0.3 ctrl+k` (if already on Search, clear the existing text with `ctrl+a BackSpace`), type `"breaking bad"` without pressing `Return` (`control-lumenfin type --run-id <run-id> --wait 0.8 "breaking bad"`), confirm `/stremio/fixture/catalog/series/verify-series/search=breaking%20bad.json` returns `200`, and pick the top live suggestion (`Breaking Bad`) with `control-lumenfin key --run-id <run-id> --wait 1.2 Down Return`. Capture `details-series.png`, click **Play S1 E1** (or Episode 1 `Pilot`), and confirm `/stremio/fixture/stream/series/tt0903747:1:1.json` returns `200`.
- **Discover filters.** Navigate with `control-lumenfin key --run-id <run-id> --wait 0.6 2` and capture `discover.png`. On online hosts where Cinemeta is installed, switch the Catalog dropdown from **Popular** to **Verify Movies** first. Then click the genre dropdown (labeled **All** when unfiltered), select `Sci-Fi`, and confirm `/stremio/fixture/catalog/movie/verify-top/genre=Sci-Fi.json` returns `200`. Click an unselected poster once to update the right preview panel, then click the same poster (or **Details**) to open Details.
- **Direct URL classification.** Fetch `direct_clip_url` from `control-lumenfin info --run-id <run-id>`, press `ctrl+k`, set clipboard with `control-lumenfin clipboard-set --run-id <run-id> "<direct_clip_url>"`, and press `ctrl+v`. Confirm playback starts against `/clip.mp4` (`requests --path-contains "/clip.mp4"` shows a fresh request with `x_fixture: null`), then stop with `control-lumenfin key --run-id <run-id> --wait 0.4 q` and exit the focused Search bar with `Escape Escape` before sending digit navigation keys.

## Gotchas

- **Discover requires two clicks to open Details:** the first click on an unselected poster updates only the right preview panel; click the same poster again or click **Details** in the preview panel.
- **Movie versus series stream fetching and primary CTA:** opening movie Details auto-fetches streams and opens the Streams dock immediately; once streams are loaded, clicking **Play** on a movie starts the first non-external stream directly. Series Details waits until you click an episode card or **Play S1 E1** (on online hosts, multi-season Cinemeta series place the **Episodes** carousel below the fold, so **Play S1 E1** is the fastest path).
- **TorBox and Provider filter visibility:** the **All (N)** / **TorBox (M)** pills appear when at least one TorBox stream and more than one total stream exist (or while the TorBox filter is active). The **All Addons** dropdown appears only when streams come from at least two distinct add-ons.
- **Cinemeta auto-installs first on online hosts:** on first launch with an empty profile and internet access, Lumenfin installs Cinemeta before `launch` seeds `Lumenfin Fixture`. Cinemeta then appears as the first catalog on Board, Search (`Popular - Movie` pushes series shelves below the fold), and Discover (`Popular`), and serves `/meta/` for `tt*` titles, while `Lumenfin Fixture` still serves `/stream/`, `/subtitles/`, `/catalog/verify-*`, and `/meta/` for `lf-*` IDs.
- **Search focus after `Escape` or direct URL stop:** pressing `Escape` twice from movie Details closes the Streams dock and returns to Search with the previous query unfocused (`ctrl+k` while already on Search focuses without clearing it). Stopping direct URL playback launched from Search (`q`) leaves the Search input focused, so press `Escape Escape` before using digit navigation (`1`–`6`).
- **Poster rating badges live only in Library:** rating a title shows `X/5` beside IMDb on Details and a star badge on Library poster cards, not on Board, Search, or Discover poster cards.
- **Loopback suppresses third-party enrichment:** when only loopback add-ons (`127.0.0.1`) are installed (such as offline hosts where Cinemeta fails to install), TVMaze, JustWatch, and IMDb cast-photo enrichment calls are intentionally skipped. When Cinemeta is installed, those enrichment calls run normally.
- **DLNA casting requires a LAN renderer:** clicking **Find Cast Devices** in the Streams dock returns no devices in an isolated environment without a UPnP or DLNA renderer on the local network.
- **No Download button on Details:** on Linux desktop, downloading video or subtitles is triggered from the Player **More Options** popup, not from Details.
