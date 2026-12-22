# Add-ons, Profiles, and Settings

Add-ons, Profiles, and Settings let a user install, inspect, and remove Stremio add-ons, create/switch/PIN-lock local profiles, change themes and interface language, configure player and subtitle defaults, search settings, and manage Lumenfin Cloud Sync accounts.

## Sub-features

- `settings-search` filters Settings sections via `"Search settings"` and shows empty-search feedback when nothing matches.
- `settings-addons` installs a Stremio add-on by manifest URL (`"https://.../manifest.json"` + `"Install"`), browses `"Installed"` / `"Official"` / `"Community"` segments, inspects `AddonDetailSheet`, and removes non-core add-ons.
- `settings-profiles-and-pin` creates (`"New"` -> `CreateProfileSheet`), switches (`"Switch"`), edits (`"Edit <name>"`), clones add-ons (`"Clone Add-ons"`), sets/locks/unlocks a 4-digit PIN (`"Set PIN"` -> `"Lock Now"` -> `PinLockGateOverlay`), and deletes extra profiles.
- `settings-interface-and-player` switches theme chips (`"Monochrome"`, `"Blueberry"`, `"Night"`, `"Ocean"`, `"Lime"`, `"Vulcano"`, `"Paper"`), changes `"Interface Language"` (6 locales), toggles `"Blur unwatched episode images"`, and persists `"Preferred Player"`, `"HDR Output Mode"`, `"Video Aspect"`, `"Seek Interval"`, and `"Subtitles"` defaults.
- `settings-account-history-about` signs in/creates a Lumenfin Cloud Sync account (`"Account"` section), triggers `"Sync Now"`, manages `"Active Sessions"`, exports JSON (`"Export Account Data (JSON)"`), clears watch history (`"Watch History"` -> `"Clear Watch History"`), and copies diagnostics (`"Help & About"` -> `"Copy Diagnostic Info"`).

## How to get to it (user POV)

- Tap the `"Settings"` tab (`gearshape`).
- Tap the active profile avatar (`"<name> profile menu"`) in the Board navigation bar and choose `"Add-ons & Settings"` (or `"Switch Profile"` / `"Lock Profile"` directly from the menu).
- Tap `"Browse Add-ons"` from an empty Board, `"Open Add-ons"` from Search with no searchable add-ons, `"Manage Add-ons"` from an empty `StreamPickerSheet`, or `"Cloud Sync Settings"` from an empty Library.

## Driving it with agent-device

Preconditions:

- `control-lumenfin-ios doctor --run-id <run-id>` reports `ok: true`.
- App is launched cleanly on Settings (without pre-installing the fixture add-on if proving manual install): `"$AD" open com.juanix.lumenfin --relaunch --launch-args --verify-tab --launch-args settings`.

