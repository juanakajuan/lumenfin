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
  type D1DatabaseLike,
  type ParseResult,
  type PullResponse,
  type RevokeSessionResponse,
  type RevokeSessionsResponse,
  type SessionAccount,
  type SessionInfo,
  type SessionsListResponse,
} from "./types.ts";

export interface WorkerEnv {
  readonly DB: D1DatabaseLike;
}

export const MAX_BODY_BYTES = 16 * 1024 * 1024;

export const CORS_HEADERS: Record<string, string> = {
  "Access-Control-Allow-Origin": "*",
  "Access-Control-Allow-Methods": "GET, POST, PUT, DELETE, OPTIONS",
  "Access-Control-Allow-Headers": "Content-Type, Authorization",
  "Access-Control-Max-Age": "86400",
};

const SESSION_BY_ID_PATTERN = /^\/v1\/auth\/sessions\/([^/]+)$/;

type HttpMethod = "GET" | "POST" | "PUT" | "DELETE";

type ReadJsonResult =
  | { readonly ok: true; readonly value: unknown }
  | { readonly ok: false; readonly status: 400 | 413; readonly error: string };

interface AuthenticatedContext {
  readonly account: AccountPublic;
  readonly tokenHash: string;
  readonly expiresAtMs: number;
  readonly syncCursor: number;
}

interface RouteContext {
  readonly request: Request;
  readonly url: URL;
  readonly params: readonly string[];
  readonly nowMs: number;
}

type RouteHandler = (ctx: RouteContext) => Promise<Response> | Response;

interface Route {
  readonly method: HttpMethod;
  readonly path: string | RegExp;
  readonly handler: RouteHandler;
}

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

async function readJsonBody(request: Request): Promise<ReadJsonResult> {
  const contentLengthHeader = request.headers.get("Content-Length");
  if (contentLengthHeader !== null) {
    const contentLength = Number(contentLengthHeader);
    if (Number.isFinite(contentLength) && contentLength > MAX_BODY_BYTES) {
      return { ok: false, status: 413, error: "Payload too large" };
    }
  }
  if (request.body === null) {
    return { ok: false, status: 400, error: "request body is required" };
  }

  const reader = request.body.getReader();
  const chunks: Uint8Array[] = [];
  let totalBytes = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) {
        break;
      }
      totalBytes += value.byteLength;
      if (totalBytes > MAX_BODY_BYTES) {
        await reader.cancel().catch(() => {});
        return { ok: false, status: 413, error: "Payload too large" };
      }
      chunks.push(value);
    }
  } catch {
    return { ok: false, status: 400, error: "failed to read request body" };
  }

  if (totalBytes === 0) {
    return { ok: false, status: 400, error: "request body is required" };
  }

  const combined = new Uint8Array(totalBytes);
  let offset = 0;
  for (const chunk of chunks) {
    combined.set(chunk, offset);
    offset += chunk.byteLength;
  }
  const raw = new TextDecoder().decode(combined);
  if (raw.trim().length === 0) {
    return { ok: false, status: 400, error: "request body is required" };
  }
  try {
    const parsed: unknown = JSON.parse(raw);
    return { ok: true, value: parsed };
  } catch {
    return { ok: false, status: 400, error: "invalid JSON body" };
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
  const sessionAccount = await db.findSessionAccount(tokenHash, nowMs);
  if (sessionAccount === null) {
    return null;
  }
  return {
    account: sessionAccount.account,
    tokenHash,
    expiresAtMs: sessionAccount.expires_at_ms,
    syncCursor: sessionAccount.sync_cursor,
  };
}

