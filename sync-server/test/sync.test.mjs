import assert from "node:assert/strict";
import test from "node:test";

import { createSqliteD1, startDevServer } from "../dev-server.mjs";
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
  assert.deepEqual(me.json, { account: reg.json.account });

  const logout = await harness.request("POST", "/v1/auth/logout", {
    token: login.json.token,
  });
  assert.equal(logout.status, 200);
  assert.deepEqual(logout.json, { ok: true });

  const meAfterLogout = await harness.request("GET", "/v1/auth/me", {
    token: login.json.token,
  });
  assert.equal(meAfterLogout.status, 401);

  // Original registration token still works until expiry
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

  // Stale write must be rejected without incrementing cursor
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

  // Newer write must be accepted and increment cursor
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

  // Second account to verify strict data isolation
  const regB = await harness.request("POST", "/v1/auth/register", {
    body: {
      email: "other@example.com",
      password: "password123",
      confirm_password: "password123",
    },
  });
  const otherToken = regB.json.token;

  // Desktop pushes initial progress + library batch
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

  // iPhone pulls since=0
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

  // iPhone pulls again since=2 -> empty delta
  const iphonePullEmpty = await harness.request(
    "GET",
    "/v1/sync/pull?since=2",
    { token: iphoneToken },
  );
  assert.equal(iphonePullEmpty.status, 200);
  assert.equal(iphonePullEmpty.json.cursor, 2);
  assert.deepEqual(iphonePullEmpty.json.progress, []);
  assert.deepEqual(iphonePullEmpty.json.library, []);

  // iPhone watches 15s more and pushes stale library + newer progress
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

  // Desktop pulls delta since=2 -> only sees updated progress, not unchanged library
  const desktopDelta = await harness.request("GET", "/v1/sync/pull?since=2", {
    token: desktopToken,
  });
  assert.equal(desktopDelta.status, 200);
  assert.equal(desktopDelta.json.cursor, 3);
  assert.equal(desktopDelta.json.progress.length, 1);
  assert.equal(desktopDelta.json.progress[0].position_ms, 1_785_000);
  assert.equal(desktopDelta.json.progress[0].watched, false);
  assert.deepEqual(desktopDelta.json.library, []);

  // Other account sees nothing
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
