# Save to Library and track Calendar

Library and Calendar let a user save movies and series for quick access, toggle watched state, review partially watched items in Continue Watching, and browse current-month release dates for saved series.

## Sub-features

- `library-toggle` adds and removes a title from Library from Details and persists it to `profile.json`.
- `library-watched-toggle` toggles watched status from Details and persists the history record.
- `library-view` displays saved titles on the Library page (`3`) with type filters and sort chips.
- `calendar-episodes` displays saved series episodes on the Calendar page (`4`) with month navigation (`Today`, previous/next month) and 14-day `UPCOMING` / `RECENTLY AIRED` panels.

## How to get to it (user POV)

- On Details or the Discover preview panel, click the Library icon half or Watched eye icon half of the joined pill (or click the Library circle button on the Board Spotlight hero, or hover-dismiss a card on Library to remove it).
- Press `3` to open Library (or click the Library icon in the top pill bar / left rail).
- Press `4` to open Calendar (or click the Calendar icon in the top pill bar / left rail).
- Open the top-right profile menu and choose `Continue Watching` (or click `See All` on the Board Continue Watching shelf).

## Driving it with control-lumenfin

Preconditions:

- `control-lumenfin doctor --run-id <run-id>` reports `healthy: true` at `1280x820`, `100%` scale, `Minimalistic` nav.
- `Lumenfin Fixture` is installed (its `Breaking Bad` series `tt0903747` has episodes dated today and tomorrow so Calendar always has current-month entries).

- **Open Breaking Bad Details.** Open Search, type `breaking bad` (without Enter) so `Breaking Bad (series)` appears first in the live suggestions dropdown both online and offline, then select it with `Down` and `Return`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 0`
  - `.agents/skills/verify/scripts/control-lumenfin type --run-id <run-id> --wait 0.6 "breaking bad"`
  - `.agents/skills/verify/scripts/control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/catalog/series/verify-series/search=breaking%20bad.json" --status 200`
  - `sleep 0.5`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> library/search-suggestions.png`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.3 Down`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 1.0 Return`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> library/series-details.png`
- **Save series to Library and toggle Watched.** Inspect `library/series-details.png` for the bottom-left joined pill: `(173, 770)` / `(220, 770)` when `Trailer` is present (online Cinemeta metadata) or `(58, 770)` / `(105, 770)` when `Trailer` is absent (offline fixture metadata). Click Library, then Watched:
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.5 173 770`
  - `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'any(m.get("id") == "tt0903747" for m in data.get("library", []))'`
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.5 220 770`
  - `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'any(e.get("meta", {}).get("id") == "tt0903747" and e.get("watched") for e in data.get("history", []))'`
  - Confirm `Breaking Bad` is listed in `control-lumenfin profile --run-id <run-id>`.
- **Confirm in Library page.** Press `Escape` until back on a top-level view, press `3`, and capture `library/library-page.png`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 Escape`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 Escape`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.5 3`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> library/library-page.png`
  - `Breaking Bad` appears as a poster card in the Library grid with its watched checkmark badge.
- **Open Calendar and inspect schedule.** Press `4` and wait `1.2` s for schedule refresh, capture `library/calendar-populated.png`, and click `Refresh` at `(800, 102)`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 1.2 4`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> library/calendar-populated.png`
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.6 800 102`
  - Offline (fixture metadata): today's day cell shows a count badge, mini poster, and status dot, and the right-hand side panel lists the `Pilot` episode card instead of `No series in your Library`. Online (when Cinemeta precedes `Lumenfin Fixture`): Calendar refreshes with `Updated calendar for 1 show.` using Cinemeta's 2008 air dates (`0 episodes this month` / `No episodes on this date` in the right-hand side panel).

## Gotchas

- The horizontal position of the Library and Watched icon buttons on Details shifts left when `Trailer` is absent (fixture `Breaking Bad` has no trailer, while online Cinemeta metadata may include one) and shifts right when a `Resume` pill is visible. Always inspect `library/series-details.png` before clicking those icon buttons.
- When online `Cinemeta` is installed before `Lumenfin Fixture`, `Breaking Bad` (`tt0903747`) resolves Cinemeta's real 2008 episode air dates rather than the fixture's today/tomorrow dates, so Calendar shows `Updated calendar for 1 show.` with `0 episodes this month` unless tested offline.
- When online `Cinemeta` is installed, full Search results for `breaking bad` place `Popular - Movie` above `Popular - Series`; selecting `Breaking Bad (series)` from the live suggestions dropdown avoids scrolling.
- Clicking the Watched icon on series Details while episodes are still loading is a silent no-op; wait for metadata/episodes to appear before clicking.
- On offline fixture runs, `fixture-server.py` dates `Breaking Bad` `Pilot` to local `date.today()`, while series Watched toggling compares against UTC date (`chrono::Utc::now().date_naive()`). In UTC+ timezones after local midnight (when local date is ahead of UTC date), `released_episodes()` can be empty and clicking Watched on fixture `Breaking Bad` becomes a silent no-op.
- `Add local files` on Library opens the native XDG portal file picker, which is not scripted by `control-lumenfin`; report that entry point as skipped if a run requires local file import.
