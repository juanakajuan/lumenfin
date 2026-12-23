import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, "../../../..");

const { createSqliteD1 } = await import(
  path.join(repoRoot, "sync-server/dev-server.mjs")
);
const { D1SyncDatabase } = await import(
  path.join(repoRoot, "sync-server/src/db.ts")
);

function createHookedD1() {
  const { d1, close } = createSqliteD1(":memory:");
  const hooks = [];
  const wrapStatement = (query, inner) => {
    const wrapMethod = (method) => async () => {
      for (let i = 0; i < hooks.length; i++) {
        if (hooks[i].match(query, method)) {
          const hook = hooks.splice(i, 1)[0];
          await hook.before();
          break;
        }
      }
      return inner[method]();
    };
    return {
      bind(...vals) {
        return wrapStatement(query, inner.bind(...vals));
      },
      first: wrapMethod("first"),
      all: wrapMethod("all"),
      run: wrapMethod("run"),
      _inner: inner,
    };
  };
  const wrapped = {
    prepare(query) {
      return wrapStatement(query, d1.prepare(query));
    },
    async batch(statements) {
      return d1.batch(statements.map((s) => s._inner ?? s));
    },
  };
  return { d1: wrapped, hooks, close };
}

function gate() {
  let release;
  const wait = new Promise((resolve) => {
    release = resolve;
  });
  return {
    before: async () => {
      await wait;
    },
    release,
  };
}

const results = [];

{
  const { d1, hooks, close } = createHookedD1();
  const db = new D1SyncDatabase(d1);
  await db.createAccount({
    id: "acc1",
    email: "a@example.com",
    passwordHash: "h",
    createdAtMs: 1,
  });

  const pauseBeforeInsert = gate();
  hooks.push({
    match: (q, m) => m === "run" && q.includes("INSERT INTO progress"),
    before: pauseBeforeInsert.before,
  });

  const pushA = db.upsertProgress("acc1", {
    kind: "series",
    meta_id: "tt1",
    video_id: "tt1:1:1",
    title: "Show",
    poster: null,
    position_ms: 900_000,
    duration_ms: 1_800_000,
    watched: false,
    times_watched: 0,
    updated_at_ms: 1000,
    removed: false,
  });
  const pullB1 = await db.pullSince("acc1", 0);
  pauseBeforeInsert.release();
  const pushARes = await pushA;
  const pullB2 = await db.pullSince("acc1", pullB1.cursor);

  const missed =
    pushARes.cursor === 1 &&
    pullB1.cursor === 1 &&
    pullB1.progress.length === 0 &&
    pullB2.progress.length === 0;
  results.push({
    finding: "PullNeverSkipsInFlightWrite",
    reproduced: missed,
    detail: `pushA cursor=${pushARes.cursor}, pullB1=(cursor=${pullB1.cursor}, rows=${pullB1.progress.length}), pullB2=(rows=${pullB2.progress.length})`,
  });
  close();
}

{
  const { d1, hooks, close } = createHookedD1();
  const db = new D1SyncDatabase(d1);
  await db.createAccount({
    id: "acc1",
    email: "a@example.com",
    passwordHash: "h",
    createdAtMs: 1,
  });

  const pauseStaleBeforeAlloc = gate();
  hooks.push({
    match: (q, m) => m === "first" && q.includes("SET sync_cursor = sync_cursor + 1"),
    before: pauseStaleBeforeAlloc.before,
  });

  const [newerRes, staleRes] = await Promise.all([
    db.upsertProgress("acc1", {
      kind: "movie",
      meta_id: "tt1",
      video_id: "tt1",
      title: "Movie",
      poster: null,
      position_ms: 900_000,
      duration_ms: 1_800_000,
      watched: false,
      times_watched: 0,
      updated_at_ms: 2000,
      removed: false,
    }),
    db.upsertProgress("acc1", {
      kind: "movie",
      meta_id: "tt1",
      video_id: "tt1",
      title: "Movie",
      poster: null,
      position_ms: 100_000,
      duration_ms: 1_800_000,
      watched: false,
      times_watched: 0,
      updated_at_ms: 1000,
      removed: false,
    }),
  ]);
  pauseStaleBeforeAlloc.release();
  const finalPull = await db.pullSince("acc1", 0);
  const stored = finalPull.progress[0];

  const overwritten =
    stored === undefined ||
    stored.updated_at_ms < 2000 ||
    stored.position_ms !== 900_000;
  results.push({
    finding: "ServerLwwMonotonic",
    reproduced: overwritten,
    detail: `newer=(applied=${newerRes.applied}, cur=${newerRes.cursor}), stale=(applied=${staleRes.applied}, cur=${staleRes.cursor}), stored=(ts=${stored?.updated_at_ms}, pos=${stored?.position_ms})`,
  });
  close();
}

