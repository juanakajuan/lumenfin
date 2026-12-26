import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";

import { createSqliteD1, startDevServer } from "../dev-server.mjs";
import { hashSessionToken, publicSessionId } from "../src/auth.ts";
import { D1SyncDatabase } from "../src/db.ts";
import { createRouter } from "../src/index.ts";

function createTestHarness(initialTimeMs = 1_700_000_000_000) {
  let nowMs = initialTimeMs;
  const { d1, close } = createSqliteD1(":memory:");
  const db = new D1SyncDatabase(d1);
  const router = createRouter(db, () => nowMs);

  async function request(method, path, { body, token } = {}) {
    const headers = new Headers();
    if (body !== undefined) {
      headers.set("Content-Type", "application/json");
    }
    if (token !== undefined) {
      headers.set("Authorization", `Bearer ${token}`);
    }
    const req = new Request(`https://sync.lumenfin.test${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const res = await router(req);
    const json = res.status === 204 ? null : await res.json();
    return { status: res.status, headers: res.headers, json };
  }

  return {
    request,
    advanceTime(ms) {
      nowMs += ms;
    },
    close,
  };
}

test("health check and CORS preflight", async (t) => {
  const harness = createTestHarness();
  t.after(() => harness.close());

  const health = await harness.request("GET", "/v1/health");
  assert.equal(health.status, 200);
  assert.equal(health.headers.get("content-type"), "application/json");
  assert.equal(health.headers.get("access-control-allow-origin"), "*");
  assert.deepEqual(health.json, { ok: true, service: "lumenfin-sync" });

  const preflight = await harness.request("OPTIONS", "/v1/sync/progress");
  assert.equal(preflight.status, 204);
  assert.equal(preflight.headers.get("access-control-allow-origin"), "*");
  assert.equal(
    preflight.headers.get("access-control-allow-methods"),
    "GET, POST, PUT, DELETE, OPTIONS",
  );
});

test("auth lifecycle: register, duplicate, mismatch, login, wrong password, me, logout, expiry", async (t) => {
  const harness = createTestHarness(1_700_000_000_000);
  t.after(() => harness.close());

  const badEmail = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "not-an-email",
      password: "password123",
      confirm_password: "password123",
    },
  });
  assert.equal(badEmail.status, 400);

  const shortPassword = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "user@example.com",
      password: "short",
      confirm_password: "short",
    },
  });
  assert.equal(shortPassword.status, 400);

  const mismatch = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "user@example.com",
      password: "password123",
      confirm_password: "password456",
    },
  });
  assert.equal(mismatch.status, 400);

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "  Alice@Example.COM ",
      password: "correct-horse-battery",
      confirm_password: "correct-horse-battery",
    },
  });
  assert.equal(reg.status, 201);
  assert.equal(reg.json.account.email, "alice@example.com");
  assert.equal(reg.json.account.created_at_ms, 1_700_000_000_000);
  assert.equal(typeof reg.json.account.id, "string");
  assert.equal(typeof reg.json.token, "string");
  assert.equal(reg.json.token.length, 64);
  assert.ok(reg.json.expires_at_ms > 1_700_000_000_000);

  const dup = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "alice@example.com",
      password: "another-password",
      confirm_password: "another-password",
    },
  });
  assert.equal(dup.status, 409);

  const wrongPass = await harness.request("POST", "/v1/auth/login", {
    body: {
      email: "alice@example.com",
      password: "wrong-password",
    },
  });
  assert.equal(wrongPass.status, 401);

  const unknownUser = await harness.request("POST", "/v1/auth/login", {
    body: {
      email: "bob@example.com",
      password: "correct-horse-battery",
    },
  });
  assert.equal(unknownUser.status, 401);

  const login = await harness.request("POST", "/v1/auth/login", {
    body: {
      email: "ALICE@example.com",
      password: "correct-horse-battery",
    },
  });
  assert.equal(login.status, 200);
  assert.equal(login.json.account.id, reg.json.account.id);
  assert.notEqual(login.json.token, reg.json.token);

  const meUnauthorized = await harness.request("GET", "/v1/auth/me");
  assert.equal(meUnauthorized.status, 401);

  const me = await harness.request("GET", "/v1/auth/me", {
    token: login.json.token,
  });
  assert.equal(me.status, 200);
  assert.deepEqual(me.json, {
    account: reg.json.account,
    expires_at_ms: login.json.expires_at_ms,
  });

  const logout = await harness.request("POST", "/v1/auth/logout", {
    token: login.json.token,
  });
  assert.equal(logout.status, 200);
  assert.deepEqual(logout.json, { ok: true });

  const meAfterLogout = await harness.request("GET", "/v1/auth/me", {
    token: login.json.token,
  });
  assert.equal(meAfterLogout.status, 401);

  const meStillValid = await harness.request("GET", "/v1/auth/me", {
    token: reg.json.token,
  });
  assert.equal(meStillValid.status, 200);

  harness.advanceTime(91 * 24 * 60 * 60 * 1000);
  const meExpired = await harness.request("GET", "/v1/auth/me", {
    token: reg.json.token,
  });
  assert.equal(meExpired.status, 401);
});

test("watch period migration preserves legacy progress and tolerates repeated opens", async (t) => {
  const dir = mkdtempSync(join(tmpdir(), "lumenfin-stats-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const file = join(dir, "history.db");
  const legacy = createSqliteD1(file);
  try {
    await legacy.d1.prepare("ALTER TABLE progress DROP COLUMN watch_month_ms").run();
    await legacy.d1.prepare("ALTER TABLE progress DROP COLUMN watch_year_ms").run();
    await legacy.d1.prepare(
      "INSERT INTO accounts VALUES ('a', 'test@example.org', 'test', 1, 1)",
    ).run();
    await legacy.d1.prepare(
      "INSERT INTO progress VALUES ('a', 'movie', 'm', 'm', 'Title', NULL, 10, 200, 0, 1, 100, 0, 1)",
    ).run();
  } finally {
    legacy.close();
  }
  for (let i = 0; i < 2; i++) {
    const upgraded = createSqliteD1(file);
    try {
      const pull = await new D1SyncDatabase(upgraded.d1).pullSince("a", 0);
      assert.equal(pull.cursor, 1);
      assert.equal(pull.progress.length, 1);
      assert.equal(pull.progress[0].times_watched, 1);
      assert.equal(pull.progress[0].position_ms, 10);
      assert.equal(pull.progress[0].watch_periods, undefined);
    } finally {
      upgraded.close();
    }
  }
});

test("exact timestamp invariant: 29m30s / 30m stays unwatched at exact position_ms", async (t) => {
  const harness = createTestHarness();
  t.after(() => harness.close());

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "exact@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token = reg.json.token;

  const exactRecord = {
    kind: "series",
    meta_id: "tt0944947",
    video_id: "tt0944947:1:1",
    title: "Winter Is Coming",
    poster: "https://images.example.com/poster.jpg",
    position_ms: 1_770_000,
    duration_ms: 1_800_000,
    watched: false,
    times_watched: 0,
    updated_at_ms: 1_700_000_010_000,
    removed: false,
  };

  const putRes = await harness.request("PUT", "/v1/sync/progress", {
    token,
    body: exactRecord,
  });
  assert.equal(putRes.status, 200);
  assert.equal(putRes.json.applied, true);
  assert.equal(putRes.json.cursor, 1);
  assert.deepEqual(putRes.json.record, exactRecord);
  assert.equal(putRes.json.record.position_ms, 1_770_000);
  assert.equal(putRes.json.record.duration_ms, 1_800_000);
  assert.equal(putRes.json.record.watched, false);

  const pullRes = await harness.request("GET", "/v1/sync/pull?since=0", {
    token,
  });
  assert.equal(pullRes.status, 200);
  assert.equal(pullRes.json.cursor, 1);
  assert.equal(pullRes.json.progress.length, 1);
  assert.deepEqual(pullRes.json.progress[0], exactRecord);

  const updated = {
    ...exactRecord,
    updated_at_ms: exactRecord.updated_at_ms + 1,
    watch_periods: { month_ms: 200_000, year_ms: 900_000 },
  };
  for (const watch_periods of [
    null,
    {},
    { month_ms: -1, year_ms: 2 },
    { month_ms: 3, year_ms: 2 },
    { month_ms: 0, year_ms: 2.5 },
  ]) {
    const invalid = await harness.request("PUT", "/v1/sync/progress", {
      token,
      body: { ...updated, watch_periods },
    });
    assert.equal(invalid.status, 400);
  }
  const put = await harness.request("PUT", "/v1/sync/progress", { token, body: updated });
  assert.equal(put.json.cursor, 2);
  const stale = await harness.request("PUT", "/v1/sync/progress", { token, body: exactRecord });
  assert.equal(stale.json.applied, false);
  const delta = await harness.request("GET", "/v1/sync/pull?since=1", { token });
  assert.equal(delta.json.cursor, 2);
  assert.deepEqual(delta.json.progress, [updated]);
});

test("LWW conflict resolution rejects stale writes and accepts newer writes", async (t) => {
  const harness = createTestHarness();
  t.after(() => harness.close());

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "lww@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token = reg.json.token;

  const initial = {
    kind: "movie",
    meta_id: "tt0133093",
    video_id: "tt0133093",
    title: "The Matrix",
    poster: null,
    position_ms: 500_000,
    duration_ms: 8_160_000,
    watched: false,
    times_watched: 0,
    updated_at_ms: 2_000,
    removed: false,
  };

  const first = await harness.request("PUT", "/v1/sync/progress", {
    token,
    body: initial,
  });
  assert.equal(first.status, 200);
  assert.equal(first.json.applied, true);
  assert.equal(first.json.cursor, 1);

  const stale = await harness.request("PUT", "/v1/sync/progress", {
    token,
    body: {
      ...initial,
      position_ms: 100_000,
      updated_at_ms: 1_999,
    },
  });
  assert.equal(stale.status, 200);
  assert.equal(stale.json.applied, false);
  assert.equal(stale.json.cursor, 1);
  assert.equal(stale.json.record.position_ms, 500_000);

  const newer = await harness.request("PUT", "/v1/sync/progress", {
    token,
    body: {
      ...initial,
      position_ms: 1_234_567,
      updated_at_ms: 3_000,
    },
  });
  assert.equal(newer.status, 200);
  assert.equal(newer.json.applied, true);
  assert.equal(newer.json.cursor, 2);
  assert.equal(newer.json.record.position_ms, 1_234_567);

  const replacement = {
    ...initial,
    meta_id: "corrected",
    updated_at_ms: 3_000,
    removed: true,
  };
  const tied = await harness.request("PUT", "/v1/sync/progress", {
    token,
    body: replacement,
  });
  assert.equal(tied.json.applied, true);
  assert.equal(tied.json.cursor, 3);
  const delta = await harness.request("GET", "/v1/sync/pull?since=2", { token });
  assert.deepEqual(delta.json.progress, [replacement]);
  const full = await harness.request("GET", "/v1/sync/pull", { token });
  assert.deepEqual(full.json.progress, [replacement]);
});

test("delta pull across two simulated devices (Desktop + iPhone) and account isolation", async (t) => {
  const harness = createTestHarness();
  t.after(() => harness.close());

  const regA = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "sync@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const desktopToken = regA.json.token;

  const loginIphone = await harness.request("POST", "/v1/auth/login", {
    body: {
      email: "sync@example.com",
      password: "password123",
    },
  });
  const iphoneToken = loginIphone.json.token;

  const regB = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "other@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const otherToken = regB.json.token;

  const push1 = await harness.request("POST", "/v1/sync/push", {
    token: desktopToken,
    body: {
      progress: [
        {
          kind: "series",
          meta_id: "tt111",
          video_id: "tt111:1:2",
          title: "Episode 2",
          poster: "https://img/111.jpg",
          position_ms: 1_770_000,
          duration_ms: 1_800_000,
          watched: false,
          times_watched: 0,
          updated_at_ms: 10_000,
          removed: false,
        },
      ],
      library: [
        {
          kind: "series",
          meta_id: "tt111",
          title: "Show 111",
          poster: "https://img/111.jpg",
          removed: false,
          updated_at_ms: 10_000,
        },
      ],
    },
  });
  assert.equal(push1.status, 200);
  assert.equal(push1.json.applied_progress, 1);
  assert.equal(push1.json.applied_library, 1);
  assert.equal(push1.json.cursor, 2);

  const iphonePull1 = await harness.request("GET", "/v1/sync/pull", {
    token: iphoneToken,
  });
  assert.equal(iphonePull1.status, 200);
  assert.equal(iphonePull1.json.cursor, 2);
  assert.equal(iphonePull1.json.progress.length, 1);
  assert.equal(iphonePull1.json.progress[0].position_ms, 1_770_000);
  assert.equal(iphonePull1.json.progress[0].watched, false);
  assert.equal(iphonePull1.json.library.length, 1);
  assert.equal(iphonePull1.json.library[0].meta_id, "tt111");

  const iphonePullEmpty = await harness.request(
    "GET",
    "/v1/sync/pull?since=2",
    { token: iphoneToken },
  );
  assert.equal(iphonePullEmpty.status, 200);
  assert.equal(iphonePullEmpty.json.cursor, 2);
  assert.deepEqual(iphonePullEmpty.json.progress, []);
  assert.deepEqual(iphonePullEmpty.json.library, []);

  const push2 = await harness.request("POST", "/v1/sync/push", {
    token: iphoneToken,
    body: {
      progress: [
        {
          kind: "series",
          meta_id: "tt111",
          video_id: "tt111:1:2",
          title: "Episode 2",
          poster: "https://img/111.jpg",
          position_ms: 1_785_000,
          duration_ms: 1_800_000,
          watched: false,
          times_watched: 0,
          updated_at_ms: 20_000,
          removed: false,
        },
      ],
      library: [
        {
          kind: "series",
          meta_id: "tt111",
          title: "Stale Title",
          poster: null,
          removed: true,
          updated_at_ms: 9_000,
        },
      ],
    },
  });
  assert.equal(push2.status, 200);
  assert.equal(push2.json.applied_progress, 1);
  assert.equal(push2.json.applied_library, 0);
  assert.equal(push2.json.cursor, 3);

  const desktopDelta = await harness.request("GET", "/v1/sync/pull?since=2", {
    token: desktopToken,
  });
  assert.equal(desktopDelta.status, 200);
  assert.equal(desktopDelta.json.cursor, 3);
  assert.equal(desktopDelta.json.progress.length, 1);
  assert.equal(desktopDelta.json.progress[0].position_ms, 1_785_000);
  assert.equal(desktopDelta.json.progress[0].watched, false);
  assert.deepEqual(desktopDelta.json.library, []);

  const otherPull = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: otherToken,
  });
  assert.equal(otherPull.status, 200);
  assert.equal(otherPull.json.cursor, 0);
  assert.deepEqual(otherPull.json.progress, []);
  assert.deepEqual(otherPull.json.library, []);
});

test("invalid payloads, bad query params, 404, and 405 handling", async (t) => {
  const harness = createTestHarness();
  t.after(() => harness.close());

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "val@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token = reg.json.token;

  const badSince = await harness.request("GET", "/v1/sync/pull?since=-5", {
    token,
  });
  assert.equal(badSince.status, 400);

  const badProgress = await harness.request("PUT", "/v1/sync/progress", {
    token,
    body: {
      kind: "movie",
      meta_id: "tt1",
      video_id: "tt1",
      title: "Bad",
      poster: null,
      position_ms: -10,
      duration_ms: 100,
      watched: false,
      times_watched: 0,
      updated_at_ms: 1,
      removed: false,
    },
  });
  assert.equal(badProgress.status, 400);

  const notFound = await harness.request("GET", "/v1/unknown");
  assert.equal(notFound.status, 404);

  const wrongMethod = await harness.request("DELETE", "/v1/health");
  assert.equal(wrongMethod.status, 405);
});

test("live HTTP smoke test against dev-server.mjs", async (t) => {
  const server = await startDevServer({ port: 0, host: "127.0.0.1" });
  t.after(() => server.close());

  const healthRes = await fetch(`${server.baseUrl}/v1/health`);
  assert.equal(healthRes.status, 200);
  assert.deepEqual(await healthRes.json(), {
    ok: true,
    service: "lumenfin-sync",
  });

  const regRes = await fetch(`${server.baseUrl}/v1/auth/register`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      email: "smoke@example.com",
      password: "smoke-password-123",
      confirm_password: "smoke-password-123",
    }),
  });
  assert.equal(regRes.status, 201);
  const regData = await regRes.json();

  const putRes = await fetch(`${server.baseUrl}/v1/sync/progress`, {
    method: "PUT",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${regData.token}`,
    },
    body: JSON.stringify({
      kind: "series",
      meta_id: "tt999",
      video_id: "tt999:1:1",
      title: "Pilot",
      poster: null,
      position_ms: 1_770_000,
      duration_ms: 1_800_000,
      watched: false,
      times_watched: 0,
      updated_at_ms: 1_700_000_000_000,
      removed: false,
    }),
  });
  assert.equal(putRes.status, 200);
  const putData = await putRes.json();
  assert.equal(putData.applied, true);
  assert.equal(putData.record.position_ms, 1_770_000);
  assert.equal(putData.record.watched, false);

  const pullRes = await fetch(`${server.baseUrl}/v1/sync/pull?since=0`, {
    headers: { Authorization: `Bearer ${regData.token}` },
  });
  assert.equal(pullRes.status, 200);
  const pullData = await pullRes.json();
  assert.equal(pullData.cursor, 1);
  assert.equal(pullData.progress.length, 1);
  assert.equal(pullData.progress[0].position_ms, 1_770_000);
  assert.equal(pullData.progress[0].watched, false);
});

