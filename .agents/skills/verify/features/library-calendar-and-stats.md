# Library, calendar, watch stats, and downloads

Library organizes saved titles into built-in and custom lists plus derived Watched and Rated views, Calendar tracks air dates for followed or in-progress series, Watch Stats aggregates watch time and rewatches, and Downloads manages saved video and subtitle files.

## Sub-features

- `library-builtin-lists` manages **Watch Later** (`watch_later`), **Following** (`following`), and **Favorites** (`favorites`) with type dropdown and sort chips.
- `library-custom-lists-crud` creates, renames, populates, and deletes custom lists (`custom_lists` and `list_items` in `profile.json`).
- `library-derived-watched` shows movies and fully watched series derived directly from `history` with a toolbar button to **Watch Stats**.
- `library-ratings` stores a 1 to 5 star rating per movie or series (`ratings` in `profile.json`), prompts after a finished movie or last listed episode, shows the rating on Details and poster cards, and lists rated titles in the **Rated** tab (**Highest Rated**, **Last Rated**, **Name**, **Name Z–A**).
- `library-continue-watching` lists all unwatched in-progress entries, resumes on left-click, and removes entries via hover buttons or right-click context menu (`--button 3`).
- `library-watch-stats` displays **All time**, **This month**, **This year**, **Movies completed**, **Episodes watched**, **Time by type**, **Top genres**, and sortable watch history (**Most Rewatched** / **Most Time Watched**).
- `calendar-episodes-and-nav` displays air dates for series in **Following** or in-progress `history`, supports month navigation (`Prev`, `Next`, `Today`, `Refresh`), and opens episode Details on click.
- `downloads-manager` initiates HTTP video or subtitle downloads from the Player **More Options** popup, saves files under `$XDG_DOWNLOAD_DIR/Lumenfin`, and supports **All** / **In Progress** / **Completed** filtering, search, play, retry, delete, and remove.
- `release-and-episode-alerts` toggles digital movie release alerts (`release_notifications`) and series episode alerts (`episode_notifications`) from Details.

## How to get to it (user POV)

- Press `3` or click **Library** to open the Watchlist view (`Watch Later`, `Following`, `Favorites`, `Watched`, `Rated`, custom lists, and conditional `Local Files`).
- Press `4` or click **Calendar** (or click **Calendar** in the **Following** toolbar) to open Calendar.
- Open the top-right Profile Menu (`float-profile-btn` / `std-profile-btn`) and select **Continue Watching**, **Watch Stats**, or **Downloads**.
- Click **See All** on the Board Continue Watching strip to open **Continue Watching**, or click **Watch Stats** in the Library **Watched** toolbar to open **Watch Stats**.
- Open Details to toggle **Watch Later**, **Follow** (series), **Save to Lists** (Favorites and custom lists), **Release Notifications** (movies), or **Episode Notifications** (series, inside the More Actions menu).
- On a movie or series Details page, click the star button in the hero bar. The **Rate** modal also opens by itself when you finish (playback ends or you stop it) an unrated movie or the last listed episode of a series.
- During active HTTP playback, open the player **More Options** popup and choose **Download Video** or **Download Subtitles**.

## Driving it with control-lumenfin

Preconditions:

- Run `.agents/skills/verify/scripts/control-lumenfin launch --run-id <run-id>` and confirm `doctor` passes.
- For Calendar proof, `Breaking Bad` (`tt0903747`) must be in **Following** (or have an unwatched episode in `history`); the fixture serves `S01E01` airing today and `S01E02` airing tomorrow.
- For **Watched** and **Watch Stats** proof, complete at least one movie or mark a title watched first.