- **Reveal Settings Search and test positive/empty queries.** iOS hides `.searchable` above the `Form` top until pulled down. Run `"$AD" scroll up --settle`, `"$AD" fill 'role=search' "Preferred" --settle`, and `"$AD" wait text "KSPlayer"` (confirms `"Player"` section matches single-word keyword `"Preferred"`). Clear and verify empty state: `"$AD" press 'label="Clear text"' --settle`, `"$AD" fill 'role=search' "zzznomatch" --settle`, `"$AD" wait text "No Results"`.
- **Install add-on manually via Settings and inspect details.** Filter deterministically to Add-ons: `"$AD" press 'label="Clear text"' --settle`, `"$AD" fill 'role=search' "Add-ons" --settle`, `"$AD" wait text "Install Add-on"`, `"$AD" snapshot -i`. Fill the manifest text field (`"$AD" fill "@eN" "<manifest_url>" --settle`), tap `"$AD" press 'role=button label="Install"' --settle`, and `"$AD" wait text "2 installed"`. Scroll slightly (`"$AD" scroll down --settle`) so the keyboard does not cover the installed list, tap the `"Lumenfin iOS Fixture, v1.1.0, ..."` row `@eN` ref to open `"Add-on Details"`, verify `"Manifest URL"`, `"Supported Types"`, and `"Resources"`, capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/settings-addon-detail.png" --pixel-density 3`, then tap `"$AD" press 'role=button label="Done"' --settle`.
- **Verify Theme switching.** Filter to `"Interface"`: `"$AD" press 'label="Clear text"' --settle`, `"$AD" fill 'role=search' "Interface" --settle`, `"$AD" wait text "Ocean"`, capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/settings-interface-before.png" --pixel-density 3`. Tap `"$AD" press 'role=button label="Ocean"' --settle`, capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/settings-interface-ocean.png" --pixel-density 3`, and verify `"Ocean"` has `[selected]`. Reset back to `"$AD" press 'role=button label="Monochrome"' --settle`.
- **Create, switch, and delete a test profile.** Filter to `"Profiles"`: `"$AD" press 'label="Clear text"' --settle`, `"$AD" fill 'role=search' "Profiles" --settle`, tap `"$AD" press 'role=button label="New"' --settle`, fill `"$AD" fill 'role=text-field' "Verify Kids" --settle`, tap `"$AD" press 'role=button label="Create Profile"' --settle`, and `"$AD" wait text "Verify Kids"`. Capture `"$AD" screenshot ".audit/verify-ios-evidence/<run-id>/settings-profiles.png" --pixel-density 3`. Tap `"$AD" press 'role=button label="Switch"' --settle` to switch to `"Verify Kids"`, tap `'role=button label="Switch"'` again to switch back to `"Main Profile"`, then delete via `"$AD" press 'role=button label="Delete Verify Kids"' --settle`, `"$AD" wait text "Delete Profile"`, `"$AD" press 'role=button label="Delete Profile"' --settle`, and `"$AD" wait absent 'text="Verify Kids"'`.
- **Confirm persistence across relaunch.** Relaunch (`"$AD" open com.juanix.lumenfin --relaunch --launch-args --verify-tab --launch-args settings`), reveal search (`"$AD" scroll up --settle`), filter `"Add-ons"` (`"$AD" fill 'role=search' "Add-ons" --settle`), and `"$AD" wait text "2 installed"` to confirm `"Lumenfin iOS Fixture"` survived relaunch.
- **Proof.** Run `.agents/skills/verify-ios/scripts/control-lumenfin-ios requests --run-id <run-id> > ".audit/verify-ios-evidence/<run-id>/settings-requests.json"` and confirm HTTP `200` for `/stremio/fixture/manifest.json`.

## Gotchas

- Settings Search (`matchesSearch`) checks single keyword tokens individually; multi-word queries like `"Preferred Player"` return `"No Results"`. Use single words (`"Preferred"`, `"Add-ons"`, `"Interface"`, `"Profiles"`).
- iOS hides `.searchable` above the Settings `Form` until you pull down (`"$AD" scroll up --settle`), and filtering by section name avoids fragile multi-scrolls past tall cards like `"Subtitles"`.
- On `DeleteProfileSheet`, both the navigation title and destructive button are labeled `"Delete Profile"`; always pass `'role=button label="Delete Profile"'`.
- After installing an add-on, the status banner `"Installed Lumenfin iOS Fixture."` also contains the add-on name; target the row button (`"Lumenfin iOS Fixture, v1.1.0, ..."`) by snapshot `@eN` ref rather than a plain text substring search.
- Changing `"Interface Language"` translates `L10nKey` strings (tab labels, nav titles like `"Settings"` -> `"Ajustes"`, section headers, Theme/Language labels) while many inner buttons remain English; always switch back to `"English"` before running English-label recipes.
- Setting a profile PIN enables `PinLockGateOverlay` on launch and manual lock; remove any test PIN before ending the run so subsequent runs are not gated on launch.
- `"Official"` and `"Community"` add-on directory segments fetch `https://v3-cinemeta.strem.io/addon_catalog/all/{official|community}.json` over the public internet and require network connectivity.
- `"Account"` sign-in, `"Sync Now"`, `"Active Sessions"`, `"Change Password"`, `"Clear Cloud History"`, and `"Delete Account"` require a reachable Lumenfin sync server (`sync-server/`) and valid credentials; if none is running locally, mark `settings-account-sync` unreachable with that concrete prerequisite.