test("password change: validation, wrong password, and session revocation modes", async (t) => {
  const harness = createTestHarness(1_700_000_000_000);
  t.after(() => harness.close());

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "pw@example.com",
      password: "initial-password",
      confirm_password: "initial-password",
    },
  });
  const token1 = reg.json.token;

  const login2 = await harness.request("POST", "/v1/auth/login", {
    body: { email: "pw@example.com", password: "initial-password" },
  });
  const token2 = login2.json.token;

  const login3 = await harness.request("POST", "/v1/auth/login", {
    body: { email: "pw@example.com", password: "initial-password" },
  });
  const token3 = login3.json.token;

  const wrongMethod = await harness.request("PUT", "/v1/auth/password", {
    token: token1,
  });
  assert.equal(wrongMethod.status, 405);

  const unauth = await harness.request("POST", "/v1/auth/password", {
    body: {
      current_password: "initial-password",
      new_password: "updated-password-1",
      confirm_password: "updated-password-1",
    },
  });
  assert.equal(unauth.status, 401);

  const shortNew = await harness.request("POST", "/v1/auth/password", {
    token: token1,
    body: {
      current_password: "initial-password",
      new_password: "short",
      confirm_password: "short",
    },
  });
  assert.equal(shortNew.status, 400);

  const longNew = await harness.request("POST", "/v1/auth/password", {
    token: token1,
    body: {
      current_password: "initial-password",
      new_password: "a".repeat(129),
      confirm_password: "a".repeat(129),
    },
  });
  assert.equal(longNew.status, 400);

  const mismatch = await harness.request("POST", "/v1/auth/password", {
    token: token1,
    body: {
      current_password: "initial-password",
      new_password: "updated-password-1",
      confirm_password: "different-password",
    },
  });
  assert.equal(mismatch.status, 400);

  const samePassword = await harness.request("POST", "/v1/auth/password", {
    token: token1,
    body: {
      current_password: "initial-password",
      new_password: "initial-password",
      confirm_password: "initial-password",
    },
  });
  assert.equal(samePassword.status, 400);

  const badFlag = await harness.request("POST", "/v1/auth/password", {
    token: token1,
    body: {
      current_password: "initial-password",
      new_password: "updated-password-1",
      confirm_password: "updated-password-1",
      revoke_other_sessions: "false",
    },
  });
  assert.equal(badFlag.status, 400);

  const wrongCurrent = await harness.request("POST", "/v1/auth/password", {
    token: token1,
    body: {
      current_password: "wrong-current-password",
      new_password: "updated-password-1",
      confirm_password: "updated-password-1",
    },
  });
  assert.equal(wrongCurrent.status, 401);
  assert.equal(wrongCurrent.json.error, "Current password is incorrect");

  const keepOthers = await harness.request("POST", "/v1/auth/password", {
    token: token1,
    body: {
      current_password: "initial-password",
      new_password: "updated-password-1",
      confirm_password: "updated-password-1",
      revoke_other_sessions: false,
    },
  });
  assert.equal(keepOthers.status, 200);
  assert.deepEqual(keepOthers.json, { ok: true, revoked_sessions: 0 });

  assert.equal(
    (
      await harness.request("POST", "/v1/auth/login", {
        body: { email: "pw@example.com", password: "initial-password" },
      })
    ).status,
    401,
  );
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: token2 })).status,
    200,
  );
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: token3 })).status,
    200,
  );

  const revokeOthers = await harness.request("POST", "/v1/auth/password", {
    token: token1,
    body: {
      current_password: "updated-password-1",
      new_password: "updated-password-2",
      confirm_password: "updated-password-2",
    },
  });
  assert.equal(revokeOthers.status, 200);
  assert.deepEqual(revokeOthers.json, { ok: true, revoked_sessions: 2 });

  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: token1 })).status,
    200,
  );
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: token2 })).status,
    401,
  );
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: token3 })).status,
    401,
  );

  const loginNew = await harness.request("POST", "/v1/auth/login", {
    body: { email: "pw@example.com", password: "updated-password-2" },
  });
  assert.equal(loginNew.status, 200);
});