- **Follow a series and verify v2 list storage.** Open `Breaking Bad` (`tt0903747`) Details and click the **Follow** icon button in the hero bar. Confirm storage with `control-lumenfin wait-profile --run-id <run-id> --check series-saved` and confirm `list_items` holds `following|series:tt0903747` via `control-lumenfin wait-profile --run-id <run-id> --expr 'any(v.get("list_id") == "following" and v.get("meta_id") == "tt0903747" and not v.get("removed", False) for v in data.get("list_items", {}).values())'`.
- **Verify Calendar shows today and tomorrow episodes.** Press `control-lumenfin key --run-id <run-id> --wait 0.8 4`. Confirm `/stremio/fixture/meta/series/tt0903747.json` returns `200`, capture `calendar.png`, and verify `Breaking Bad` S01E01 (`Pilot`) appears on today's cell and S01E02 (`Cat's in the Bag...`) appears in **UPCOMING (NEXT 14 DAYS)**. Click an episode card to confirm it navigates to `Breaking Bad` Details.
- **Create and delete a custom list.** Press `control-lumenfin key --run-id <run-id> --wait 0.4 3`, capture `library.png`, click **New List**, type `"Sci-Fi Picks"` with `control-lumenfin type --run-id <run-id> --enter --wait 0.4 "Sci-Fi Picks"`, and confirm with `control-lumenfin wait-profile --run-id <run-id> --expr 'any(c.get("name") == "Sci-Fi Picks" and not c.get("removed", False) for c in data.get("custom_lists", []))'`. Click **Delete** and confirm deletion (`removed: true` tombstone in `custom_lists`).
- **Verify derived Watched tab and Watch Stats.** After completing `The Matrix` (`tt0133093`) in Playback (or marking it watched via Details More Actions), press `3`, click the **Watched** tab, capture `library-watched.png` showing `The Matrix` (with no dismiss `X`), then click **Watch Stats** and capture `watch-stats.png` confirming `Movies completed` is at least `1` and `Top genres` lists `Action` / `Sci-Fi`.
- **Rate a title from Details.** Open `The Matrix` (`tt0133093`) Details, click the star button, capture `rate-modal.png`, and press `4`. Confirm with `control-lumenfin wait-profile --run-id <run-id> --expr 'data.get("ratings", {}).get("movie:tt0133093", {}).get("stars") == 4'`. Capture Details (`4/5` beside the IMDb badge), then press `3`, click **Rated**, and capture `library-rated.png` with the star badge on the poster. Reopen the modal and click **Remove rating**; the entry stays with `stars: null` so the removal can sync.
- **Rating prompt after playback.** With `The Matrix` unrated, play the 8-second clip until playback ends by itself (`q` before the end leaves it unwatched, so nothing prompts). Capture the modal reading `You finished The Matrix. How was it?` and click **Not now**. No `ratings` entry is written.
- **Watchlist right-click remove.** On a Library list tab other than **Watched** or **Rated**, right-click a poster with `--button 3`, capture the menu, and click the remove item (**Remove from Watch Later**, **Unfollow**, and so on). Confirm the matching `list_items` entry has `removed: true`. Posters have no hover or corner remove button.
- **Continue Watching right-click dismiss.** With an unwatched in-progress history entry present on Board (`1`), capture `board-cw.png`, right-click the card with `control-lumenfin click --run-id <run-id> --button 3 --wait 0.4 <x> <y>`, capture `cw-menu.png`, and click **Remove from Continue Watching**. Confirm the entry is removed from `history` in `control-lumenfin profile --run-id <run-id>`.
- **Movie release notification toggle.** Open an unwatched movie (`Interstellar`, `tt0816692`) Details and click the **Release Notifications** bell icon. Confirm `movie:tt0816692` appears in `release_notifications` via `control-lumenfin wait-profile --run-id <run-id> --expr '"movie:tt0816692" in data.get("release_notifications", [])'` and that the movie was auto-added to `watch_later`.
- **Download video and verify disk file.** During playback of `The Matrix` (`/clip.mp4`), open Player **More Options** and click **Download Video**. Open Profile Menu then **Downloads**, capture `downloads.png`, and confirm `downloads_count >= 1` in `control-lumenfin profile --run-id <run-id>` plus a saved file inside `downloads_dir` (from `control-lumenfin info --run-id <run-id>`).

## Gotchas

- **Ratings sync per profile:** with a Cloud Sync account, rating or removing a rating pushes immediately and the newest `rated_at_ms` wins. A removed rating stays in `profile.json` as `stars: null`. A profile without `ratings_backfilled: true` in `sync_account` pulls from cursor 0 once.
- **Rating prompt timing:** it needs a playback completed in this session. Manual **Mark as Watched** outside playback, switching to another episode, and an already rated title do not prompt. A listed unaired episode after the one watched means the series is not finished.
- **Calendar excludes Watch Later and Favorites:** Calendar populates only from **Following** and unwatched episodic `history` entries. Saving a series to **Watch Later** alone will leave Calendar empty.
- **Watch Later auto-transitions:** starting or marking a `Watch Later` series automatically moves it to `Following`; completing or marking a `Watch Later` movie watched removes it from `Watch Later`.
- **Derived Watched series rule:** a series appears under **Watched** only when `meta.videos` is non-empty, no episode is in progress, and every released episode (`released <= today` UTC) is watched. Because the fixture sets `S01E02` to tomorrow, watching `S01E01` alone completes all released episodes for `Breaking Bad`.
- **Local Files tab is conditional:** the **Local Files** tab renders only when `local_files` is non-empty. Local files cannot be added to Watch Later, Following, Favorites, or custom lists.
- **Downloads are app-global, not per-profile:** `downloads` lives at the root of `Data`, so switching user profiles preserves the Downloads list. `file://` streams cannot be downloaded.
- **Release notification add-on preference:** if any installed stream add-on is detected as AIOStreams, release checks query only AIOStreams add-ons and ignore other stream add-ons.
- **Desktop OS notifications require `notify-send`:** episode and release alerts always display an in-app toast; system notifications invoke `notify-send --app-name=Lumenfin` if available on the host.
- **Legacy `library` array is empty in v2:** current builds store lists in `list_items`, `custom_lists`, and `saved_metas`. Use `control-lumenfin profile` or `--expr` against `list_items` rather than assuming `data["library"]` is populated.