{
  const { d1, close } = createHookedD1();
  const db = new D1SyncDatabase(d1);
  await db.createAccount({
    id: "acc1",
    email: "a@example.com",
    passwordHash: "h",
    createdAtMs: 1,
  });

  const devACursor = 0;
  await db.pushBatch("acc1", [], [
    {
      kind: "series",
      meta_id: "tt999",
      title: "New Show",
      poster: null,
      removed: false,
      updated_at_ms: 5000,
    },
  ]);

  const clearResp = await db.clearProgressHistory("acc1", 6000);
  const pullA = await db.pullSince("acc1", devACursor);

  const skipped = pullA.library.length === 0;
  results.push({
    finding: "NoSkippedLibraryUpdate (clearCloudHistory)",
    reproduced: skipped,
    detail: `clearResp=(cleared=${clearResp.cleared}, cursor=${clearResp.cursor}), devACursor=${devACursor}, pullA.library=${pullA.library.length}`,
  });
  close();
}

{
  const { d1, close } = createHookedD1();
  const db = new D1SyncDatabase(d1);
  await db.createAccount({
    id: "acc1",
    email: "a@example.com",
    passwordHash: "h",
    createdAtMs: 1,
  });

  await db.upsertProgress("acc1", {
    kind: "movie",
    meta_id: "tt1",
    video_id: "tt1",
    title: "Movie",
    poster: null,
    position_ms: 500_000,
    duration_ms: 1_800_000,
    watched: false,
    times_watched: 0,
    updated_at_ms: 2000,
    removed: false,
  });
  let iosCursor = (await db.pullSince("acc1", 0)).cursor;

  await db.pushBatch("acc1", [], [
    {
      kind: "series",
      meta_id: "tt999",
      title: "Desktop Show",
      poster: null,
      removed: false,
      updated_at_ms: 3000,
    },
  ]);

  const resp = await db.upsertProgress("acc1", {
    kind: "movie",
    meta_id: "tt1",
    video_id: "tt1",
    title: "Movie",
    poster: null,
    position_ms: 400_000,
    duration_ms: 1_800_000,
    watched: false,
    times_watched: 0,
    updated_at_ms: 1500,
    removed: false,
  });
  const iosPull = await db.pullSince("acc1", iosCursor);

  const skipped = iosPull.library.length === 0;
  results.push({
    finding: "PushNeverAdvancesCursor (iOS stale push)",
    reproduced: skipped,
    detail: `resp=(applied=${resp.applied}, cursor=${resp.cursor}), iosCursor=${iosCursor}, iosPull.library=${iosPull.library.length}`,
  });
  close();
}