test("sessions management: list, secret isolation, expiry filtering, single/current/bulk revoke", async (t) => {
  const harness = createTestHarness(1_700_000_000_000);
  t.after(() => harness.close());

  const regA = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "sessions@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token1 = regA.json.token;

  harness.advanceTime(10_000);
  const login2 = await harness.request("POST", "/v1/auth/login", {
    body: { email: "sessions@example.com", password: "password123" },
  });
  const token2 = login2.json.token;

  harness.advanceTime(10_000);
  const login3 = await harness.request("POST", "/v1/auth/login", {
    body: { email: "sessions@example.com", password: "password123" },
  });
  const token3 = login3.json.token;

  const regB = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "other-sessions@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const tokenB = regB.json.token;

  harness.advanceTime(90 * 24 * 60 * 60 * 1000 - 15_000);

  const listRes = await harness.request("GET", "/v1/auth/sessions", {
    token: token3,
  });
  assert.equal(listRes.status, 200);
  assert.equal(listRes.json.sessions.length, 2);
  assert.equal(listRes.json.sessions[0].current, true);
  assert.equal(listRes.json.sessions[1].current, false);
  assert.ok(
    listRes.json.sessions[0].created_at_ms >
      listRes.json.sessions[1].created_at_ms,
  );

  for (const session of listRes.json.sessions) {
    assert.match(session.id, /^[0-9a-f]{24}$/);
  }

  const serialized = JSON.stringify(listRes.json);
  const token1Hash = await hashSessionToken(token1);
  const token2Hash = await hashSessionToken(token2);
  const token3Hash = await hashSessionToken(token3);
  for (const secret of [
    token1,
    token2,
    token3,
    token1Hash,
    token2Hash,
    token3Hash,
  ]) {
    assert.equal(serialized.includes(secret), false);
  }
  assert.equal(serialized.includes("token_hash"), false);

  assert.equal(
    (await harness.request("POST", "/v1/auth/sessions", { token: token3 }))
      .status,
    405,
  );
  assert.equal(
    (
      await harness.request(
        "GET",
        `/v1/auth/sessions/${listRes.json.sessions[0].id}`,
        { token: token3 },
      )
    ).status,
    405,
  );
  assert.equal(
    (
      await harness.request("DELETE", "/v1/auth/sessions/not-a-valid-id", {
        token: token3,
      })
    ).status,
    400,
  );
  assert.equal(
    (
      await harness.request(
        "DELETE",
        `/v1/auth/sessions/${listRes.json.sessions[0].id.toUpperCase()}`,
        { token: token3 },
      )
    ).status,
    400,
  );

  const listB = await harness.request("GET", "/v1/auth/sessions", {
    token: tokenB,
  });
  const sessionBId = listB.json.sessions[0].id;
  const crossRevoke = await harness.request(
    "DELETE",
    `/v1/auth/sessions/${sessionBId}`,
    { token: token3 },
  );
  assert.equal(crossRevoke.status, 404);
  assert.equal(crossRevoke.json.error, "Session not found");
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: tokenB })).status,
    200,
  );

  const expiredSessionId = await publicSessionId(token1Hash);
  const revokeExpired = await harness.request(
    "DELETE",
    `/v1/auth/sessions/${expiredSessionId}`,
    { token: token3 },
  );
  assert.equal(revokeExpired.status, 404);

  const session2Id = listRes.json.sessions[1].id;
  const revokeOne = await harness.request(
    "DELETE",
    `/v1/auth/sessions/${session2Id}`,
    { token: token3 },
  );
  assert.equal(revokeOne.status, 200);
  assert.deepEqual(revokeOne.json, { ok: true, revoked_current: false });
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: token2 })).status,
    401,
  );
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: token3 })).status,
    200,
  );
  assert.equal(
    (
      await harness.request("DELETE", `/v1/auth/sessions/${session2Id}`, {
        token: token3,
      })
    ).status,
    404,
  );

  const login4 = await harness.request("POST", "/v1/auth/login", {
    body: { email: "sessions@example.com", password: "password123" },
  });
  const login5 = await harness.request("POST", "/v1/auth/login", {
    body: { email: "sessions@example.com", password: "password123" },
  });
  const revokeBulk = await harness.request("DELETE", "/v1/auth/sessions", {
    token: token3,
  });
  assert.equal(revokeBulk.status, 200);
  assert.equal(revokeBulk.json.ok, true);
  assert.equal(revokeBulk.json.revoked_sessions, 2);
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: login4.json.token }))
      .status,
    401,
  );
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: login5.json.token }))
      .status,
    401,
  );
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: token3 })).status,
    200,
  );

  const session3Id = listRes.json.sessions[0].id;
  const revokeCurrent = await harness.request(
    "DELETE",
    `/v1/auth/sessions/${session3Id}`,
    { token: token3 },
  );
  assert.equal(revokeCurrent.status, 200);
  assert.deepEqual(revokeCurrent.json, { ok: true, revoked_current: true });
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: token3 })).status,
    401,
  );
});

test("clear cloud history tombstones progress for delta pull, preserves library, and is idempotent", async (t) => {
  const startMs = 1_700_000_000_000;
  const harness = createTestHarness(startMs);
  t.after(() => harness.close());

  const regA = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "history@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const desktopToken = regA.json.token;

  const loginIphone = await harness.request("POST", "/v1/auth/login", {
    body: { email: "history@example.com", password: "password123" },
  });
  const iphoneToken = loginIphone.json.token;

  const regB = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "other-history@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const otherToken = regB.json.token;

  const futureSkewMs = startMs + 60_000;
  const pushA = await harness.request("POST", "/v1/sync/push", {
    token: desktopToken,
    body: {
      progress: [
        {
          kind: "movie",
          meta_id: "tt100",
          video_id: "tt100",
          title: "Movie A",
          poster: null,
          position_ms: 420_000,
          duration_ms: 7_200_000,
          watched: false,
          times_watched: 1,
          updated_at_ms: startMs - 5_000,
          removed: false,
        },
        {
          kind: "series",
          meta_id: "tt200",
          video_id: "tt200:1:1",
          title: "Skewed Episode",
          poster: "https://img/200.jpg",
          position_ms: 1_200_000,
          duration_ms: 1_800_000,
          watched: true,
          times_watched: 2,
          watch_periods: { month_ms: 1200, year_ms: 6000 },
          updated_at_ms: futureSkewMs,
          removed: false,
        },
      ],
      library: [
        {
          kind: "movie",
          meta_id: "tt100",
          title: "Movie A",
          poster: null,
          removed: false,
          updated_at_ms: startMs,
        },
      ],
    },
  });
  assert.equal(pushA.status, 200);
  const prevCursor = pushA.json.cursor;
  assert.equal(prevCursor, 3);

  await harness.request("PUT", "/v1/sync/progress", {
    token: otherToken,
    body: {
      kind: "movie",
      meta_id: "tt999",
      video_id: "tt999",
      title: "Other Account Movie",
      poster: null,
      position_ms: 100_000,
      duration_ms: 500_000,
      watched: false,
      times_watched: 0,
      updated_at_ms: startMs,
      removed: false,
    },
  });

  assert.equal(
    (
      await harness.request("GET", "/v1/sync/history/clear", {
        token: desktopToken,
      })
    ).status,
    405,
  );
  assert.equal(
    (await harness.request("POST", "/v1/sync/history/clear")).status,
    401,
  );

  harness.advanceTime(5_000);
  const clearTimeMs = startMs + 5_000;
  const clearRes = await harness.request("POST", "/v1/sync/history/clear", {
    token: desktopToken,
  });
  assert.equal(clearRes.status, 200);
  assert.deepEqual(clearRes.json, { ok: true, cleared: 2, cursor: 5 });

  const deltaPull = await harness.request(
    "GET",
    `/v1/sync/pull?since=${prevCursor}`,
    { token: iphoneToken },
  );
  assert.equal(deltaPull.status, 200);
  assert.equal(deltaPull.json.cursor, 5);
  assert.equal(deltaPull.json.progress.length, 2);
  assert.deepEqual(deltaPull.json.library, []);

  const byVideoId = new Map(
    deltaPull.json.progress.map((row) => [row.video_id, row]),
  );
  const movieTombstone = byVideoId.get("tt100");
  const skewedTombstone = byVideoId.get("tt200:1:1");
  assert.equal(movieTombstone.removed, true);
  assert.equal(movieTombstone.position_ms, 0);
  assert.equal(movieTombstone.duration_ms, 0);
  assert.equal(movieTombstone.watched, false);
  assert.equal(movieTombstone.times_watched, 0);
  assert.equal(movieTombstone.updated_at_ms, clearTimeMs);

  assert.equal(skewedTombstone.removed, true);
  assert.equal(skewedTombstone.position_ms, 0);
  assert.equal(skewedTombstone.duration_ms, 0);
  assert.equal(skewedTombstone.watched, false);
  assert.equal(skewedTombstone.times_watched, 0);
  assert.equal(skewedTombstone.watch_periods, undefined);
  assert.equal(skewedTombstone.updated_at_ms, futureSkewMs + 1);

  const fullPull = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: iphoneToken,
  });
  assert.equal(fullPull.json.library.length, 1);
  assert.equal(fullPull.json.library[0].meta_id, "tt100");
  assert.equal(fullPull.json.library[0].removed, false);

  const secondClear = await harness.request("POST", "/v1/sync/history/clear", {
    token: desktopToken,
  });
  assert.equal(secondClear.status, 200);
  assert.deepEqual(secondClear.json, { ok: true, cleared: 0, cursor: 5 });

  const otherPull = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: otherToken,
  });
  assert.equal(otherPull.json.progress.length, 1);
  assert.equal(otherPull.json.progress[0].removed, false);
});

test("account export returns complete ordered account data without leaking hashes", async (t) => {
  const startMs = 1_700_000_000_000;
  const harness = createTestHarness(startMs);
  t.after(() => harness.close());

  const regA = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "export@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token1 = regA.json.token;

  harness.advanceTime(10_000);
  const login2 = await harness.request("POST", "/v1/auth/login", {
    body: { email: "export@example.com", password: "password123" },
  });
  const token2 = login2.json.token;

  harness.advanceTime(10_000);
  const login3 = await harness.request("POST", "/v1/auth/login", {
    body: { email: "export@example.com", password: "password123" },
  });
  const token3 = login3.json.token;

  await harness.request("POST", "/v1/sync/push", {
    token: token2,
    body: {
      progress: [
        {
          kind: "movie",
          meta_id: "tt001",
          video_id: "tt001",
          title: "First",
          poster: null,
          position_ms: 1000,
          duration_ms: 2000,
          watched: false,
          times_watched: 0,
          updated_at_ms: startMs + 1,
          removed: false,
        },
        {
          kind: "movie",
          meta_id: "tt002",
          video_id: "tt002",
          title: "Second",
          poster: "https://img/2.jpg",
          position_ms: 3000,
          duration_ms: 4000,
          watched: true,
          times_watched: 1,
          updated_at_ms: startMs + 2,
          removed: false,
        },
      ],
      library: [
        {
          kind: "movie",
          meta_id: "tt001",
          title: "First",
          poster: null,
          removed: false,
          updated_at_ms: startMs + 3,
        },
      ],
    },
  });

  harness.advanceTime(90 * 24 * 60 * 60 * 1000 - 15_000);
  const expectedExportMs = startMs + 20_000 + 90 * 24 * 60 * 60 * 1000 - 15_000;

  assert.equal(
    (await harness.request("POST", "/v1/account/export", { token: token2 }))
      .status,
    405,
  );
  assert.equal(
    (await harness.request("GET", "/v1/account/export")).status,
    401,
  );

  const exportRes = await harness.request("GET", "/v1/account/export", {
    token: token2,
  });
  assert.equal(exportRes.status, 200);
  assert.equal(exportRes.json.exported_at_ms, expectedExportMs);
  assert.deepEqual(exportRes.json.account, regA.json.account);
  assert.equal(exportRes.json.cursor, 3);
  assert.equal(exportRes.json.active_sessions, 2);
  assert.deepEqual(
    exportRes.json.progress.map((r) => r.video_id),
    ["tt001", "tt002"],
  );
  assert.deepEqual(
    exportRes.json.library.map((r) => r.meta_id),
    ["tt001"],
  );

  const rawExport = JSON.stringify(exportRes.json);
  const tokenHashes = await Promise.all([
    hashSessionToken(token1),
    hashSessionToken(token2),
    hashSessionToken(token3),
  ]);
  for (const forbidden of [
    "password_hash",
    "token_hash",
    "pbkdf2_sha256",
    token1,
    token2,
    token3,
    ...tokenHashes,
  ]) {
    assert.equal(rawExport.includes(forbidden), false);
  }
});

