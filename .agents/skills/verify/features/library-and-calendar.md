# Save to Library and track Calendar

Library and Calendar let a user save movies and series for quick access, toggle watched state, review partially watched items in Continue Watching, browse current-month release dates for saved series, and export a valid `.ics` schedule file.

## Sub-features

- `library-toggle` adds and removes a title from Library from Details and persists it to `profile.json`.
- `library-watched-toggle` toggles watched status from Details and persists the history record.
- `library-view` displays saved titles on the Library page (`3`) with type filters and sort chips.
- `calendar-episodes` displays saved series episodes on the Calendar page (`4`) for the current month.
- `calendar-export-ics` writes `lumenfin-calendar.ics` into the isolated downloads directory.

## How to get to it (user POV)

- On Details, click the Library icon half or Watched eye icon half of the bottom-left joined pill (or click the Library circle button on the Board Spotlight hero).
- Press `3` to open Library (or click the Library icon in the top pill bar / left rail).
- Press `4` to open Calendar (or click the Calendar icon in the top pill bar / left rail).
- Open the top-right profile menu and choose `Continue Watching` (or click `See All` on the Board Continue Watching shelf, which renders 16:9 episode preview cards with a hover-revealed top-left dismiss `X`).

## Driving it with control-lumenfin

Preconditions:

- `control-lumenfin doctor --run-id <run-id>` reports `healthy: true` at `1280x820`, `100%` scale, `Minimalistic` nav.
- `Lumenfin Fixture` is installed (its `Lumenfin Fixture Show` series `lfx-calendar-show` uses the `lfx-` prefix so online Cinemeta cannot shadow its today/tomorrow episode dates).

- **Open Lumenfin Fixture Show Details.** Search `lumenfin fixture show` and open the series poster under `Verify Series - Series`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 0`
  - `.agents/skills/verify/scripts/control-lumenfin type --run-id <run-id> --enter --wait 0.5 "lumenfin fixture show"`
  - `.agents/skills/verify/scripts/control-lumenfin wait-request --run-id <run-id> --path-contains "/stremio/fixture/catalog/series/verify-series/search=lumenfin%20fixture%20show.json" --status 200`
  - `sleep 1.2`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> library/search-series.png`
  - Inspect `library/search-series.png` and click the `Lumenfin Fixture Show` poster (`(115, 700)` online with Cinemeta's two empty shelves above `Verify Movies - Movie`; `(115, 420)` offline), wait for `/stremio/fixture/meta/series/lfx-calendar-show.json` status `200`, then capture `library/series-details.png`.
- **Save series to Library and toggle Watched.** Locate the Library and Watched icon buttons in the bottom-left action bar of `library/series-details.png` (`(58, 770)` / `(109, 770)` when `Trailer` is absent, which is the case for `Lumenfin Fixture Show`; `(173, 770)` / `(220, 770)` when `Trailer` is present and no `Resume` button is shown):
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.5 58 770`
  - `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'any(m.get("id") == "lfx-calendar-show" for m in data.get("library", []))'`
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.5 109 770`
  - `.agents/skills/verify/scripts/control-lumenfin wait-profile --run-id <run-id> --expr 'any(e.get("meta", {}).get("id") == "lfx-calendar-show" and e.get("watched") for e in data.get("history", []))'`
  - Confirm `Lumenfin Fixture Show` is listed in `control-lumenfin profile --run-id <run-id>`.
- **Confirm in Library page.** Press `Escape` to leave Details and Search, press `3`, and capture `library/library-page.png`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 Escape`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 Escape`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.4 Escape`
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 0.5 3`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> library/library-page.png`
  - `Lumenfin Fixture Show` appears as a poster card in the Library grid with its watched badge.
- **Open Calendar and inspect episodes.** Press `4` and wait `1.0` s for schedule refresh, then capture `library/calendar-populated.png`:
  - `.agents/skills/verify/scripts/control-lumenfin key --run-id <run-id> --wait 1.0 4`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> library/calendar-populated.png`
  - Today's calendar cell shows an episode count pill, mini poster, and status dot, and the right-hand detail panel lists `Pilot` instead of `No series in your Library`.
- **Export `.ics` schedule and verify side effect.** Click `Export .ics` at `(788, 102)` and check the isolated downloads directory reported by `control-lumenfin info --run-id <run-id>`:
  - `.agents/skills/verify/scripts/control-lumenfin click --run-id <run-id> --wait 0.6 788 102`
  - `.agents/skills/verify/scripts/control-lumenfin screenshot --run-id <run-id> library/calendar-exported.png`
  - Verify `<downloads_dir>/lumenfin-calendar.ics` exists, begins with `BEGIN:VCALENDAR`, and contains `SUMMARY:` for `Lumenfin Fixture Show`, and copy it into `.audit/verify-evidence/<run-id>/library/lumenfin-calendar.ics` before cleanup.

## Gotchas

- Online `Cinemeta` sits ahead of `Lumenfin Fixture` in `addons` and owns `tt*` metadata, so saving `Breaking Bad` (`tt0903747`) while online loads real 2008-2013 episode dates and leaves Calendar empty. Use `Lumenfin Fixture Show` (`lfx-calendar-show`) for deterministic Calendar and `.ics` verification both online and offline.
- The horizontal position of the Library and Watched icon buttons on Details shifts left when `Trailer` is absent (`Lumenfin Fixture Show` has no trailer) and shifts right when `Trailer` or a `Resume` pill is visible. Always inspect `library/series-details.png` before clicking those icon buttons.
- `Add local files` on Library opens the native XDG portal file picker, which is not scripted by `control-lumenfin`; report that entry point as skipped if a run requires local file import.
- Calendar `.ics` export writes into `XDG_DOWNLOAD_DIR` (isolated by `launch` to `/tmp/lumenfin-verify-<run-id>/downloads`). Copy the exported `.ics` into the evidence directory before running `cleanup`, because `cleanup` deletes the scratch directory.
