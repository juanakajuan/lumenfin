import {
  SESSION_TTL_MS,
  generateAccountId,
  generateSessionToken,
  hashPassword,
  hashSessionToken,
  publicSessionId,
  verifyPassword,
} from "./auth.ts";
import { D1SyncDatabase, type SyncDatabase } from "./db.ts";
import {
  parseChangePasswordRequest,
  parseDeleteAccountRequest,
  parseLoginRequest,
  parseProgressRecord,
  parsePushRequest,
  parseRegisterRequest,
  parseSessionId,
  parseSinceCursor,
  type AccountPublic,
  type AuthSessionResponse,
  type ChangePasswordResponse,
  type D1DatabaseLike,
  type ParseResult,
  type RevokeSessionResponse,
  type RevokeSessionsResponse,
  type SessionInfo,
  type SessionsListResponse,
} from "./types.ts";

export interface WorkerEnv {
  readonly DB: D1DatabaseLike;
}

const CORS_HEADERS: Record<string, string> = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, POST, PUT, DELETE, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, Authorization",
  "Access-Control-Max-Age": "86400",
};

const SESSIONS_PATH_PREFIX = "/v1/auth/sessions/";

function jsonResponse(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: {
      "Content-Type": "application/json",
      ...CORS_HEADERS,
    },
  });
}

function errorResponse(error: string, status: number): Response {
  return jsonResponse({ error }, status);
}

async function readJsonBody(request: Request): Promise<ParseResult<unknown>> {
  let raw: string;
  try {
    raw = await request.text();
  } catch {
    return { ok: false, error: "failed to read request body" };
  }
  if (raw.trim().length === 0) {
    return { ok: false, error: "request body is required" };
  }
  try {
    const parsed: unknown = JSON.parse(raw);
    return { ok: true, value: parsed };
  } catch {
    return { ok: false, error: "invalid JSON body" };
  }
}

function extractBearerToken(request: Request): string | null {
  const header = request.headers.get("Authorization");
  if (header === null) {
    return null;
  }
  const match = /^Bearer\s+(\S+)$/i.exec(header.trim());
  if (match === null || match[1] === undefined) {
    return null;
  }
  return match[1];
}

interface AuthenticatedContext {
  readonly account: AccountPublic;
  readonly tokenHash: string;
}

async function authenticate(
  request: Request,
  db: SyncDatabase,
  nowMs: number,
): Promise<AuthenticatedContext | null> {
  const token = extractBearerToken(request);
  if (token === null) {
    return null;
  }
  const tokenHash = await hashSessionToken(token);
  const account = await db.findSessionAccount(tokenHash, nowMs);
  if (account === null) {
    return null;
  }
  return { account, tokenHash };
}

async function issueSession(
  db: SyncDatabase,
  account: AccountPublic,
  nowMs: number,
): Promise<AuthSessionResponse> {
  const token = generateSessionToken();
  const tokenHash = await hashSessionToken(token);
  const expiresAtMs = nowMs + SESSION_TTL_MS;
  await db.createSession({
    tokenHash,
    accountId: account.id,
    createdAtMs: nowMs,
    expiresAtMs,
  });
  return {
    account,
    token,
    expires_at_ms: expiresAtMs,
  };
}

