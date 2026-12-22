# Details and Stream Picker

Details and Stream Picker let a user inspect full movie or series metadata (synopsis, ratings, credits, cast, seasons, and episodes), manage library and watch status, toggle episode notifications, and pick an online or offline stream to launch playback.

## Sub-features

- `details-movie` displays hero metadata, genres, synopsis, credits, cast, details table, primary `"Play"` / `"Resume · <N>m left"` / `"Play Again"` button, and `"More Options"` overflow menu (`"Add to Library"`, `"Mark as Watched"`, `"Choose Stream"`, `"Share"`).
- `details-series-episodes` lists seasons and episodes with `"Season N"` menu, episode search (`"Search episodes (title, S01E02, date)…"`), per-episode watch toggles (`episode-watch-toggle-<id>`), `"Season Watched Options"`, and `"Episode Notifications"` toggle.
- `stream-picker-browse` opens `StreamPickerSheet` with stream count, add-on filter (`"All Add-ons (N)"`, `"TorBox (N)"`), watched toggle pill (visible `"Mark Watched"` / `"Watched"`, AX label `"Mark as Watched"` / `"Mark as Unwatched"`), refresh button (`"Refresh Streams"`), and quality/provider badges.
- `stream-picker-handoff` starts landscape `PlayerView` when a user taps a stream row and triggers offline downloads via the per-row `"Download Video"` button.

## How to get to it (user POV)

- Tap any movie or series poster/row from `"Board"`, `"Search"`, `"Discover"`, `"Library"`, `"Calendar"`, or `"Continue Watching"` context menu (`"Details"`).
- From `DetailView`, tap the primary play button (`"Play"` / `"Play S01E01"`), tap an episode row, or open `"More Options"` -> `"Choose Stream"` to open `StreamPickerSheet`.

## Driving it with agent-device

Preconditions:

- `control-lumenfin-ios doctor --run-id <run-id>` reports `ok: true`.
- App is launched with the local fixture add-on installed (`--verify-addon "<manifest_url>"`).

- **Open Movie Details.** Search `"Fixture"` in `role=search`, inspect `snapshot -i`, and open `"Fixture MKV Test"`. Run `"$AD" find "Fixture MKV Test" click`, `"$AD" wait text "Director: Ada Lovelace"`, and `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/details-movie.png" --pixel-density 3`. Metadata displays `"Fixture MKV Test"`, year `"2026"`, `"IMDb"` `"9.1"`, genres `"Action"` / `"Sci-Fi"`, `"Director: Ada Lovelace"`, `"Writer: Grace Hopper"`, and primary button `"Play"` (or `"Play Again"` / `"Resume · <N>m left"`).
- **Toggle Library from Details.** Open `"More Options"` (`popupbutton` with inner button) and save to Library. Run `"$AD" find 'label="More Options"' click`, `"$AD" wait text "Add to Library"`, `"$AD" press 'label="Add to Library"' --settle`. Reopen `"$AD" find 'label="More Options"' click` and confirm `"Remove from Library"` appears, then dismiss the menu (`"$AD" press 100 100 --settle`).
- **Open Stream Picker and launch playback.** Tap `"Play"` (or `"More Options"` -> `"Choose Stream"` if progress already exists). Run `"$AD" press 'label="Play"' --settle`, `"$AD" wait text "1080p"`, `"$AD" snapshot -i`, and `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/stream-picker.png" --pixel-density 3`. Confirm `"TorBox · 1080p Fixture"`, `"Download Video"`, `"Refresh Streams"`, and `"Mark as Watched"` appear. Launch playback via `"$AD" find "TorBox · 1080p Fixture" click`, `"$AD" wait 'label="Close Player"'`, then close back to portrait with `"$AD" find 'label="Close Player"' click` and `"$AD" wait 'label="More Options"'`. Return to the parent tab with `"$AD" back --settle`.
- **Open Series Details and toggle Episode Notifications.** Open `"Fixture Series Test"` (from Search or Discover -> `"Series"` -> `"Fixture Series"`). Run `"$AD" wait text "Episodes"`, `"$AD" scroll down --settle`, and `"$AD" snapshot -i`. Confirm `"Pilot Signal"`, `"Today Broadcast"`, and `"Upcoming Horizon"` load. Tap `"Episode Notifications"` (`"$AD" press 'label="Episode Notifications"' --settle`), accept any iOS permission prompt (`"$AD" alert accept 2>/dev/null || true`), and verify `"Episode Notifications On"` appears (and the series is auto-added to Library).
- **Search and mark an episode watched.** Filter episodes with `"$AD" fill 'role=text-field' "Today" --settle` and confirm `"Today Broadcast"` remains visible (with badge switching to `"S01E02"`). Tap `"$AD" press 'role=button label="Mark S01E02 as Watched"' --settle` (or `id="episode-watch-toggle-lumenfix:series-1:1:2"`), verify `"Watched"` appears, capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/details-series.png" --pixel-density 3`, and clear the filter via `"$AD" press 'label="Clear episode search"' --settle`. Dismiss the keyboard with `"$AD" scroll down --settle` before tapping episode rows below.
- **Proof.** Run `.agents/skills/verify-ios/scripts/control-lumenfin-ios requests --run-id <run-id> > ".audit/verify-ios-evidence/<run-id>/details-stream-requests.json"` and confirm HTTP `200` for `/meta/movie/lumenfix:movie-1.json`, `/stream/movie/lumenfix:movie-1.json`, and `/meta/series/lumenfix:series-1.json`.

## Gotchas

- Once a title has saved in-progress playback and a cached `lastStream`, the primary hero button changes to `"Resume"` and jumps straight to the player instead of opening `StreamPickerSheet`; use `"More Options"` -> `"Choose Stream"` whenever you specifically need the picker sheet.
- Episode search filters across all seasons, hides the Season picker/posters rail, and formats episode codes as `S01E02` (changing the watch button label from `"Mark E02 as Watched"` to `"Mark S01E02 as Watched"`). Clearing search leaves the keyboard open; scroll down before tapping rows beneath it.
- First-time toggle of `"Episode Notifications"` requests iOS notification permission (`"“Lumenfin” Would Like to Send You Notifications"`, dismissible via `"$AD" alert accept`) and automatically adds the series to Library.
- Cast actor portraits, season posters, and episode ratings/runtimes depend on external **TVMaze** (`api.tvmaze.com`, for `tt…` IMDb IDs) and **IMDb Suggestion API** (`v3.sg.media-imdb.com/suggestion`) enrichment (`DetailsEnrichmentService`); local `lumenfix:` fixture verification proves layout, metadata, episodes, and stream picking offline without external enrichment.
- Because `StreamPickerSheet` does not dismiss itself before `store.startPlayback(...)`, closing `PlayerView` can return to `StreamPickerSheet` over `DetailView` (dismiss with `"$AD" press 'role=button label="Close"' --settle` or `"$AD" back --settle`).
- The tab bar is hidden inside `DetailView`; use `"$AD" back --settle` to return to the parent tab.
- Inside full-screen landscape `PlayerView`, SwiftUI keeps underlying `DetailView` containers in the AX tree, so `agent-device press 'label="Close Player"'` reports occlusion; use `"$AD" find 'label="Close Player"' click` instead.
