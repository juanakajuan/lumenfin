---
name: sync-protocol
description: "Formally verify Lumenfin multi-device cloud sync cursor progression, delta delivery, Last-Write-Wins (LWW) monotonicity, and clear-history safety across sync-server (Cloudflare D1), Linux desktop (Rust), and iOS (Swift) using TLA+ and TLC. Use whenever changing sync-server/src/db.ts, sync-server/src/index.ts, sync-server/schema.sql, src/sync.rs, src/main.rs sync handlers, or ios/Lumenfin/Core/AppStore.swift / LumenfinSyncClient.swift."
---

# Sync Protocol Formal Verification

Checks every concurrent interleaving of two devices (`desktop` and `ios`) syncing watch progress, library items, custom lists / list items, digital release notification subscriptions, delta pulls, and 3-step cloud history clears against `sync-server` (`D1SyncDatabase`), including concurrent push + pull + clear on the same device.

## Coverage Record

- **Sync commit:** `81a4fa3e6884e13400dabec16fd4299986b6e892`
- **Model:** [model/LumenfinSync.tla](model/LumenfinSync.tla)
- **Config:** [model/LumenfinSync.cfg](model/LumenfinSync.cfg)
- **Plain-English view:** [model/view.mjs](model/view.mjs)

### Covered Files and Functions

| File | Functions / Handlers | Modeled Atomic Steps |
| --- | --- | --- |
| `sync-server/src/db.ts` | `D1SyncDatabase.upsertProgress`, `#upsertLibrary`, `#upsertList`, `#upsertListItem`, `#upsertReleaseNotification`, `pullSince`, `clearProgressHistory` | Single atomic `db.batch([...])` SQLite transaction per operation with SQL-level LWW guards (`NOT EXISTS (... updated_at_ms > ?)` + `ON CONFLICT ... WHERE excluded.updated_at_ms >= ...`) and `WITH targets AS MATERIALIZED` |
| `sync-server/src/types.ts` & `sync-server/dev-server.mjs` | `D1DatabaseLike.batch`, `createSqliteD1().batch` | Implicit SQLite `BEGIN IMMEDIATE ... COMMIT` transaction per `batch()` call |
| `sync-server/schema.sql` | `accounts.sync_cursor`, `progress.server_seq`, `library.server_seq`, `lists.server_seq`, `list_items.server_seq`, `release_notifications.server_seq`, `ratings.server_seq` | Per-account monotonic cursor and per-row `server_seq` |
| `src/main.rs` | `sync_pull_background`, `confirm_clear_cloud_history`, `Message::SyncPull`, `Message::SyncHistoryCleared`, `apply_sync_pull`, `handle_progress_push` | Desktop monotonic pull cursor (`account.cursor.max(pulled.cursor)`), push (never advances cursor), clear history (bumps `sync_generation` + sets `sync_busy` before RPC, leaves `acc.cursor` unchanged) |
| `src/sync.rs` | `push_progress`, `pull_since`, `clear_cloud_history`, `merge_remote` | Client RPC boundaries and LWW merge semantics |
| `ios/Lumenfin/Core/AppStore.swift` | `syncNow`, `clearCloudHistory`, `pushProgressRecordInBackground`, `pushProgressBatchInBackground`, `pushLibraryRecordsInBackground` | iOS monotonic pull cursor, `clearCloudHistory` (bumps `syncGeneration` + sets `isSyncing` before `await`, leaves `syncCursor` unchanged), and push helpers (never advance `syncCursor`) |

### Check Whether a Change Touches Verified Code

Run this from the repo root to see whether covered files changed since the sync commit:

```bash
git diff --stat 81a4fa3e6884e13400dabec16fd4299986b6e892 -- \
  sync-server/src/db.ts \
  sync-server/src/types.ts \
  sync-server/src/index.ts \
  sync-server/schema.sql \
  sync-server/dev-server.mjs \
  src/sync.rs \
  src/main.rs \
  ios/Lumenfin/Core/AppStore.swift \
  ios/Lumenfin/Core/LumenfinSyncClient.swift
```

If any listed function changed (new `await` boundary outside `db.batch()`, removed SQL `WHERE` guard, cursor assignment, or `sync_generation` / `sync_busy` / `isSyncing` change), update [model/LumenfinSync.tla](model/LumenfinSync.tla) so each TLA+ action matches the new indivisible steps in the code before trusting a pass.

## Verified Properties