{
  const { d1, close } = createHookedD1();
  const db = new D1SyncDatabase(d1);
  await db.createAccount({
    id: "acc1",
    email: "a@example.com",
    passwordHash: "h",
    createdAtMs: 1,
  });

  const [newerListRes, staleListRes, newerItemRes, staleItemRes] =
    await Promise.all([
      db.pushBatch(
        "acc1",
        [],
        [],
        [
          {
            id: "weekend",
            name: "Weekend",
            position: 0,
            removed: false,
            updated_at_ms: 2000,
          },
        ],
        [],
      ),
      db.pushBatch(
        "acc1",
        [],
        [],
        [
          {
            id: "weekend",
            name: "Stale",
            position: 5,
            removed: true,
            updated_at_ms: 1000,
          },
        ],
        [],
      ),
      db.pushBatch(
        "acc1",
        [],
        [],
        [],
        [
          {
            list_id: "watch_later",
            kind: "movie",
            meta_id: "tt1",
            title: "Movie",
            poster: null,
            removed: false,
            updated_at_ms: 2000,
          },
        ],
      ),
      db.pushBatch(
        "acc1",
        [],
        [],
        [],
        [
          {
            list_id: "watch_later",
            kind: "movie",
            meta_id: "tt1",
            title: "Stale Movie",
            poster: null,
            removed: true,
            updated_at_ms: 1000,
          },
        ],
      ),
    ]);

  await db.clearProgressHistory("acc1", 3000);
  const pullAll = await db.pullSince("acc1", 0);
  const listRow = pullAll.lists[0];
  const itemRow = pullAll.list_items[0];
  const broken =
    listRow === undefined ||
    listRow.updated_at_ms < 2000 ||
    listRow.removed ||
    itemRow === undefined ||
    itemRow.updated_at_ms < 2000 ||
    itemRow.removed;
  results.push({
    finding: "ServerListLwwMonotonic & NoSkippedListUpdate",
    reproduced: broken,
    detail: `list=(applied=${newerListRes.applied_lists}/${staleListRes.applied_lists}, ts=${listRow?.updated_at_ms}), item=(applied=${newerItemRes.applied_list_items}/${staleItemRes.applied_list_items}, ts=${itemRow?.updated_at_ms})`,
  });
  close();
}

{
  const { d1, close } = createHookedD1();
  const db = new D1SyncDatabase(d1);
  await db.createAccount({
    id: "acc1",
    email: "a@example.com",
    passwordHash: "h",
    createdAtMs: 1,
  });

  const [newerRelRes, staleRelRes] = await Promise.all([
    db.pushBatch(
      "acc1",
      [],
      [],
      [],
      [],
      [
        {
          kind: "movie",
          meta_id: "tt15239678",
          title: "Dune: Part Two",
          poster: "https://img/dune2.jpg",
          removed: false,
          updated_at_ms: 2000,
        },
      ],
    ),
    db.pushBatch(
      "acc1",
      [],
      [],
      [],
      [],
      [
        {
          kind: "movie",
          meta_id: "tt15239678",
          title: "Stale Release",
          poster: null,
          removed: true,
          updated_at_ms: 1000,
        },
      ],
    ),
  ]);

  await db.clearProgressHistory("acc1", 3000);
  const pullAll = await db.pullSince("acc1", 0);
  const relRow = pullAll.release_notifications[0];
  const broken =
    newerRelRes.applied_release_notifications !== 1 ||
    staleRelRes.applied_release_notifications !== 0 ||
    relRow === undefined ||
    relRow.updated_at_ms < 2000 ||
    relRow.removed;
  results.push({
    finding:
      "ServerReleaseNotificationLwwMonotonic & ClearPreservesReleaseNotifications",
    reproduced: broken,
    detail: `release_notification=(applied=${newerRelRes.applied_release_notifications}/${staleRelRes.applied_release_notifications}, ts=${relRow?.updated_at_ms}, removed=${relRow?.removed})`,
  });
  close();
}

for (const item of results) {
  console.log(`${item.reproduced ? "REPRODUCED" : "FIXED"} | ${item.finding} | ${item.detail}`);
}
assert.equal(results.filter((r) => r.reproduced).length, 0);