export function createRouter(
  db: SyncDatabase,
  clock: () => number = () => Date.now(),
): (request: Request) => Promise<Response> {
  return async (request: Request): Promise<Response> => {
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: CORS_HEADERS });
    }

    const url = new URL(request.url);
    const path = url.pathname;
    const method = request.method.toUpperCase();

    if (path === "/v1/health") {
      if (method !== "GET") {
        return errorResponse("Method not allowed", 405);
      }
      return jsonResponse({ ok: true, service: "lumenfin-sync" }, 200);
    }

    if (path === "/v1/auth/register") {
      if (method !== "POST") {
        return errorResponse("Method not allowed", 405);
      }
      const json = await readJsonBody(request);
      if (!json.ok) {
        return errorResponse(json.error, 400);
      }
      const parsed = parseRegisterRequest(json.value);
      if (!parsed.ok) {
        return errorResponse(parsed.error, 400);
      }
      const nowMs = clock();
      const passwordHash = await hashPassword(parsed.value.password);
      const created = await db.createAccount({
        id: generateAccountId(),
        email: parsed.value.email,
        passwordHash,
        createdAtMs: nowMs,
      });
      if (!created.ok) {
        return errorResponse("Email is already registered", 409);
      }
      const session = await issueSession(db, created.account, nowMs);
      return jsonResponse(session, 201);
    }

    if (path === "/v1/auth/login") {
      if (method !== "POST") {
        return errorResponse("Method not allowed", 405);
      }
      const json = await readJsonBody(request);
      if (!json.ok) {
        return errorResponse(json.error, 400);
      }
      const parsed = parseLoginRequest(json.value);
      if (!parsed.ok) {
        return errorResponse(parsed.error, 400);
      }
      const account = await db.findAccountByEmail(parsed.value.email);
      if (account === null) {
        return errorResponse("Invalid email or password", 401);
      }
      const valid = await verifyPassword(
        parsed.value.password,
        account.password_hash,
      );
      if (!valid) {
        return errorResponse("Invalid email or password", 401);
      }
      const nowMs = clock();
      const publicAccount: AccountPublic = {
        id: account.id,
        email: account.email,
        created_at_ms: account.created_at_ms,
      };
      const session = await issueSession(db, publicAccount, nowMs);
      return jsonResponse(session, 200);
    }

    if (path === "/v1/auth/logout") {
      if (method !== "POST") {
        return errorResponse("Method not allowed", 405);
      }
      const auth = await authenticate(request, db, clock());
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      await db.deleteSession(auth.tokenHash);
      return jsonResponse({ ok: true }, 200);
    }

    if (path === "/v1/auth/me") {
      if (method !== "GET") {
        return errorResponse("Method not allowed", 405);
      }
      const auth = await authenticate(request, db, clock());
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      return jsonResponse({ account: auth.account }, 200);
    }

    if (path === "/v1/auth/password") {
      if (method !== "POST") {
        return errorResponse("Method not allowed", 405);
      }
      const nowMs = clock();
      const auth = await authenticate(request, db, nowMs);
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      const json = await readJsonBody(request);
      if (!json.ok) {
        return errorResponse(json.error, 400);
      }
      const parsed = parseChangePasswordRequest(json.value);
      if (!parsed.ok) {
        return errorResponse(parsed.error, 400);
      }
      const account = await db.findAccountById(auth.account.id);
      if (account === null) {
        return errorResponse("Unauthorized", 401);
      }
      const valid = await verifyPassword(
        parsed.value.current_password,
        account.password_hash,
      );
      if (!valid) {
        return errorResponse("Current password is incorrect", 401);
      }
      const nextPasswordHash = await hashPassword(parsed.value.new_password);
      await db.updateAccountPassword(account.id, nextPasswordHash);
      const revokedSessions = parsed.value.revoke_other_sessions
        ? await db.deleteOtherSessions(account.id, auth.tokenHash, nowMs)
        : 0;
      const response: ChangePasswordResponse = {
        ok: true,
        revoked_sessions: revokedSessions,
      };
      return jsonResponse(response, 200);
    }

    if (path === "/v1/auth/sessions") {
      if (method !== "GET" && method !== "DELETE") {
        return errorResponse("Method not allowed", 405);
      }
      const nowMs = clock();
      const auth = await authenticate(request, db, nowMs);
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      if (method === "GET") {
        const active = await db.listActiveSessions(auth.account.id, nowMs);
        const sessions: SessionInfo[] = await Promise.all(
          active.map(async (row) => ({
            id: await publicSessionId(row.token_hash),
            created_at_ms: row.created_at_ms,
            expires_at_ms: row.expires_at_ms,
            current: row.token_hash === auth.tokenHash,
          })),
        );
        const response: SessionsListResponse = { sessions };
        return jsonResponse(response, 200);
      }
      const revokedSessions = await db.deleteOtherSessions(
        auth.account.id,
        auth.tokenHash,
        nowMs,
      );
      const response: RevokeSessionsResponse = {
        ok: true,
        revoked_sessions: revokedSessions,
      };
      return jsonResponse(response, 200);
    }

    if (path.startsWith(SESSIONS_PATH_PREFIX)) {
      if (method !== "DELETE") {
        return errorResponse("Method not allowed", 405);
      }
      const nowMs = clock();
      const auth = await authenticate(request, db, nowMs);
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      const rawSessionId = path.slice(SESSIONS_PATH_PREFIX.length);
      const parsedId = parseSessionId(rawSessionId);
      if (!parsedId.ok) {
        return errorResponse(parsedId.error, 400);
      }
      const active = await db.listActiveSessions(auth.account.id, nowMs);
      let matchedTokenHash: string | null = null;
      for (const row of active) {
        if ((await publicSessionId(row.token_hash)) === parsedId.value) {
          matchedTokenHash = row.token_hash;
          break;
        }
      }
      if (matchedTokenHash === null) {
        return errorResponse("Session not found", 404);
      }
      const deleted = await db.deleteSessionForAccount(
        auth.account.id,
        matchedTokenHash,
      );
      if (!deleted) {
        return errorResponse("Session not found", 404);
      }
      const response: RevokeSessionResponse = {
        ok: true,
        revoked_current: matchedTokenHash === auth.tokenHash,
      };
      return jsonResponse(response, 200);
    }

    if (path === "/v1/sync/progress") {
      if (method !== "PUT") {
        return errorResponse("Method not allowed", 405);
      }
      const auth = await authenticate(request, db, clock());
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      const json = await readJsonBody(request);
      if (!json.ok) {
        return errorResponse(json.error, 400);
      }
      const parsed = parseProgressRecord(json.value);
      if (!parsed.ok) {
        return errorResponse(parsed.error, 400);
      }
      const result = await db.upsertProgress(auth.account.id, parsed.value);
      return jsonResponse(result, 200);
    }

    if (path === "/v1/sync/push") {
      if (method !== "POST") {
        return errorResponse("Method not allowed", 405);
      }
      const auth = await authenticate(request, db, clock());
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      const json = await readJsonBody(request);
      if (!json.ok) {
        return errorResponse(json.error, 400);
      }
      const parsed = parsePushRequest(json.value);
      if (!parsed.ok) {
        return errorResponse(parsed.error, 400);
      }
      const result = await db.pushBatch(
        auth.account.id,
        parsed.value.progress,
        parsed.value.library,
        parsed.value.lists,
        parsed.value.list_items,
        parsed.value.release_notifications,
      );
      return jsonResponse(result, 200);
    }

    if (path === "/v1/sync/pull") {
      if (method !== "GET") {
        return errorResponse("Method not allowed", 405);
      }
      const auth = await authenticate(request, db, clock());
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      const since = parseSinceCursor(url.searchParams.get("since"));
      if (!since.ok) {
        return errorResponse(since.error, 400);
      }
      const result = await db.pullSince(auth.account.id, since.value);
      return jsonResponse(result, 200);
    }

    if (path === "/v1/sync/history/clear") {
      if (method !== "POST") {
        return errorResponse("Method not allowed", 405);
      }
      const nowMs = clock();
      const auth = await authenticate(request, db, nowMs);
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      const result = await db.clearProgressHistory(auth.account.id, nowMs);
      return jsonResponse(result, 200);
    }

    if (path === "/v1/account/export") {
      if (method !== "GET") {
        return errorResponse("Method not allowed", 405);
      }
      const nowMs = clock();
      const auth = await authenticate(request, db, nowMs);
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      const exported = await db.exportAccountData(auth.account.id, nowMs);
      return jsonResponse(exported, 200);
    }

    if (path === "/v1/account") {
      if (method !== "DELETE") {
        return errorResponse("Method not allowed", 405);
      }
      const auth = await authenticate(request, db, clock());
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      const json = await readJsonBody(request);
      if (!json.ok) {
        return errorResponse(json.error, 400);
      }
      const parsed = parseDeleteAccountRequest(json.value);
      if (!parsed.ok) {
        return errorResponse(parsed.error, 400);
      }
      const account = await db.findAccountById(auth.account.id);
      if (account === null) {
        return errorResponse("Unauthorized", 401);
      }
      const valid = await verifyPassword(
        parsed.value.password,
        account.password_hash,
      );
      if (!valid) {
        return errorResponse("Invalid password", 401);
      }
      await db.deleteAccount(account.id);
      return jsonResponse({ ok: true }, 200);
    }

    return errorResponse("Not found", 404);
  };
}

export default {
  async fetch(request: Request, env: WorkerEnv): Promise<Response> {
    const db = new D1SyncDatabase(env.DB);
    const router = createRouter(db);
    return router(request);
  },
};