test("account deletion verifies password, purges sessions and data, and allows clean re-registration", async (t) => {
  const harness = createTestHarness(1_700_000_000_000);
  t.after(() => harness.close());

  const regA = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "delete-me@example.com",
      password: "delete-password-123",
      confirm_password: "delete-password-123",
    },
  });
  const tokenA1 = regA.json.token;
  const originalAccountId = regA.json.account.id;

  const loginA2 = await harness.request("POST", "/v1/auth/login", {
    body: { email: "delete-me@example.com", password: "delete-password-123" },
  });
  const tokenA2 = loginA2.json.token;

  const regB = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "keep-me@example.com",
      password: "keep-password-123",
      confirm_password: "keep-password-123",
    },
  });
  const tokenB = regB.json.token;

  await harness.request("POST", "/v1/sync/push", {
    token: tokenA1,
    body: {
      progress: [
        {
          kind: "movie",
          meta_id: "tt555",
          video_id: "tt555",
          title: "Ephemeral",
          poster: null,
          position_ms: 5000,
          duration_ms: 10000,
          watched: false,
          times_watched: 0,
          updated_at_ms: 1_700_000_000_001,
          removed: false,
        },
      ],
      library: [
        {
          kind: "movie",
          meta_id: "tt555",
          title: "Ephemeral",
          poster: null,
          removed: false,
          updated_at_ms: 1_700_000_000_001,
        },
      ],
    },
  });

  await harness.request("PUT", "/v1/sync/progress", {
    token: tokenB,
    body: {
      kind: "movie",
      meta_id: "tt777",
      video_id: "tt777",
      title: "Preserved",
      poster: null,
      position_ms: 1000,
      duration_ms: 2000,
      watched: false,
      times_watched: 0,
      updated_at_ms: 1_700_000_000_001,
      removed: false,
    },
  });

  assert.equal(
    (await harness.request("POST", "/v1/account", { token: tokenA1 })).status,
    405,
  );
  assert.equal(
    (
      await harness.request("DELETE", "/v1/account", {
        body: { password: "delete-password-123" },
      })
    ).status,
    401,
  );
  assert.equal(
    (
      await harness.request("DELETE", "/v1/account", {
        token: tokenA1,
        body: { password: "" },
      })
    ).status,
    400,
  );

  const wrongPass = await harness.request("DELETE", "/v1/account", {
    token: tokenA1,
    body: { password: "wrong-password" },
  });
  assert.equal(wrongPass.status, 401);
  assert.equal(wrongPass.json.error, "Invalid password");

  const deleted = await harness.request("DELETE", "/v1/account", {
    token: tokenA1,
    body: { password: "delete-password-123" },
  });
  assert.equal(deleted.status, 200);
  assert.deepEqual(deleted.json, { ok: true });

  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: tokenA1 })).status,
    401,
  );
  assert.equal(
    (await harness.request("GET", "/v1/auth/me", { token: tokenA2 })).status,
    401,
  );
  assert.equal(
    (
      await harness.request("POST", "/v1/auth/login", {
        body: {
          email: "delete-me@example.com",
          password: "delete-password-123",
        },
      })
    ).status,
    401,
  );

  const pullB = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: tokenB,
  });
  assert.equal(pullB.status, 200);
  assert.equal(pullB.json.progress.length, 1);
  assert.equal(pullB.json.progress[0].video_id, "tt777");

  const rereg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "delete-me@example.com",
      password: "brand-new-password",
      confirm_password: "brand-new-password",
    },
  });
  assert.equal(rereg.status, 201);
  assert.notEqual(rereg.json.account.id, originalAccountId);

  const freshPull = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: rereg.json.token,
  });
  assert.equal(freshPull.status, 200);
  assert.deepEqual(freshPull.json, {
    cursor: 0,
    progress: [],
    library: [],
    lists: [],
    list_items: [],
    release_notifications: [],
    ratings: [],
  });
});

test("live HTTP smoke test for account settings and DELETE endpoints against dev-server.mjs", async (t) => {
  const server = await startDevServer({ port: 0, host: "127.0.0.1" });
  t.after(() => server.close());

  const regRes = await fetch(`${server.baseUrl}/v1/auth/register`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      email: "account-smoke@example.com",
      password: "smoke-password-1",
      confirm_password: "smoke-password-1",
    }),
  });
  assert.equal(regRes.status, 201);
  const { token: token1 } = await regRes.json();

  const loginRes = await fetch(`${server.baseUrl}/v1/auth/login`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      email: "account-smoke@example.com",
      password: "smoke-password-1",
    }),
  });
  assert.equal(loginRes.status, 200);
  const { token: token2 } = await loginRes.json();

  const pushRes = await fetch(`${server.baseUrl}/v1/sync/push`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${token1}`,
    },
    body: JSON.stringify({
      progress: [
        {
          kind: "movie",
          meta_id: "tt888",
          video_id: "tt888",
          title: "HTTP Smoke Movie",
          poster: null,
          position_ms: 90_000,
          duration_ms: 180_000,
          watched: false,
          times_watched: 0,
          updated_at_ms: 1_700_000_000_000,
          removed: false,
        },
      ],
      library: [],
    }),
  });
  assert.equal(pushRes.status, 200);

  const sessionsRes = await fetch(`${server.baseUrl}/v1/auth/sessions`, {
    headers: { Authorization: `Bearer ${token1}` },
  });
  assert.equal(sessionsRes.status, 200);
  const { sessions } = await sessionsRes.json();
  assert.equal(sessions.length, 2);
  const otherSession = sessions.find((s) => !s.current);
  assert.ok(otherSession);

  const revokeOneRes = await fetch(
    `${server.baseUrl}/v1/auth/sessions/${otherSession.id}`,
    {
      method: "DELETE",
      headers: { Authorization: `Bearer ${token1}` },
    },
  );
  assert.equal(revokeOneRes.status, 200);
  assert.deepEqual(await revokeOneRes.json(), {
    ok: true,
    revoked_current: false,
  });

  const revokedCheck = await fetch(`${server.baseUrl}/v1/auth/me`, {
    headers: { Authorization: `Bearer ${token2}` },
  });
  assert.equal(revokedCheck.status, 401);

  const loginRes3 = await fetch(`${server.baseUrl}/v1/auth/login`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      email: "account-smoke@example.com",
      password: "smoke-password-1",
    }),
  });
  assert.equal(loginRes3.status, 200);
  const { token: token3 } = await loginRes3.json();

  const revokeOthersRes = await fetch(`${server.baseUrl}/v1/auth/sessions`, {
    method: "DELETE",
    headers: { Authorization: `Bearer ${token1}` },
  });
  assert.equal(revokeOthersRes.status, 200);
  assert.deepEqual(await revokeOthersRes.json(), {
    ok: true,
    revoked_sessions: 1,
  });

  const revokedBulkCheck = await fetch(`${server.baseUrl}/v1/auth/me`, {
    headers: { Authorization: `Bearer ${token3}` },
  });
  assert.equal(revokedBulkCheck.status, 401);

  const changePwRes = await fetch(`${server.baseUrl}/v1/auth/password`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${token1}`,
    },
    body: JSON.stringify({
      current_password: "smoke-password-1",
      new_password: "smoke-password-2",
      confirm_password: "smoke-password-2",
    }),
  });
  assert.equal(changePwRes.status, 200);
  assert.deepEqual(await changePwRes.json(), { ok: true, revoked_sessions: 0 });

  const clearRes = await fetch(`${server.baseUrl}/v1/sync/history/clear`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token1}` },
  });
  assert.equal(clearRes.status, 200);
  assert.deepEqual(await clearRes.json(), { ok: true, cleared: 1, cursor: 2 });

  const exportRes = await fetch(`${server.baseUrl}/v1/account/export`, {
    headers: { Authorization: `Bearer ${token1}` },
  });
  assert.equal(exportRes.status, 200);
  const exported = await exportRes.json();
  assert.equal(exported.account.email, "account-smoke@example.com");
  assert.equal(exported.active_sessions, 1);
  assert.equal(exported.progress.length, 1);
  assert.equal(exported.progress[0].removed, true);

  const deleteRes = await fetch(`${server.baseUrl}/v1/account`, {
    method: "DELETE",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${token1}`,
    },
    body: JSON.stringify({ password: "smoke-password-2" }),
  });
  assert.equal(deleteRes.status, 200);
  assert.deepEqual(await deleteRes.json(), { ok: true });

  const afterDelete = await fetch(`${server.baseUrl}/v1/auth/me`, {
    headers: { Authorization: `Bearer ${token1}` },
  });
  assert.equal(afterDelete.status, 401);
});

test("atomic batch transactions prevent cursor-ahead-of-write and LWW overwrite races", async (t) => {
  const { d1, close } = createSqliteD1(":memory:");
  t.after(() => close());

  let batchCalls = 0;
  const wrappedD1 = {
    prepare(query) {
      return d1.prepare(query);
    },
    async batch(statements) {
      batchCalls += 1;
      return d1.batch(statements);
    },
  };
  const db = new D1SyncDatabase(wrappedD1);
  await db.createAccount({
    id: "acc_atomic",
    email: "atomic@example.com",
    passwordHash: "hash",
    createdAtMs: 1_000,
  });

  const recordOlder = {
    kind: "movie",
    meta_id: "tt100",
    video_id: "tt100",
    title: "Atomic Movie",
    poster: null,
    position_ms: 100_000,
    duration_ms: 1_800_000,
    watched: false,
    times_watched: 0,
    updated_at_ms: 1_000,
    removed: false,
  };
  const recordNewer = {
    ...recordOlder,
    position_ms: 900_000,
    updated_at_ms: 2_000,
  };

  const [newerRes, olderRes, concurrentPull] = await Promise.all([
    db.upsertProgress("acc_atomic", recordNewer),
    db.upsertProgress("acc_atomic", recordOlder),
    db.pullSince("acc_atomic", 0),
  ]);

  assert.ok(batchCalls >= 3);
  assert.equal(newerRes.applied, true);
  assert.equal(newerRes.cursor, 1);
  assert.equal(olderRes.applied, false);
  assert.equal(olderRes.cursor, 1);
  assert.equal(olderRes.record.position_ms, 900_000);
  assert.equal(olderRes.record.updated_at_ms, 2_000);

  if (concurrentPull.cursor >= 1) {
    assert.equal(concurrentPull.progress.length, 1);
    assert.equal(concurrentPull.progress[0].position_ms, 900_000);
  } else {
    const followUp = await db.pullSince("acc_atomic", concurrentPull.cursor);
    assert.equal(followUp.cursor, 1);
    assert.equal(followUp.progress.length, 1);
    assert.equal(followUp.progress[0].position_ms, 900_000);
  }

  const [libNewer, libOlder] = await Promise.all([
    db.pushBatch(
      "acc_atomic",
      [],
      [
        {
          kind: "series",
          meta_id: "tt200",
          title: "Newer Library Title",
          poster: null,
          removed: false,
          updated_at_ms: 3_000,
        },
      ],
    ),
    db.pushBatch(
      "acc_atomic",
      [],
      [
        {
          kind: "series",
          meta_id: "tt200",
          title: "Stale Library Title",
          poster: null,
          removed: true,
          updated_at_ms: 1_500,
        },
      ],
    ),
  ]);
  assert.equal(libNewer.applied_library, 1);
  assert.equal(libOlder.applied_library, 0);

  const finalPull = await db.pullSince("acc_atomic", 0);
  assert.equal(finalPull.cursor, 2);
  assert.equal(finalPull.library.length, 1);
  assert.equal(finalPull.library[0].title, "Newer Library Title");
  assert.equal(finalPull.library[0].removed, false);
});