| Invariant | Promise | User Harm if Broken | Status |
| --- | --- | --- | --- |
| `NoDuplicateServerSeq` | Two applied writes never receive the same `server_seq`. | Delta pull `WHERE server_seq > since` drops or aliases records. | **PASS** |
| `IosCursorMonotonic` | iOS `syncCursor` never decreases across pulls, pushes, and history clears. | Stale pull responses rewind local sync state and re-trigger old merges. | **PASS** |
| `DesktopCursorMonotonic` | Desktop `sync_account.cursor` never decreases when a pull and clear-history overlap. | A late `SyncPull` overwrites a newer cursor and can resurrect cleared history. | **PASS** |
| `PushNeverAdvancesCursor` | Neither Desktop nor iOS advances its sync cursor from any push response. | Local push skips unseen progress or library changes from another device. | **PASS** |
| `ClearNeverWipesPostClearProgress` | An in-flight clear-cloud-history cannot let a concurrent pull advance the cursor past `clearSeq` and then wipe that post-clear progress locally. | Post-clear watch progress from another device is permanently lost. | **PASS** |
| `ServerLwwMonotonic` | Once the server commits a progress record with `updated_at_ms = T`, no concurrent older write overwrites it with `< T`. | Newer watch progress is silently rolled back to an older position. | **PASS** |
| `ServerListLwwMonotonic` | Once the server commits a list, list item, or release notification record with `updated_at_ms = T`, no concurrent older write overwrites it with `< T`. | Newer list renames, removals, item memberships, or release notification subscriptions are silently rolled back. | **PASS** |
| `NoSkippedProgressUpdate` | No device's cursor reaches or passes a committed progress row's `server_seq` without observing it. | Watch progress from another device never arrives on delta pull. | **PASS** |
| `NoSkippedLibraryUpdate` | No device's cursor reaches or passes a committed library row's `server_seq` without observing it. | Library additions or removals from another device never arrive on delta pull. | **PASS** |
| `NoSkippedListUpdate` | No device's cursor reaches or passes a committed list, list item, release notification, or rating row's `server_seq` without observing it. | List creations, renames, item changes, or release notification changes from another device never arrive on delta pull. | **PASS** |

## Bounds and Scope

- **Checked scope:** Exhaustive BFS over `Devices = {"desktop", "ios"}`, `MaxSeq = 2`, `MaxTs = 2`, `devGen \in 0..1`, one progress key `(kind, video_id)`, one library key `(kind, meta_id)`, and one representative LWW non-progress key (`listRow` / `PushList`) modeling the identical atomic `db.batch()` SQL-level LWW + clear-history-preserved table pattern shared by `lists`, `list_items`, `release_notifications`, and `ratings` (avoiding exponential state-space blowup from adding more isomorphic rows while `scripts/replay-findings.mjs` directly exercises `release_notifications` and `sync-server/test/sync.test.mjs` directly exercises both `release_notifications` and `ratings`), with concurrent push, pull, and 3-step clear-cloud-history per device (684,652 distinct states, ~15 s in TLC).
- **Assumptions:** Cloudflare D1 `batch()` and `dev-server.mjs` `BEGIN IMMEDIATE ... COMMIT` execute all statements in a single atomic SQLite transaction (so `pullSince` never observes an incremented `sync_cursor` ahead of its row write). Network responses can arrive in any interleaving order relative to other devices' requests and local clear-history actions. Network requests do not corrupt JSON payloads.
- **Out of scope:** Authentication, password hashing, session revocation, account export/deletion, exact-position resume math (`position_ms` / `watched`), multi-item `pushBatch` partial-failure interleavings, client disk persistence crashes, and clock skew semantics beyond arbitrary `updated_at_ms` ordering.

## Run the Check

1. Run TLC directly with pinned `tla2tools.jar` `1.7.4` (auto-cached in `~/.cache/tla2tools/1.7.4/tla2tools.jar` with SHA-256 verification; set `TLA2TOOLS` and `JAVA` to override):

```bash
.agents/skills/sync-protocol/scripts/check.sh
```

2. Read every TLC result with the pstack `/statechart` skill, passing [model/LumenfinSync.tla](model/LumenfinSync.tla), [model/LumenfinSync.cfg](model/LumenfinSync.cfg), and [model/view.mjs](model/view.mjs) so every broken invariant is rendered as its shortest plain-English trace (and a clean pass confirms all rules hold).

3. Verify the real-code replay harness passes with zero reproduced bugs:

```bash
node .agents/skills/sync-protocol/scripts/replay-findings.mjs
```

## Tell a Real Bug From a Modeling Error

Never weaken an invariant to make TLC pass. When TLC reports a counterexample:

1. Read the shortest trace with `/statechart`.
2. Map each step in the trace to the exact SQL statement or client handler line in the coverage table above.
3. Replay that exact sequence against the real code:
   - For server/protocol races, run [scripts/replay-findings.mjs](scripts/replay-findings.mjs) or add a targeted `node:test` case in `sync-server/test/sync.test.mjs`.
   - For Desktop client bugs, write a unit test calling `apply_sync_pull`, `handle_progress_push`, or the `Message::Sync*` transitions in `src/main.rs`.
   - For iOS client bugs, inspect the exact branch in `ios/Lumenfin/Core/AppStore.swift` (and verify with `xcodebuild test` if on macOS).
4. **Verdict:**
   - If the real code reproduces the violation, it is a **real bug** — fix the product code, update the model to match the fix, and rerun.
   - If a step in the trace is impossible in the real code (for example, the real code wraps statements in `db.batch(...)` or checks `sync_busy` / `isSyncing` / `sync_generation`), it is **model drift** — tighten the TLA+ action to match the real code and rerun.

## Updating the Verification After an Intended Change

1. Update the actions in [model/LumenfinSync.tla](model/LumenfinSync.tla) so every indivisible step matches the changed code in `sync-server/src/db.ts`, `src/main.rs`, or `ios/Lumenfin/Core/AppStore.swift`.
2. Update [model/view.mjs](model/view.mjs) if you added or renamed actions or state fields.
3. Run `.agents/skills/sync-protocol/scripts/check.sh` and read the result with `/statechart`.
4. Confirm existing unit tests still pass (`cd sync-server && npm test`, `cargo test --locked sync`).
5. Only after confirming the TLA+ model accurately describes the code at the new commit, update the **Sync commit** SHA and the **Status** column in this `SKILL.md`.