function emptyPullResponse(cursor: number): PullResponse {
  return {
    cursor,
    progress: [],
    library: [],
    lists: [],
    list_items: [],
    release_notifications: [],
    ratings: [],
  };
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

function matchPath(
  pattern: string | RegExp,
  path: string,
): readonly string[] | null {
  if (typeof pattern === "string") {
    return pattern === path ? [] : null;
  }
  const match = pattern.exec(path);
  return match === null ? null : match.slice(1);
}

export function createRouter(
  db: SyncDatabase,
  clock: () => number = () => Date.now(),
): (request: Request) => Promise<Response> {
  const authed = (
    handler: (
      ctx: RouteContext,
      auth: AuthenticatedContext,
    ) => Promise<Response> | Response,
  ): RouteHandler => {
    return async (ctx) => {
      const auth = await authenticate(ctx.request, db, ctx.nowMs);
      if (auth === null) {
        return errorResponse("Unauthorized", 401);
      }
      return handler(ctx, auth);
    };
  };

  const withJsonBody = <TBody, TExtra extends readonly unknown[]>(
    parse: (input: unknown) => ParseResult<TBody>,
    handler: (
      ctx: RouteContext,
      body: TBody,
      ...extra: TExtra
    ) => Promise<Response> | Response,
  ): ((ctx: RouteContext, ...extra: TExtra) => Promise<Response>) => {
    return async (ctx, ...extra) => {
      const json = await readJsonBody(ctx.request);
      if (!json.ok) {
        return errorResponse(json.error, json.status);
      }
      const parsed = parse(json.value);
      if (!parsed.ok) {
        return errorResponse(parsed.error, 400);
      }
      return handler(ctx, parsed.value, ...extra);
    };
  };

  const routes: readonly Route[] = [
    {
      method: "GET",
      path: "/v1/health",
      handler: () => jsonResponse({ ok: true, service: "lumenfin-sync" }, 200),
    },
    {
      method: "POST",
      path: "/v1/auth/register",
      handler: withJsonBody(parseRegisterRequest, async (ctx, body) => {
        const passwordHash = await hashPassword(body.password);
        const created = await db.createAccount({
          id: generateAccountId(),
          email: body.email,
          passwordHash,
          createdAtMs: ctx.nowMs,
        });
        if (!created.ok) {
          return errorResponse("Email is already registered", 409);
        }
        const session = await issueSession(db, created.account, ctx.nowMs);
        return jsonResponse(session, 201);
      }),
    },
    {
      method: "POST",
      path: "/v1/auth/login",
      handler: withJsonBody(parseLoginRequest, async (ctx, body) => {
        const account = await db.findAccountByEmail(body.email);
        if (account === null) {
          return errorResponse("Invalid email or password", 401);
        }
        const valid = await verifyPassword(body.password, account.password_hash);
        if (!valid) {
          return errorResponse("Invalid email or password", 401);
        }
        const publicAccount: AccountPublic = {
          id: account.id,
          email: account.email,
          created_at_ms: account.created_at_ms,
        };
        const session = await issueSession(db, publicAccount, ctx.nowMs);
        return jsonResponse(session, 200);
      }),
    },
    {
      method: "POST",
      path: "/v1/auth/logout",
      handler: authed(async (_ctx, auth) => {
        await db.deleteSession(auth.tokenHash);
        return jsonResponse({ ok: true }, 200);
      }),
    },
    {
      method: "GET",
      path: "/v1/auth/me",
      handler: authed((_ctx, auth) => {
        const response: SessionAccount = {
          account: auth.account,
          expires_at_ms: auth.expiresAtMs,
        };
        return jsonResponse(response, 200);
      }),
    },
    {
      method: "POST",
      path: "/v1/auth/password",
      handler: authed(
        withJsonBody(parseChangePasswordRequest, async (ctx, body, auth) => {
          const account = await db.findAccountById(auth.account.id);
          if (account === null) {
            return errorResponse("Unauthorized", 401);
          }
          const valid = await verifyPassword(
            body.current_password,
            account.password_hash,
          );
          if (!valid) {
            return errorResponse("Current password is incorrect", 401);
          }
          const nextPasswordHash = await hashPassword(body.new_password);
          await db.updateAccountPassword(account.id, nextPasswordHash);
          const revokedSessions = body.revoke_other_sessions
            ? await db.deleteOtherSessions(account.id, auth.tokenHash, ctx.nowMs)
            : 0;
          const response: RevokeSessionsResponse = {
            ok: true,
            revoked_sessions: revokedSessions,
          };
          return jsonResponse(response, 200);
        }),
      ),
    },
    {
      method: "GET",
      path: "/v1/auth/sessions",
      handler: authed(async (ctx, auth) => {
        const active = await db.listActiveSessions(auth.account.id, ctx.nowMs);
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
      }),
    },
    {
      method: "DELETE",
      path: "/v1/auth/sessions",
      handler: authed(async (ctx, auth) => {
        const revokedSessions = await db.deleteOtherSessions(
          auth.account.id,
          auth.tokenHash,
          ctx.nowMs,
        );
        const response: RevokeSessionsResponse = {
          ok: true,
          revoked_sessions: revokedSessions,
        };
        return jsonResponse(response, 200);
      }),
    },
    {
      method: "DELETE",
      path: SESSION_BY_ID_PATTERN,
      handler: authed(async (ctx, auth) => {
        const rawSessionId = ctx.params[0] ?? "";
        const parsedId = parseSessionId(rawSessionId);
        if (!parsedId.ok) {
          return errorResponse(parsedId.error, 400);
        }
        const active = await db.listActiveSessions(auth.account.id, ctx.nowMs);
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
      }),
    },
    {
      method: "PUT",
      path: "/v1/sync/progress",
      handler: authed(
        withJsonBody(parseProgressRecord, async (_ctx, body, auth) => {
          const result = await db.upsertProgress(auth.account.id, body);
          return jsonResponse(result, 200);
        }),
      ),
    },
    {
      method: "POST",
      path: "/v1/sync/push",
      handler: authed(
        withJsonBody(parsePushRequest, async (_ctx, body, auth) => {
          const result = await db.pushBatch(
            auth.account.id,
            body.progress,
            body.library,
            body.lists,
            body.list_items,
            body.release_notifications,
            body.ratings,
          );
          return jsonResponse(result, 200);
        }),
      ),
    },
    {
      method: "GET",
      path: "/v1/sync/pull",
      handler: authed(async (ctx, auth) => {
        const since = parseSinceCursor(ctx.url.searchParams.get("since"));
        if (!since.ok) {
          return errorResponse(since.error, 400);
        }
        if (since.value >= auth.syncCursor) {
          return jsonResponse(emptyPullResponse(auth.syncCursor), 200);
        }
        const result = await db.pullSince(auth.account.id, since.value);
        return jsonResponse(result, 200);
      }),
    },
    {
      method: "POST",
      path: "/v1/sync/history/clear",
      handler: authed(async (ctx, auth) => {
        const result = await db.clearProgressHistory(auth.account.id, ctx.nowMs);
        return jsonResponse(result, 200);
      }),
    },
    {
      method: "GET",
      path: "/v1/account/export",
      handler: authed(async (ctx, auth) => {
        const exported = await db.exportAccountData(auth.account.id, ctx.nowMs);
        return jsonResponse(exported, 200);
      }),
    },
    {
      method: "DELETE",
      path: "/v1/account",
      handler: authed(
        withJsonBody(parseDeleteAccountRequest, async (_ctx, body, auth) => {
          const account = await db.findAccountById(auth.account.id);
          if (account === null) {
            return errorResponse("Unauthorized", 401);
          }
          const valid = await verifyPassword(
            body.password,
            account.password_hash,
          );
          if (!valid) {
            return errorResponse("Invalid password", 401);
          }
          await db.deleteAccount(account.id);
          return jsonResponse({ ok: true }, 200);
        }),
      ),
    },
  ];

  return async (request: Request): Promise<Response> => {
    if (request.method === "OPTIONS") {
      return new Response(null, { status: 204, headers: CORS_HEADERS });
    }

    const url = new URL(request.url);
    const path = url.pathname;
    const method = request.method.toUpperCase();

    let pathMatched = false;
    for (const route of routes) {
      const params = matchPath(route.path, path);
      if (params === null) {
        continue;
      }
      pathMatched = true;
      if (route.method === method) {
        return route.handler({ request, url, params, nowMs: clock() });
      }
    }

    return pathMatched
      ? errorResponse("Method not allowed", 405)
      : errorResponse("Not found", 404);
  };
}

export default {
  async fetch(request: Request, env: WorkerEnv): Promise<Response> {
    const db = new D1SyncDatabase(env.DB);
    const router = createRouter(db);
    return router(request);
  },
};