test("lists and list_items sync: built-in & custom lists, delta pulls, LWW, and account isolation", async (t) => {
  const harness = createTestHarness(1_700_000_000_000);
  t.after(() => harness.close());

  const regA = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "lists@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const desktopToken = regA.json.token;

  const loginIphone = await harness.request("POST", "/v1/auth/login", {
    body: { email: "lists@example.com", password: "password123" },
  });
  const iphoneToken = loginIphone.json.token;

  const regB = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "other-lists@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const otherToken = regB.json.token;

  const push1 = await harness.request("POST", "/v1/sync/push", {
    token: desktopToken,
    body: {
      progress: [],
      library: [],
      lists: [
        {
          id: "weekend_scifi",
          name: "Weekend Sci-Fi",
          position: 0,
          removed: false,
          updated_at_ms: 10_000,
        },
        {
          id: "anime-2026",
          name: "Anime 2026",
          position: 1,
          removed: false,
          updated_at_ms: 10_001,
        },
      ],
      list_items: [
        {
          list_id: "watch_later",
          kind: "movie",
          meta_id: "tt0133093",
          title: "The Matrix",
          poster: "https://img/matrix.jpg",
          removed: false,
          updated_at_ms: 10_002,
        },
        {
          list_id: "following",
          kind: "series",
          meta_id: "tt0944947",
          title: "Game of Thrones",
          poster: null,
          removed: false,
          updated_at_ms: 10_003,
        },
        {
          list_id: "favorites",
          kind: "movie",
          meta_id: "tt0133093",
          title: "The Matrix",
          poster: "https://img/matrix.jpg",
          removed: false,
          updated_at_ms: 10_004,
        },
        {
          list_id: "weekend_scifi",
          kind: "movie",
          meta_id: "tt1160419",
          title: "Dune",
          poster: "https://img/dune.jpg",
          removed: false,
          updated_at_ms: 10_005,
        },
      ],
    },
  });
  assert.equal(push1.status, 200);
  assert.deepEqual(push1.json, {
    cursor: 6,
    applied_progress: 0,
    applied_library: 0,
    applied_lists: 2,
    applied_list_items: 4,
    applied_release_notifications: 0,
    applied_ratings: 0,
  });

  const iphonePull1 = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: iphoneToken,
  });
  assert.equal(iphonePull1.status, 200);
  assert.equal(iphonePull1.json.cursor, 6);
  assert.deepEqual(
    iphonePull1.json.lists.map((l) => l.id),
    ["weekend_scifi", "anime-2026"],
  );
  assert.deepEqual(
    iphonePull1.json.list_items.map((i) => `${i.list_id}:${i.meta_id}`),
    [
      "watch_later:tt0133093",
      "following:tt0944947",
      "favorites:tt0133093",
      "weekend_scifi:tt1160419",
    ],
  );

  const otherPull = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: otherToken,
  });
  assert.equal(otherPull.status, 200);
  assert.deepEqual(otherPull.json.lists, []);
  assert.deepEqual(otherPull.json.list_items, []);

  const push2 = await harness.request("POST", "/v1/sync/push", {
    token: iphoneToken,
    body: {
      progress: [],
      library: [],
      lists: [
        {
          id: "weekend_scifi",
          name: "Stale Name",
          position: 9,
          removed: false,
          updated_at_ms: 9_999,
        },
        {
          id: "weekend_scifi",
          name: "Classic Sci-Fi",
          position: 2,
          removed: false,
          updated_at_ms: 20_000,
        },
        {
          id: "anime-2026",
          name: "",
          position: 1,
          removed: true,
          updated_at_ms: 20_001,
        },
      ],
      list_items: [
        {
          list_id: "watch_later",
          kind: "movie",
          meta_id: "tt0133093",
          title: "Stale Removal",
          poster: null,
          removed: true,
          updated_at_ms: 10_001,
        },
        {
          list_id: "favorites",
          kind: "movie",
          meta_id: "tt0133093",
          title: "The Matrix",
          poster: "https://img/matrix.jpg",
          removed: true,
          updated_at_ms: 20_002,
        },
      ],
    },
  });
  assert.equal(push2.status, 200);
  assert.deepEqual(push2.json, {
    cursor: 9,
    applied_progress: 0,
    applied_library: 0,
    applied_lists: 2,
    applied_list_items: 1,
    applied_release_notifications: 0,
    applied_ratings: 0,
  });

  const desktopDelta1 = await harness.request("GET", "/v1/sync/pull?since=6", {
    token: desktopToken,
  });
  assert.equal(desktopDelta1.status, 200);
  assert.equal(desktopDelta1.json.cursor, 9);
  assert.deepEqual(desktopDelta1.json.lists, [
    {
      id: "weekend_scifi",
      name: "Classic Sci-Fi",
      position: 2,
      removed: false,
      updated_at_ms: 20_000,
    },
    {
      id: "anime-2026",
      name: "",
      position: 1,
      removed: true,
      updated_at_ms: 20_001,
    },
  ]);
  assert.deepEqual(desktopDelta1.json.list_items, [
    {
      list_id: "favorites",
      kind: "movie",
      meta_id: "tt0133093",
      title: "The Matrix",
      poster: "https://img/matrix.jpg",
      removed: true,
      updated_at_ms: 20_002,
    },
  ]);

  const push3 = await harness.request("POST", "/v1/sync/push", {
    token: desktopToken,
    body: {
      progress: [],
      library: [],
      lists: [
        {
          id: "anime-2026",
          name: "Anime Revived",
          position: -1,
          removed: false,
          updated_at_ms: 30_000,
        },
        {
          id: "weekend_scifi",
          name: "Classic Sci-Fi Tied",
          position: 0,
          removed: false,
          updated_at_ms: 20_000,
        },
      ],
      list_items: [
        {
          list_id: "favorites",
          kind: "movie",
          meta_id: "tt0133093",
          title: "The Matrix",
          poster: "https://img/matrix.jpg",
          removed: false,
          updated_at_ms: 30_001,
        },
      ],
    },
  });
  assert.equal(push3.status, 200);
  assert.deepEqual(push3.json, {
    cursor: 12,
    applied_progress: 0,
    applied_library: 0,
    applied_lists: 2,
    applied_list_items: 1,
    applied_release_notifications: 0,
    applied_ratings: 0,
  });

  const iphoneDelta2 = await harness.request("GET", "/v1/sync/pull?since=9", {
    token: iphoneToken,
  });
  assert.equal(iphoneDelta2.status, 200);
  assert.equal(iphoneDelta2.json.cursor, 12);
  assert.deepEqual(iphoneDelta2.json.lists, [
    {
      id: "anime-2026",
      name: "Anime Revived",
      position: -1,
      removed: false,
      updated_at_ms: 30_000,
    },
    {
      id: "weekend_scifi",
      name: "Classic Sci-Fi Tied",
      position: 0,
      removed: false,
      updated_at_ms: 20_000,
    },
  ]);
  assert.equal(iphoneDelta2.json.list_items.length, 1);
  assert.equal(iphoneDelta2.json.list_items[0].removed, false);

  const emptyDelta = await harness.request("GET", "/v1/sync/pull?since=12", {
    token: iphoneToken,
  });
  assert.equal(emptyDelta.status, 200);
  assert.deepEqual(emptyDelta.json, {
    cursor: 12,
    progress: [],
    library: [],
    lists: [],
    list_items: [],
    release_notifications: [],
    ratings: [],
  });
});

test("lists backward compatibility, validation, export, clear-history preservation, and delete cleanup", async (t) => {
  const startMs = 1_700_000_000_000;
  const harness = createTestHarness(startMs);
  t.after(() => harness.close());

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "compat@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token = reg.json.token;

  const legacyPush = await harness.request("POST", "/v1/sync/push", {
    token,
    body: {
      progress: [
        {
          kind: "movie",
          meta_id: "tt100",
          video_id: "tt100",
          title: "Legacy Movie",
          poster: null,
          position_ms: 60_000,
          duration_ms: 120_000,
          watched: false,
          times_watched: 0,
          updated_at_ms: startMs + 1,
          removed: false,
        },
      ],
      library: [
        {
          kind: "movie",
          meta_id: "tt100",
          title: "Legacy Movie",
          poster: null,
          removed: false,
          updated_at_ms: startMs + 2,
        },
      ],
    },
  });
  assert.equal(legacyPush.status, 200);
  assert.deepEqual(legacyPush.json, {
    cursor: 2,
    applied_progress: 1,
    applied_library: 1,
    applied_lists: 0,
    applied_list_items: 0,
    applied_release_notifications: 0,
    applied_ratings: 0,
  });

  const invalidPayloads = [
    { progress: [], library: [], lists: "not-array" },
    { progress: [], library: [], list_items: {} },
    {
      progress: [],
      library: [],
      lists: [
        {
          id: "bad id!",
          name: "Ok",
          position: 0,
          removed: false,
          updated_at_ms: 1,
        },
      ],
    },
    {
      progress: [],
      library: [],
      lists: [
        {
          id: "a".repeat(65),
          name: "Ok",
          position: 0,
          removed: false,
          updated_at_ms: 1,
        },
      ],
    },
    {
      progress: [],
      library: [],
      lists: [
        {
          id: "valid_id",
          name: "   ",
          position: 0,
          removed: false,
          updated_at_ms: 1,
        },
      ],
    },
    {
      progress: [],
      library: [],
      lists: [
        {
          id: "valid_id",
          name: "x".repeat(121),
          position: 0,
          removed: false,
          updated_at_ms: 1,
        },
      ],
    },
    {
      progress: [],
      library: [],
      lists: [
        {
          id: "valid_id",
          name: "Valid",
          position: 1.5,
          removed: false,
          updated_at_ms: 1,
        },
      ],
    },
    {
      progress: [],
      library: [],
      list_items: [
        {
          list_id: "invalid space",
          kind: "movie",
          meta_id: "tt1",
          title: "T",
          poster: null,
          removed: false,
          updated_at_ms: 1,
        },
      ],
    },
  ];
  for (const body of invalidPayloads) {
    const res = await harness.request("POST", "/v1/sync/push", { token, body });
    assert.equal(res.status, 400);
  }

  const listPush = await harness.request("POST", "/v1/sync/push", {
    token,
    body: {
      progress: [],
      library: [],
      lists: [
        {
          id: "my_picks",
          name: "My Picks",
          position: 0,
          removed: false,
          updated_at_ms: startMs + 3,
        },
      ],
      list_items: [
        {
          list_id: "my_picks",
          kind: "movie",
          meta_id: "tt100",
          title: "Legacy Movie",
          poster: null,
          removed: false,
          updated_at_ms: startMs + 4,
        },
      ],
    },
  });
  assert.equal(listPush.status, 200);
  assert.equal(listPush.json.cursor, 4);

  const clearRes = await harness.request("POST", "/v1/sync/history/clear", {
    token,
  });
  assert.equal(clearRes.status, 200);
  assert.equal(clearRes.json.cleared, 1);

  const exportRes = await harness.request("GET", "/v1/account/export", {
    token,
  });
  assert.equal(exportRes.status, 200);
  assert.deepEqual(exportRes.json.lists, [
    {
      id: "my_picks",
      name: "My Picks",
      position: 0,
      removed: false,
      updated_at_ms: startMs + 3,
    },
  ]);
  assert.deepEqual(exportRes.json.list_items, [
    {
      list_id: "my_picks",
      kind: "movie",
      meta_id: "tt100",
      title: "Legacy Movie",
      poster: null,
      removed: false,
      updated_at_ms: startMs + 4,
    },
  ]);

  const delRes = await harness.request("DELETE", "/v1/account", {
    token,
    body: { password: "password123" },
  });
  assert.equal(delRes.status, 200);

  const rereg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "compat@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  assert.equal(rereg.status, 201);
  const freshPull = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: rereg.json.token,
  });
  assert.equal(freshPull.status, 200);
  assert.deepEqual(freshPull.json, {
    cursor: 0,
    progress: [],
    library: [],
    lists: [],
    list_items: [],
    release_notifications: [],
    ratings: [],
  });
});

test("atomic batch transactions protect lists and list_items LWW and concurrent pull visibility", async (t) => {
  const { d1, close } = createSqliteD1(":memory:");
  t.after(() => close());

  const db = new D1SyncDatabase(d1);
  await db.createAccount({
    id: "acc_lists_atomic",
    email: "lists-atomic@example.com",
    passwordHash: "hash",
    createdAtMs: 1_000,
  });

  const [newerList, olderList, newerItem, olderItem, concurrentPull] =
    await Promise.all([
      db.pushBatch(
        "acc_lists_atomic",
        [],
        [],
        [
          {
            id: "sci_fi",
            name: "Newer Sci-Fi",
            position: 1,
            removed: false,
            updated_at_ms: 5_000,
          },
        ],
        [],
      ),
      db.pushBatch(
        "acc_lists_atomic",
        [],
        [],
        [
          {
            id: "sci_fi",
            name: "Stale Sci-Fi",
            position: 9,
            removed: true,
            updated_at_ms: 2_000,
          },
        ],
        [],
      ),
      db.pushBatch(
        "acc_lists_atomic",
        [],
        [],
        [],
        [
          {
            list_id: "watch_later",
            kind: "movie",
            meta_id: "tt500",
            title: "Newer Item",
            poster: null,
            removed: false,
            updated_at_ms: 6_000,
          },
        ],
      ),
      db.pushBatch(
        "acc_lists_atomic",
        [],
        [],
        [],
        [
          {
            list_id: "watch_later",
            kind: "movie",
            meta_id: "tt500",
            title: "Stale Item",
            poster: null,
            removed: true,
            updated_at_ms: 3_000,
          },
        ],
      ),
      db.pullSince("acc_lists_atomic", 0),
    ]);

  assert.equal(newerList.applied_lists, 1);
  assert.equal(olderList.applied_lists, 0);
  assert.equal(newerItem.applied_list_items, 1);
  assert.equal(olderItem.applied_list_items, 0);

  const followUp = await db.pullSince("acc_lists_atomic", concurrentPull.cursor);
  const allLists = [...concurrentPull.lists, ...followUp.lists];
  const allItems = [...concurrentPull.list_items, ...followUp.list_items];
  assert.equal(followUp.cursor, 2);
  assert.equal(allLists.length, 1);
  assert.equal(allLists[0].name, "Newer Sci-Fi");
  assert.equal(allLists[0].removed, false);
  assert.equal(allItems.length, 1);
  assert.equal(allItems[0].title, "Newer Item");
  assert.equal(allItems[0].removed, false);
});

