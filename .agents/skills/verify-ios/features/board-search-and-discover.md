# Board, Search, and Discover

Board, Search, and Discover let a user browse catalog rails on the Board tab, search installed catalogs or paste smart links (manifest URLs, direct stream URLs, IMDb IDs) from the inline search bar, and filter browseable catalogs by media type, catalog, and genre on the Discover tab.

## Sub-features

- `board-rails` renders catalog rails from installed add-ons, supports `"See All"` into a full catalog grid, and refreshes via pull-to-refresh or tapping the `"Lumenfin"` brand button.
- `board-continue-watching` displays in-progress titles in the `"Continue Watching"` rail with `"See All"` and card context menus (`"Details"`, `"Remove from Continue Watching"`).
- `search-catalog` searches installed searchable add-ons from the Board toolbar `"Search"` field with `"All"` / `"Movie"` / `"Series"` media-type filtering and quick-match autocomplete.
- `search-smart-inputs` recognizes pasted add-on manifests (`"Add-on Link Detected"`), direct stream URLs (`"Direct Stream URL Detected"`), and IMDb IDs (`"IMDb ID Detected"`).
- `discover-filters` browses catalog posters in a 3-column grid on the `"Discover"` tab with Type, Catalog, and Genre menus and pagination (`"Load More"`).

## How to get to it (user POV)

- Tap the `"Board"` tab to view home catalog rails and `"Continue Watching"`.
- Tap `"See All"` on any Board rail to open its full catalog grid (`CatalogGridView`).
- Tap the `"Search"` field in the Board navigation bar (or tap a cast/director/writer name in Details) to open inline search.
- Tap the `"Discover"` tab (or tap a genre chip in Details, `"Open Discover"` in an empty Library, or `"Discover Series"` in an empty Calendar) to browse filtered catalogs.

## Driving it with agent-device

Preconditions:

- `control-lumenfin-ios doctor --run-id <run-id>` reports `ok: true`.
- App is launched with the local fixture add-on installed: `"$AD" open com.juanix.lumenfin --relaunch --launch-args --verify-addon --launch-args "<manifest_url>" --launch-args --verify-tab --launch-args home`.

- **Verify Board rails.** Inspect the initial Board tree and screenshot (`"$AD" snapshot -i`, `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/board-rails.png" --pixel-density 3`). Default Cinemeta rails (`"Popular – Movie"`, `"Popular – Series"`) appear first; scroll down (`"$AD" scroll down --settle` twice) until `"Fixture Movies – Movie"` and `"Fixture Series – Series"` appear, then run `"$AD" snapshot -i`.
- **Open See All catalog grid.** Tap the specific `@eN` ref for `"See All"` beside `"Fixture Movies – Movie"` (not bare `'label="See All"'`). Run `"$AD" press "@eN" --settle`, `"$AD" wait text "Fixture Movies"`, and `"$AD" snapshot -i`. Confirm horizontal genre chips (`"All"`, `"Action"`, `"Sci-Fi"`) and `"Fixture MKV Test"` appear. Return with `"$AD" back --settle`.
- **Search installed catalogs.** Focus the `"Search"` bar (`role=search`) and enter `"Fixture"`. Run `"$AD" fill 'role=search' "Fixture" --settle`, `"$AD" wait text "Fixture MKV Test"`, `"$AD" wait text "Fixture Series Test"`, `"$AD" snapshot -i`, and `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/search-results.png" --pixel-density 3`. Confirm `"QUICK MATCHES"` lists `"Fixture MKV Test, Movie, ·, 2026, 9.1, IMDb"` and `"Fixture Series Test, Series, ·, 2026–, 8.8, IMDb"`. Filter with `"$AD" press 'role=button label="Movie"' --settle` (series match disappears) and restore `"$AD" press 'role=button label="All"' --settle`.
- **Test smart input detection.** Clear the search field and enter `"tt9999001"`. Run `"$AD" press 'label="Clear text"' --settle`, `"$AD" fill 'role=search' "tt9999001" --settle`, and `"$AD" wait text "IMDb ID Detected"`. Confirm `"Open Movie"` and `"Open Series"` appear. Dismiss search via `"$AD" press 'role=button label="Cancel"' --settle`.
- **Browse Discover with Catalog and Genre filters.** Switch to `"Discover"` (`"$AD" press 'label="Discover"' --settle`, `"$AD" wait text "Discover"`, `"$AD" snapshot -i`). Because Cinemeta installs first, Discover defaults to Cinemeta's `"Popular"` catalog; open the Catalog menu (`"$AD" press 'role=popupbutton label="Popular"' --settle`, or its inner button `@eN` ref) and choose `"$AD" press 'label="Fixture Movies"' --settle`, then `"$AD" wait text "Fixture MKV Test"`. Open Genre (`"$AD" press 'label="All Genres"' --settle`), choose `"$AD" press 'label="Sci-Fi"' --settle`, `"$AD" wait text "Fixture MKV Test"`, and capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/discover-filtered.png" --pixel-density 3`.
- **Proof.** Capture the fixture HTTP log with `.agents/skills/verify-ios/scripts/control-lumenfin-ios requests --run-id <run-id> > ".audit/verify-ios-evidence/<run-id>/board-search-discover-requests.json"`. Confirm `/stremio/fixture/catalog/movie/fixture-movies` and search/genre requests returned HTTP `200`.

## Gotchas

- `Search` stays active whenever the search query is non-empty; tap `"Cancel"` or the `"Lumenfin"` brand button to clear it and return to Board rails.
- In `agent-device`, the iOS search bar role is `role=search` (not `role=searchfield`), and quick-match buttons have composite labels (e.g. `"Fixture MKV Test, Movie, ·, 2026, 9.1, IMDb"`), so tap them by snapshot `@eN` ref.
- Cinemeta's default catalog rails appear above newly installed add-ons on Board (up to 6 total rails), and Discover defaults to Cinemeta's first catalog (`"Popular"`). Scroll down on Board or explicitly switch Discover's Catalog menu to `"Fixture Movies"` / `"Fixture Series"`.
- Multiple Board rails (plus `"Continue Watching"`) share the label `"See All"`; always tap the specific rail's `"See All"` `@eN` ref from `snapshot -i`.
- On Discover, switching Type from `"Movie"` (when `"Fixture Movies"` is selected) to `"Series"` resets the Catalog pill to `"Popular"` while its outer `popupbutton` AX frame can remain wider and overlap `"All Genres"`; tap the inner button `@eN` ref immediately following the `"Popular"` `popupbutton` in `snapshot -i` to open the Catalog menu reliably.
- Live remote search suggestions debounce for 220ms and only fire once the query is at least 2 characters long; use `"$AD" wait text "..."` rather than immediate snapshots.
- If no catalog add-ons are installed, Board shows `"No Catalogs Yet"` (with `"Install Cinemeta"`, `"Browse Add-ons"`, `"Refresh Board"`) and Discover shows `"No Catalogs Available"`.
- `"Continue Watching"` only appears on Board after at least one title has saved playback progress; verify it after running a playback recipe.
