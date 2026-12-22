# Library, Downloads, and Calendar

Library, Downloads, and Calendar let a user manage saved movies and series, review or clear Continue Watching progress, download videos and subtitles for offline playback, and track recently aired and upcoming episodes on a Monday-first monthly calendar.

## Sub-features

- `library-saved` displays saved titles in `"Saved (N)"` with type filter (button labeled with active filter, default `"All"`) and sort (button labeled with active sort, default `"Last Watched"`) menus plus poster context menus (`"Mark Watched"`, `"Remove from Library"`).
- `library-continue-watching` displays in-progress entries in `"Continue Watching (N)"` with direct resume, per-item removal, and toolbar `"Clear All"` confirmation (`"Clear Watch History?"`).
- `library-downloads` displays active and completed downloads in `"Downloads (N)"` with search (`"Search downloads"`), filter chips (`"All, (N)"`, `"In Progress, (N)"`, `"Downloaded, (N)"`), `"Play Offline"`, `"Cancel"` / `"Retry"` / `"Delete"`, and `"Clear"` menu.
- `calendar-schedule` displays a Monday-first monthly calendar (using local device date for today/upcoming/recent) on the `"Calendar"` tab populated by series saved in Library, with `"Previous month"` / `"Next month"` / `"Today"` / `"Refresh"` controls, selected-day episode rows, and 14-day `"UPCOMING"` / `"RECENTLY AIRED"` sections.

## How to get to it (user POV)

- Tap the `"Library"` tab and switch among the `"Saved (N)"`, `"Continue Watching (N)"`, and `"Downloads (N)"` segments.
- Start a download from `StreamPickerSheet` (`"Download Video"`), `PlayerView` top bar (`"Download Video"`), `PlayerSettingsSheet` (`"Download Video"` / `"Download Subtitles"`), or `PlayerTracksSheet` (`"Download Subtitles"`).
- Tap the `"Calendar"` tab after adding at least one series to Library.

## Driving it with agent-device

Preconditions:

- `control-lumenfin-ios doctor --run-id <run-id>` reports `ok: true`.
- App is launched with the local fixture add-on installed (`--verify-addon "<manifest_url>"`).

- **Seed Library with a fixture series and download a video.** Save `"Fixture Series Test"` to Library (from Details `"More Options"` -> `"Add to Library"`, or via `"Episode Notifications"`). To seed a video download, open `"Fixture MKV Test"` (or an episode) in `PlayerView` and tap `"Download Video"` in the top bar (`"$AD" find 'label="Download Video"' click`), then close the player (`"$AD" find 'label="Close Player"' click`).
- **Verify Library Saved segment.** Switch to `"Library"` (`"$AD" press 'label="Library"' --settle`, `"$AD" wait text "Fixture Series Test"`, `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/library-saved.png" --pixel-density 3`). Test the type menu via its active label (`"$AD" press 'role=popupbutton label="All"' --settle`, `"$AD" press 'label="Series"' --settle`, confirm `"Fixture Series Test"` stays visible, reset to `"All"`) and the sort menu (`"$AD" press 'role=popupbutton label="Last Watched"' --settle`, `"$AD" press 'label="Name"' --settle`).
- **Verify Downloads segment and offline playback.** Tap the `"Downloads"` segment (`"$AD" find "Downloads (" click`), `"$AD" wait 'label="Play Offline"'`, and capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/library-downloads.png" --pixel-density 3`. Filter via `"$AD" fill 'role=text-field' "Fixture" --settle` then `"$AD" press 'label="Clear search"' --settle`. Tap `"$AD" press 'role=button label="Play Offline"' --settle`, `"$AD" wait 'label="Close Player"'` (confirming `"Offline"` label in landscape `PlayerView`), then close back to Downloads (`"$AD" find 'label="Close Player"' click`).
- **Verify Continue Watching segment.** Tap `"Continue Watching"` (`"$AD" find "Continue Watching (" click`) and `"$AD" snapshot -i`. Confirm played items appear (or `"Nothing in Progress"` if no progress was saved). If `"Clear All"` is shown, tap `"$AD" press 'role=button label="Clear All"' --settle`, verify `"Clear Watch History?"` appears, then dismiss the popover (`"$AD" press 100 300 --settle`).
- **Verify Calendar with deterministic episodes.** Switch to `"Calendar"` (`"$AD" press 'label="Calendar"' --settle`, `"$AD" wait text "Today Broadcast"`, `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/calendar-schedule.png" --pixel-density 3`). Scroll down (`"$AD" scroll down --settle`) to verify `"UPCOMING"` (`"Upcoming Horizon"`, local today + 2d) and `"RECENTLY AIRED"` (`"Pilot Signal"`, local today - 2d), scroll back up, then tap `"$AD" press 'label="Next month"' --settle` and `"$AD" press 'label="Today"' --settle` to confirm returning to today's schedule.
- **Clean up mutated download state (optional before next recipe).** Return to `"Library"` -> `"$AD" find "Downloads (" click`, open `"$AD" press 'label="Clear"' --settle` -> `"$AD" press 'label="Clear All Downloads"' --settle` -> confirm `"$AD" press 'role=button label="Clear All Downloads"' --settle` -> `"$AD" wait text "No Downloads"`.
- **Proof.** Run `.agents/skills/verify-ios/scripts/control-lumenfin-ios requests --run-id <run-id> > ".audit/verify-ios-evidence/<run-id>/library-calendar-requests.json"` and confirm HTTP `200` for `/meta/series/lumenfix:series-1.json` and `/clip.mp4` (or `/clip.mkv`).

## Gotchas

- `"Calendar"` shows `"No Series in Library"` (with `"Discover Series"`) until at least one `series`, `anime`, or non-movie item with `videos` is added to Library; adding only movies keeps Calendar empty.
- `CalendarYMD.today()` uses the simulator's **local** timezone (`Calendar.current`), while only month-grid length and Monday-first blanks use `utcGregorian`. `fixture-server-ios.py` generates episode dates relative to local today (`-2d`, `0d`, `+2d`) so `"Today Broadcast"` lands on today's selected cell.
- Library Saved filter/sort menu buttons expose their current selection as their label (`"All"`, `"Last Watched"`), not `"Media type"` or `"Sort by"`.
- On iOS 27 Simulator, toolbar `confirmationDialog` popovers (`"Clear Watch History?"`) dismiss by tapping `"dismiss popup"` or outside the popover rather than a `"Cancel"` button.
- `"Play Offline"` is suppressed if a downloaded video's local file was deleted (`"Missing file"` badge) and is never shown for subtitle-only downloads.
- `"Clear All"` on the `"Continue Watching"` segment remains visible whenever completed watch history exists even if the active Continue Watching list says `"Nothing in Progress"`.