test("GET /v1/auth/me returns per-session expires_at_ms", async (t) => {
  const startMs = 1_700_000_000_000;
  const harness = createTestHarness(startMs);
  t.after(() => harness.close());

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "me-expiry@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  harness.advanceTime(60_000);
  const login = await harness.request("POST", "/v1/auth/login", {
    body: {
      email: "me-expiry@example.com",
      password: "password123",
    },
  });

  const me1 = await harness.request("GET", "/v1/auth/me", {
    token: reg.json.token,
  });
  const me2 = await harness.request("GET", "/v1/auth/me", {
    token: login.json.token,
  });

  assert.equal(me1.status, 200);
  assert.equal(me2.status, 200);
  assert.equal(me1.json.expires_at_ms, reg.json.expires_at_ms);
  assert.equal(me2.json.expires_at_ms, login.json.expires_at_ms);
  assert.equal(me2.json.expires_at_ms - me1.json.expires_at_ms, 60_000);
});

test("omitted poster field is accepted as null across progress, library, and list_items", async (t) => {
  const harness = createTestHarness();
  t.after(() => harness.close());

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "omitted-poster@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token = reg.json.token;

  const putRes = await harness.request("PUT", "/v1/sync/progress", {
    token,
    body: {
      kind: "movie",
      meta_id: "tt301",
      video_id: "tt301",
      title: "No Poster Progress",
      position_ms: 1000,
      duration_ms: 5000,
      watched: false,
      times_watched: 0,
      updated_at_ms: 10_000,
      removed: false,
    },
  });
  assert.equal(putRes.status, 200);
  assert.equal(putRes.json.record.poster, null);

  const pushRes = await harness.request("POST", "/v1/sync/push", {
    token,
    body: {
      progress: [
        {
          kind: "movie",
          meta_id: "tt302",
          video_id: "tt302",
          title: "Batch No Poster",
          position_ms: 2000,
          duration_ms: 6000,
          watched: false,
          times_watched: 0,
          updated_at_ms: 10_001,
          removed: false,
        },
      ],
      library: [
        {
          kind: "movie",
          meta_id: "tt302",
          title: "Library No Poster",
          removed: false,
          updated_at_ms: 10_002,
        },
      ],
      list_items: [
        {
          list_id: "watch_later",
          kind: "movie",
          meta_id: "tt302",
          title: "List Item No Poster",
          removed: false,
          updated_at_ms: 10_003,
        },
      ],
      release_notifications: [
        {
          kind: "movie",
          meta_id: "tt302",
          title: "Release Notification No Poster",
          removed: false,
          updated_at_ms: 10_004,
        },
      ],
    },
  });
  assert.equal(pushRes.status, 200);
  assert.equal(pushRes.json.applied_progress, 1);
  assert.equal(pushRes.json.applied_library, 1);
  assert.equal(pushRes.json.applied_list_items, 1);
  assert.equal(pushRes.json.applied_release_notifications, 1);

  const pullRes = await harness.request("GET", "/v1/sync/pull?since=0", {
    token,
  });
  assert.equal(pullRes.status, 200);
  assert.equal(pullRes.json.progress[0].poster, null);
  assert.equal(pullRes.json.progress[1].poster, null);
  assert.equal(pullRes.json.library[0].poster, null);
  assert.equal(pullRes.json.list_items[0].poster, null);
  assert.equal(pullRes.json.release_notifications[0].poster, null);

  const badPoster = await harness.request("PUT", "/v1/sync/progress", {
    token,
    body: {
      kind: "movie",
      meta_id: "tt303",
      video_id: "tt303",
      title: "Bad Poster",
      poster: 12345,
      position_ms: 1000,
      duration_ms: 5000,
      watched: false,
      times_watched: 0,
      updated_at_ms: 10_004,
      removed: false,
    },
  });
  assert.equal(badPoster.status, 400);
});

test("dev-server createSqliteD1 bind() is immutable when reusing a prepared statement in batch()", async (t) => {
  const { d1, close } = createSqliteD1(":memory:");
  t.after(() => close());

  const insertAccount = d1.prepare(
    `INSERT INTO accounts (id, email, password_hash, created_at_ms, sync_cursor)
     VALUES (?, ?, ?, ?, 0)`,
  );
  const firstBound = insertAccount.bind("acc-1", "one@example.com", "h1", 100);
  const secondBound = insertAccount.bind("acc-2", "two@example.com", "h2", 200);
  assert.notEqual(firstBound, secondBound);

  await d1.batch([firstBound, secondBound]);

  const rows = await d1
    .prepare(`SELECT id, email FROM accounts ORDER BY id ASC`)
    .all();
  assert.deepEqual(rows.results, [
    { id: "acc-1", email: "one@example.com" },
    { id: "acc-2", email: "two@example.com" },
  ]);
});

test("nested and empty /v1/auth/sessions paths return 404 instead of 400", async (t) => {
  const harness = createTestHarness();
  t.after(() => harness.close());

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "nested-sessions@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token = reg.json.token;

  for (const method of ["DELETE", "GET"]) {
    const nested = await harness.request(
      method,
      "/v1/auth/sessions/foo/bar",
      { token },
    );
    assert.equal(nested.status, 404);
    assert.deepEqual(nested.json, { error: "Not found" });

    const trailingSlash = await harness.request(
      method,
      "/v1/auth/sessions/",
      { token },
    );
    assert.equal(trailingSlash.status, 404);
    assert.deepEqual(trailingSlash.json, { error: "Not found" });
  }
});

test("oversized request bodies (> 16 MiB) return 413 in router and dev-server", async (t) => {
  const { d1, close } = createSqliteD1(":memory:");
  t.after(() => close());
  const db = new D1SyncDatabase(d1);
  const router = createRouter(db);

  const overLimitBytes = 16 * 1024 * 1024 + 1;

  const headerLimitReq = new Request("https://sync.lumenfin.test/v1/auth/login", {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "Content-Length": String(overLimitBytes),
    },
    body: "{}",
  });
  const headerLimitRes = await router(headerLimitReq);
  assert.equal(headerLimitRes.status, 413);
  assert.deepEqual(await headerLimitRes.json(), { error: "Payload too large" });

  const chunkSize = 1024 * 1024;
  let emittedBytes = 0;
  const oversizedStream = new ReadableStream({
    pull(controller) {
      if (emittedBytes >= overLimitBytes) {
        controller.close();
        return;
      }
      const nextSize = Math.min(chunkSize, overLimitBytes - emittedBytes);
      controller.enqueue(new Uint8Array(nextSize).fill(0x61));
      emittedBytes += nextSize;
    },
  });
  const streamLimitReq = new Request("https://sync.lumenfin.test/v1/auth/login", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: oversizedStream,
    duplex: "half",
  });
  const streamLimitRes = await router(streamLimitReq);
  assert.equal(streamLimitRes.status, 413);
  assert.deepEqual(await streamLimitRes.json(), { error: "Payload too large" });

  const server = await startDevServer({ port: 0, host: "127.0.0.1" });
  t.after(() => server.close());

  const oversizedPayload = "x".repeat(overLimitBytes);
  const liveRes = await fetch(`${server.baseUrl}/v1/auth/login`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: oversizedPayload,
  });
  assert.equal(liveRes.status, 413);
  assert.deepEqual(await liveRes.json(), { error: "Payload too large" });
});

test("pushBatch, exportAccountData, deleteOtherSessions, and deleteAccount execute atomically in D1 batch()", async (t) => {
  const { d1, close } = createSqliteD1(":memory:");
  t.after(() => close());

  const counts = { batch: 0, first: 0, all: 0, run: 0 };
  const resetCounts = () => {
    counts.batch = 0;
    counts.first = 0;
    counts.all = 0;
    counts.run = 0;
  };

  const wrapStmt = (inner) => ({
    bind(...values) {
      return wrapStmt(inner.bind(...values));
    },
    async first() {
      counts.first += 1;
      return inner.first();
    },
    async all() {
      counts.all += 1;
      return inner.all();
    },
    async run() {
      counts.run += 1;
      return inner.run();
    },
    _inner: inner,
  });

  const spyD1 = {
    prepare(query) {
      return wrapStmt(d1.prepare(query));
    },
    async batch(statements) {
      counts.batch += 1;
      return d1.batch(statements.map((s) => s._inner ?? s));
    },
  };

  const db = new D1SyncDatabase(spyD1);
  await db.createAccount({
    id: "acc_spy",
    email: "spy@example.com",
    passwordHash: "hash",
    createdAtMs: 1_000,
  });
  await db.createSession({
    tokenHash: "tok_keep",
    accountId: "acc_spy",
    createdAtMs: 1_000,
    expiresAtMs: 100_000,
  });
  await db.createSession({
    tokenHash: "tok_other",
    accountId: "acc_spy",
    createdAtMs: 1_001,
    expiresAtMs: 100_000,
  });
  await db.createSession({
    tokenHash: "tok_expired",
    accountId: "acc_spy",
    createdAtMs: 500,
    expiresAtMs: 1_500,
  });

  resetCounts();
  const pushRes = await db.pushBatch(
    "acc_spy",
    [
      {
        kind: "movie",
        meta_id: "tt1",
        video_id: "tt1",
        title: "M1",
        poster: null,
        position_ms: 100,
        duration_ms: 200,
        watched: false,
        times_watched: 0,
        updated_at_ms: 2_000,
        removed: false,
      },
      {
        kind: "movie",
        meta_id: "tt2",
        video_id: "tt2",
        title: "M2",
        poster: null,
        position_ms: 150,
        duration_ms: 300,
        watched: true,
        times_watched: 1,
        updated_at_ms: 2_001,
        removed: false,
      },
    ],
    [
      {
        kind: "movie",
        meta_id: "tt1",
        title: "M1",
        poster: null,
        removed: false,
        updated_at_ms: 2_002,
      },
    ],
    [
      {
        id: "favs",
        name: "Favs",
        position: 0,
        removed: false,
        updated_at_ms: 2_003,
      },
    ],
    [
      {
        list_id: "favs",
        kind: "movie",
        meta_id: "tt1",
        title: "M1",
        poster: null,
        removed: false,
        updated_at_ms: 2_004,
      },
    ],
    [
      {
        kind: "movie",
        meta_id: "tt1",
        title: "M1",
        poster: null,
        removed: false,
        updated_at_ms: 2_005,
      },
    ],
  );
  assert.deepEqual(counts, { batch: 2, first: 0, all: 0, run: 0 });
  assert.deepEqual(pushRes, {
    cursor: 6,
    applied_progress: 2,
    applied_library: 1,
    applied_lists: 1,
    applied_list_items: 1,
    applied_release_notifications: 1,
    applied_ratings: 0,
  });

  const manyProgress = Array.from({ length: 45 }, (_, index) => ({
    kind: "movie",
    meta_id: `tt_chunk_${index}`,
    video_id: `tt_chunk_${index}`,
    title: `Chunk ${index}`,
    poster: null,
    position_ms: index * 100,
    duration_ms: 10_000,
    watched: false,
    times_watched: 0,
    updated_at_ms: 3_000 + index,
    removed: false,
  }));
  resetCounts();
  const chunkedPush = await db.pushBatch("acc_spy", manyProgress, []);
  assert.deepEqual(counts, { batch: 2, first: 0, all: 0, run: 0 });
  assert.equal(chunkedPush.applied_progress, 45);
  assert.equal(chunkedPush.cursor, 51);

  const largeProgress = Array.from({ length: 1_005 }, (_, index) => ({
    kind: "movie",
    meta_id: `tt_large_${index}`,
    video_id: `tt_large_${index}`,
    title: `Large ${index}`,
    poster: null,
    position_ms: index * 10,
    duration_ms: 10_000,
    watched: false,
    times_watched: 0,
    updated_at_ms: 5_000 + index,
    removed: false,
  }));
  resetCounts();
  const multiChunkPush = await db.pushBatch("acc_spy", largeProgress, []);
  assert.deepEqual(counts, { batch: 3, first: 0, all: 0, run: 0 });
  assert.equal(multiChunkPush.applied_progress, 1_005);
  assert.equal(multiChunkPush.cursor, 1_056);

  resetCounts();
  const revoked = await db.deleteOtherSessions("acc_spy", "tok_keep", 2_000);
  assert.deepEqual(counts, { batch: 1, first: 0, all: 0, run: 0 });
  assert.equal(revoked, 1);

  resetCounts();
  const exported = await db.exportAccountData("acc_spy", 2_000);
  assert.deepEqual(counts, { batch: 1, first: 0, all: 0, run: 0 });
  assert.equal(exported.cursor, 1_056);
  assert.equal(exported.active_sessions, 1);
  assert.equal(exported.progress.length, 1_052);
  assert.equal(exported.library.length, 1);
  assert.equal(exported.lists.length, 1);
  assert.equal(exported.list_items.length, 1);
  assert.equal(exported.release_notifications.length, 1);

  resetCounts();
  await db.deleteAccount("acc_spy");
  assert.deepEqual(counts, { batch: 1, first: 0, all: 0, run: 0 });

  assert.equal(await db.findAccountById("acc_spy"), null);
});

test("pushBatch skips unchanged rows without bumping cursor or running redundant D1 queries", async (t) => {
  const { d1, close } = createSqliteD1(":memory:");
  t.after(() => close());

  let progressRows = 0;
  let totalStatements = 0;
  const countedD1 = {
    prepare(query) {
      return d1.prepare(query);
    },
    async batch(statements) {
      totalStatements += statements.length;
      const results = await d1.batch(statements);
      for (const result of results) {
        progressRows += result.results.filter((row) => "video_id" in row).length;
      }
      return results;
    },
  };
  const db = new D1SyncDatabase(countedD1);
  await db.createAccount({
    id: "acc_noop",
    email: "noop@example.com",
    passwordHash: "hash",
    createdAtMs: 1_000,
  });

  const progressBatch = Array.from({ length: 120 }, (_, i) => ({
    kind: "series",
    meta_id: "tt777",
    video_id: `tt777:1:${i + 1}`,
    title: `Episode ${i + 1}`,
    poster: "https://img/777.jpg",
    position_ms: 1_200_000,
    duration_ms: 1_800_000,
    watched: true,
    times_watched: 1,
    updated_at_ms: 10_000 + i,
    removed: false,
  }));

  const first = await db.pushBatch("acc_noop", progressBatch, [], [], []);
  assert.equal(first.applied_progress, 120);
  assert.equal(first.cursor, 120);

  totalStatements = 0;
  const second = await db.pushBatch(
    "acc_noop",
    progressBatch,
    [],
    [],
    [
      {
        list_id: "watch_later",
        kind: "movie",
        meta_id: "tt999",
        title: "New Watch Later Movie",
        poster: null,
        removed: false,
        updated_at_ms: 50_000,
      },
    ],
  );
  assert.equal(second.applied_progress, 0);
  assert.equal(second.applied_list_items, 1);
  assert.equal(second.cursor, 121);
  assert.ok(
    totalStatements <= 8,
    `expected <= 8 D1 statements for 120 unchanged progress + 1 new list item, got ${totalStatements}`,
  );

  progressRows = 0;
  for (let i = 0; i < progressBatch.length; i += 20) {
    const replay = await db.pushBatch("acc_noop", progressBatch.slice(i, i + 20), []);
    assert.equal(replay.applied_progress, 0);
    assert.equal(replay.cursor, 121);
  }
  assert.equal(progressRows, progressBatch.length);

  const delta = await db.pullSince("acc_noop", 120);
  assert.equal(delta.cursor, 121);
  assert.deepEqual(delta.progress, []);
  assert.equal(delta.list_items.length, 1);
  assert.equal(delta.list_items[0].meta_id, "tt999");

  const original = progressBatch[0];
  const renamed = { ...original, title: "Correction" };
  const older = { ...original, updated_at_ms: original.updated_at_ms - 1 };
  progressRows = 0;
  const tied = await db.pushBatch("acc_noop", [original, renamed, renamed, older], []);
  assert.equal(progressRows, 1);
  assert.equal(tied.applied_progress, 1);
  assert.deepEqual((await db.pullSince("acc_noop", 121)).progress, [renamed]);
});

test("release_notifications sync: enable, update, tombstone disable, re-enable, LWW, dedupe, delta pulls, and account isolation", async (t) => {
  const harness = createTestHarness(1_700_000_000_000);
  t.after(() => harness.close());

  const regA = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "releases@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const desktopToken = regA.json.token;

  const loginIphone = await harness.request("POST", "/v1/auth/login", {
    body: { email: "releases@example.com", password: "password123" },
  });
  const iphoneToken = loginIphone.json.token;

  const regB = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "other-releases@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const otherToken = regB.json.token;

  const subMovie = {
    kind: "movie",
    meta_id: "tt15239678",
    title: "Dune: Part Two",
    poster: "https://img/dune2.jpg",
    removed: false,
    updated_at_ms: 10_000,
  };
  const subSeries = {
    kind: "series",
    meta_id: "tt11198330",
    title: "House of the Dragon",
    poster: null,
    removed: false,
    updated_at_ms: 10_001,
  };

  const push1 = await harness.request("POST", "/v1/sync/push", {
    token: desktopToken,
    body: {
      progress: [],
      library: [],
      release_notifications: [subMovie, subSeries],
    },
  });
  assert.equal(push1.status, 200);
  assert.deepEqual(push1.json, {
    cursor: 2,
    applied_progress: 0,
    applied_library: 0,
    applied_lists: 0,
    applied_list_items: 0,
    applied_release_notifications: 2,
    applied_ratings: 0,
  });

  const iphonePull1 = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: iphoneToken,
  });
  assert.equal(iphonePull1.status, 200);
  assert.equal(iphonePull1.json.cursor, 2);
  assert.deepEqual(iphonePull1.json.release_notifications, [
    subMovie,
    subSeries,
  ]);

  const otherPull = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: otherToken,
  });
  assert.equal(otherPull.status, 200);
  assert.deepEqual(otherPull.json.release_notifications, []);

  const identicalPush = await harness.request("POST", "/v1/sync/push", {
    token: iphoneToken,
    body: {
      progress: [],
      library: [],
      release_notifications: [subMovie, subSeries],
    },
  });
  assert.equal(identicalPush.status, 200);
  assert.deepEqual(identicalPush.json, {
    cursor: 2,
    applied_progress: 0,
    applied_library: 0,
    applied_lists: 0,
    applied_list_items: 0,
    applied_release_notifications: 0,
    applied_ratings: 0,
  });

  const disabledMovie = {
    ...subMovie,
    removed: true,
    updated_at_ms: 20_000,
  };
  const tiedUpdatedSeries = {
    ...subSeries,
    poster: "https://img/hotd.jpg",
    updated_at_ms: 10_001,
  };
  const push2 = await harness.request("POST", "/v1/sync/push", {
    token: iphoneToken,
    body: {
      progress: [],
      library: [],
      release_notifications: [
        {
          ...subMovie,
          title: "Stale Title",
          removed: true,
          updated_at_ms: 9_999,
        },
        disabledMovie,
        tiedUpdatedSeries,
      ],
    },
  });
  assert.equal(push2.status, 200);
  assert.deepEqual(push2.json, {
    cursor: 4,
    applied_progress: 0,
    applied_library: 0,
    applied_lists: 0,
    applied_list_items: 0,
    applied_release_notifications: 2,
    applied_ratings: 0,
  });

  const desktopDelta1 = await harness.request("GET", "/v1/sync/pull?since=2", {
    token: desktopToken,
  });
  assert.equal(desktopDelta1.status, 200);
  assert.equal(desktopDelta1.json.cursor, 4);
  assert.deepEqual(desktopDelta1.json.release_notifications, [
    disabledMovie,
    tiedUpdatedSeries,
  ]);

  const reenabledMovie = {
    ...subMovie,
    removed: false,
    updated_at_ms: 30_000,
  };
  const push3 = await harness.request("POST", "/v1/sync/push", {
    token: desktopToken,
    body: {
      progress: [],
      library: [],
      release_notifications: [reenabledMovie],
    },
  });
  assert.equal(push3.status, 200);
  assert.equal(push3.json.cursor, 5);
  assert.equal(push3.json.applied_release_notifications, 1);

  const iphoneDelta2 = await harness.request("GET", "/v1/sync/pull?since=4", {
    token: iphoneToken,
  });
  assert.equal(iphoneDelta2.status, 200);
  assert.equal(iphoneDelta2.json.cursor, 5);
  assert.deepEqual(iphoneDelta2.json.release_notifications, [reenabledMovie]);

  const emptyDelta = await harness.request("GET", "/v1/sync/pull?since=5", {
    token: iphoneToken,
  });
  assert.equal(emptyDelta.status, 200);
  assert.deepEqual(emptyDelta.json.release_notifications, []);
});

test("release_notifications backward compatibility, validation, clear-history preservation, export, and account deletion", async (t) => {
  const startMs = 1_700_000_000_000;
  const harness = createTestHarness(startMs);
  t.after(() => harness.close());

  const reg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "rel-compat@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token = reg.json.token;

  const legacyPush = await harness.request("POST", "/v1/sync/push", {
    token,
    body: {
      progress: [
        {
          kind: "movie",
          meta_id: "tt100",
          video_id: "tt100",
          title: "Tracked Movie",
          poster: null,
          position_ms: 60_000,
          duration_ms: 120_000,
          watched: false,
          times_watched: 0,
          updated_at_ms: startMs + 1,
          removed: false,
        },
      ],
      library: [],
    },
  });
  assert.equal(legacyPush.status, 200);
  assert.equal(legacyPush.json.applied_release_notifications, 0);
  assert.equal(legacyPush.json.cursor, 1);

  const valid = {
    kind: "movie",
    meta_id: "tt1",
    title: "Movie",
    poster: null,
    removed: false,
    updated_at_ms: 1,
  };
  const invalid = {
    string: "not-array",
    object: {},
    nullEntry: [null],
    emptyKind: [{ ...valid, kind: "" }],
    blankKind: [{ ...valid, kind: "   " }],
    emptyId: [{ ...valid, meta_id: "" }],
    numericTitle: [{ ...valid, title: 123 }],
    numericPoster: [{ ...valid, poster: 42 }],
    stringRemoved: [{ ...valid, removed: "false" }],
    negativeTimestamp: [{ ...valid, updated_at_ms: -1 }],
    fractionalTimestamp: [{ ...valid, updated_at_ms: 1.5 }],
  };
  for (const [name, release_notifications] of Object.entries(invalid)) {
    const body = { progress: [], library: [], release_notifications };
    const res = await harness.request("POST", "/v1/sync/push", { token, body });
    assert.equal(res.status, 400, name);
  }

  const firstSub = {
    kind: "movie",
    meta_id: "tt201",
    title: "Upcoming Alpha",
    poster: "https://img/alpha.jpg",
    removed: false,
    updated_at_ms: startMs + 2,
  };
  const secondSub = {
    kind: "movie",
    meta_id: "tt202",
    title: "Upcoming Beta",
    poster: null,
    removed: false,
    updated_at_ms: startMs + 3,
  };
  const subPush = await harness.request("POST", "/v1/sync/push", {
    token,
    body: {
      progress: [],
      library: [],
      release_notifications: [firstSub, secondSub],
    },
  });
  assert.equal(subPush.status, 200);
  assert.equal(subPush.json.applied_release_notifications, 2);
  assert.equal(subPush.json.cursor, 3);

  const clearRes = await harness.request("POST", "/v1/sync/history/clear", {
    token,
  });
  assert.equal(clearRes.status, 200);
  assert.equal(clearRes.json.cleared, 1);
  assert.equal(clearRes.json.cursor, 4);

  const exportRes = await harness.request("GET", "/v1/account/export", {
    token,
  });
  assert.equal(exportRes.status, 200);
  assert.deepEqual(exportRes.json.release_notifications, [firstSub, secondSub]);

  const delRes = await harness.request("DELETE", "/v1/account", {
    token,
    body: { password: "password123" },
  });
  assert.equal(delRes.status, 200);

  const rereg = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "rel-compat@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  assert.equal(rereg.status, 201);
  const freshPull = await harness.request("GET", "/v1/sync/pull?since=0", {
    token: rereg.json.token,
  });
  assert.equal(freshPull.status, 200);
  assert.deepEqual(freshPull.json.release_notifications, []);
});

test("atomic batch transactions protect release_notifications LWW, concurrent pull visibility, and no-op deduplication", async (t) => {
  const { d1, close } = createSqliteD1(":memory:");
  t.after(() => close());

  let totalStatements = 0;
  const countedD1 = {
    prepare(query) {
      return d1.prepare(query);
    },
    async batch(statements) {
      totalStatements += statements.length;
      return d1.batch(statements);
    },
  };
  const db = new D1SyncDatabase(countedD1);
  await db.createAccount({
    id: "acc_rel_atomic",
    email: "rel-atomic@example.com",
    passwordHash: "hash",
    createdAtMs: 1_000,
  });

  const newerSub = {
    kind: "movie",
    meta_id: "tt900",
    title: "Newer Release",
    poster: "https://img/900.jpg",
    removed: false,
    updated_at_ms: 5_000,
  };
  const staleSub = {
    kind: "movie",
    meta_id: "tt900",
    title: "Stale Release",
    poster: null,
    removed: true,
    updated_at_ms: 2_000,
  };

  const [newerRes, staleRes, concurrentPull] = await Promise.all([
    db.pushBatch("acc_rel_atomic", [], [], [], [], [newerSub]),
    db.pushBatch("acc_rel_atomic", [], [], [], [], [staleSub]),
    db.pullSince("acc_rel_atomic", 0),
  ]);

  assert.equal(newerRes.applied_release_notifications, 1);
  assert.equal(staleRes.applied_release_notifications, 0);

  const followUp = await db.pullSince("acc_rel_atomic", concurrentPull.cursor);
  const allSubs = [
    ...concurrentPull.release_notifications,
    ...followUp.release_notifications,
  ];
  assert.equal(followUp.cursor, 1);
  assert.deepEqual(allSubs, [newerSub]);

  totalStatements = 0;
  const noopRes = await db.pushBatch("acc_rel_atomic", [], [], [], [], [
    newerSub,
  ]);
  assert.equal(noopRes.applied_release_notifications, 0);
  assert.equal(noopRes.cursor, 1);
  assert.equal(totalStatements, 2);
});

test("ratings sync: change, clear, LWW, delta pulls, validation, clear-history preservation, export, and account deletion", async (t) => {
  const harness = createTestHarness(1_700_000_000_000);
  t.after(() => harness.close());
  const credentials = { email: "ratings@example.com", password: "password123" };
  const reg = await harness.request("POST", "/v1/auth/register", {
    body: { ...credentials, confirm_password: "password123" },
  });
  const desktop = reg.json.token;
  const phone = (
    await harness.request("POST", "/v1/auth/login", { body: credentials })
  ).json.token;
  const push = (token, ratings) =>
    harness.request("POST", "/v1/sync/push", {
      token,
      body: { progress: [], library: [], ratings },
    });
  const pull = async (token, since) =>
    (await harness.request("GET", `/v1/sync/pull?since=${since}`, { token }))
      .json;

  const rated = {
    kind: "movie",
    meta_id: "tt1",
    title: "Movie",
    poster: null,
    stars: 4,
    updated_at_ms: 10_000,
  };
  const first = await push(desktop, [rated]);
  assert.equal(first.json.applied_ratings, 1);
  assert.deepEqual((await pull(phone, 0)).ratings, [rated]);
  assert.equal((await push(phone, [rated])).json.applied_ratings, 0);

  const changed = { ...rated, stars: 2, updated_at_ms: 20_000 };
  assert.equal((await push(phone, [changed])).json.applied_ratings, 1);
  assert.equal((await push(desktop, [rated])).json.applied_ratings, 0);
  assert.deepEqual((await pull(desktop, first.json.cursor)).ratings, [changed]);

  const cleared = { ...rated, title: "", stars: null, updated_at_ms: 30_000 };
  assert.equal((await push(desktop, [cleared])).json.applied_ratings, 1);
  await harness.request("POST", "/v1/sync/history/clear", { token: desktop });
  assert.deepEqual((await pull(phone, 0)).ratings, [cleared]);

  const { stars: _stars, ...missingStars } = rated;
  for (const bad of [
    missingStars,
    { ...rated, stars: 0 },
    { ...rated, stars: 6 },
    { ...rated, stars: 2.5 },
    { ...rated, stars: "4" },
    { ...rated, kind: "" },
    null,
  ]) {
    assert.equal((await push(desktop, [bad])).status, 400);
  }

  const exported = await harness.request("GET", "/v1/account/export", {
    token: desktop,
  });
  assert.deepEqual(exported.json.ratings, [cleared]);
  const removed = await harness.request("DELETE", "/v1/account", {
    token: desktop,
    body: { password: "password123" },
  });
  assert.equal(removed.status, 200);
  const again = await harness.request("POST", "/v1/auth/register", {
    body: { ...credentials, confirm_password: "password123" },
  });
  assert.deepEqual((await pull(again.json.token, 0)).ratings, []);
});

test("GET /v1/sync/pull short-circuits idle polls without running pullSince batch", async (t) => {
  const { d1, close } = createSqliteD1(":memory:");
  t.after(() => close());

  const counts = { batch: 0, first: 0, all: 0, run: 0 };
  const resetCounts = () => {
    counts.batch = 0;
    counts.first = 0;
    counts.all = 0;
    counts.run = 0;
  };
  const wrapStmt = (inner) => ({
    bind(...values) {
      return wrapStmt(inner.bind(...values));
    },
    async first() {
      counts.first += 1;
      return inner.first();
    },
    async all() {
      counts.all += 1;
      return inner.all();
    },
    async run() {
      counts.run += 1;
      return inner.run();
    },
    _inner: inner,
  });
  const spyD1 = {
    prepare(query) {
      return wrapStmt(d1.prepare(query));
    },
    async batch(statements) {
      counts.batch += 1;
      return d1.batch(statements.map((s) => s._inner ?? s));
    },
  };

  const db = new D1SyncDatabase(spyD1);
  const router = createRouter(db, () => 1_700_000_000_000);
  const req = async (method, path, { body, token } = {}) => {
    const headers = new Headers();
    if (body !== undefined) headers.set("Content-Type", "application/json");
    if (token !== undefined) headers.set("Authorization", `Bearer ${token}`);
    const res = await router(
      new Request(`https://sync.lumenfin.test${path}`, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
      }),
    );
    return { status: res.status, json: await res.json() };
  };

  const reg = await req("POST", "/v1/auth/register", {
    body: {
      email: "idle-poll@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const token = reg.json.token;

  resetCounts();
  const freshPull = await req("GET", "/v1/sync/pull?since=0", { token });
  assert.equal(freshPull.status, 200);
  assert.equal(freshPull.json.cursor, 0);
  assert.deepEqual(counts, { batch: 0, first: 1, all: 0, run: 0 });

  await req("PUT", "/v1/sync/progress", {
    token,
    body: {
      kind: "movie",
      meta_id: "tt1",
      video_id: "tt1",
      title: "Movie",
      poster: null,
      position_ms: 100,
      duration_ms: 200,
      watched: false,
      times_watched: 0,
      updated_at_ms: 10_000,
      removed: false,
    },
  });

  resetCounts();
  const catchupPull = await req("GET", "/v1/sync/pull?since=0", { token });
  assert.equal(catchupPull.status, 200);
  assert.equal(catchupPull.json.cursor, 1);
  assert.equal(catchupPull.json.progress.length, 1);
  assert.deepEqual(counts, { batch: 1, first: 1, all: 0, run: 0 });

  resetCounts();
  const idlePull = await req("GET", "/v1/sync/pull?since=1", { token });
  assert.equal(idlePull.status, 200);
  assert.deepEqual(idlePull.json, {
    cursor: 1,
    progress: [],
    library: [],
    lists: [],
    list_items: [],
    release_notifications: [],
    ratings: [],
  });
  assert.deepEqual(counts, { batch: 0, first: 1, all: 0, run: 0 });

  resetCounts();
  const aheadPull = await req("GET", "/v1/sync/pull?since=99", { token });
  assert.equal(aheadPull.status, 200);
  assert.equal(aheadPull.json.cursor, 1);
  assert.deepEqual(counts, { batch: 0, first: 1, all: 0, run: 0 });

  const me = await req("GET", "/v1/auth/me", { token });
  assert.equal("sync_cursor" in me.json, false);
});

test("pushBatch deduplicates duplicate keys, survives concurrent LWW races, and preserves unique server_seq", async (t) => {
  const { d1, close } = createSqliteD1(":memory:");
  t.after(() => close());

  const db = new D1SyncDatabase(d1);
  await db.createAccount({
    id: "acc_dedupe",
    email: "dedupe@example.com",
    passwordHash: "hash",
    createdAtMs: 1_000,
  });

  const makeProg = (id, pos, ts, title = `T-${id}`) => ({
    kind: "movie",
    meta_id: id,
    video_id: id,
    title,
    poster: null,
    position_ms: pos,
    duration_ms: 10_000,
    watched: false,
    times_watched: 0,
    updated_at_ms: ts,
    removed: false,
  });

  const first = await db.pushBatch(
    "acc_dedupe",
    [
      makeProg("m1", 100, 1_000, "v1"),
      makeProg("m1", 300, 3_000, "v3"),
      makeProg("m1", 200, 2_000, "v2-stale"),
      makeProg("m2", 500, 2_000, "tied-a"),
      makeProg("m2", 600, 2_000, "tied-b"),
    ],
    [],
  );
  assert.equal(first.applied_progress, 2);
  assert.equal(first.cursor, 2);

  const retryWithOverlap = await db.pushBatch(
    "acc_dedupe",
    [
      makeProg("m1", 300, 3_000, "v3"),
      makeProg("m2", 600, 2_000, "tied-b"),
      makeProg("m3", 700, 4_000, "new-m3"),
    ],
    [],
  );
  assert.equal(retryWithOverlap.applied_progress, 1);
  assert.equal(retryWithOverlap.cursor, 3);

  let batchIdx = 0;
  const pausedD1 = {
    prepare: (q) => d1.prepare(q),
    async batch(statements) {
      batchIdx += 1;
      if (batchIdx === 2) {
        await db.upsertProgress(
          "acc_dedupe",
          makeProg("m4", 9_999, 9_000, "concurrent-winner"),
        );
      }
      return d1.batch(statements);
    },
  };
  const racingDb = new D1SyncDatabase(pausedD1);
  const raced = await racingDb.pushBatch(
    "acc_dedupe",
    [
      makeProg("m4", 111, 5_000, "stale-loser"),
      makeProg("m5", 222, 5_000, "clean-winner"),
    ],
    [],
  );
  assert.equal(raced.applied_progress, 1);
  assert.equal(raced.cursor, 5);

  const pulled = await db.pullSince("acc_dedupe", 0);
  assert.equal(pulled.cursor, 5);
  const byId = new Map(pulled.progress.map((r) => [r.video_id, r]));
  assert.equal(byId.get("m1").title, "v3");
  assert.equal(byId.get("m2").title, "tied-b");
  assert.equal(byId.get("m3").title, "new-m3");
  assert.equal(byId.get("m4").title, "concurrent-winner");
  assert.equal(byId.get("m5").title, "clean-winner");

  const seqRows = (
    await d1
      .prepare(
        `SELECT server_seq FROM progress WHERE account_id = ? ORDER BY server_seq ASC`,
      )
      .bind("acc_dedupe")
      .all()
  ).results;
  assert.deepEqual(
    seqRows.map((r) => r.server_seq),
    [1, 2, 3, 4, 5],
  );
});
