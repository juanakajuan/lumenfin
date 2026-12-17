import {
  isRecord,
  type AccountExportResponse,
  type AccountPublic,
  type AccountWithHash,
  type ClearHistoryResponse,
  type D1DatabaseLike,
  type LibraryRecord,
  type ProgressRecord,
  type ProgressUpsertResponse,
  type PullResponse,
  type PushResponse,
  type StoredSession,
} from "./types.ts";

export type CreateAccountResult =
  | { readonly ok: true; readonly account: AccountPublic }
  | { readonly ok: false; readonly reason: "duplicate_email" };

export interface SyncDatabase {
  createAccount(input: {
    readonly id: string;
    readonly email: string;
    readonly passwordHash: string;
    readonly createdAtMs: number;
  }): Promise<CreateAccountResult>;
  findAccountByEmail(email: string): Promise<AccountWithHash | null>;
  findAccountById(accountId: string): Promise<AccountWithHash | null>;
  updateAccountPassword(accountId: string, passwordHash: string): Promise<void>;
  createSession(input: {
    readonly tokenHash: string;
    readonly accountId: string;
    readonly createdAtMs: number;
    readonly expiresAtMs: number;
  }): Promise<void>;
  findSessionAccount(
    tokenHash: string,
    nowMs: number,
  ): Promise<AccountPublic | null>;
  listActiveSessions(
    accountId: string,
    nowMs: number,
  ): Promise<readonly StoredSession[]>;
  deleteSession(tokenHash: string): Promise<void>;
  deleteOtherSessions(
    accountId: string,
    keepTokenHash: string,
    nowMs: number,
  ): Promise<number>;
  deleteSessionForAccount(
    accountId: string,
    tokenHash: string,
  ): Promise<boolean>;
  upsertProgress(
    accountId: string,
    record: ProgressRecord,
  ): Promise<ProgressUpsertResponse>;
  pushBatch(
    accountId: string,
    progress: readonly ProgressRecord[],
    library: readonly LibraryRecord[],
  ): Promise<PushResponse>;
  pullSince(accountId: string, since: number): Promise<PullResponse>;
  clearProgressHistory(
    accountId: string,
    nowMs: number,
  ): Promise<ClearHistoryResponse>;
  exportAccountData(
    accountId: string,
    nowMs: number,
  ): Promise<AccountExportResponse>;
  deleteAccount(accountId: string): Promise<void>;
}

function readString(row: Record<string, unknown>, key: string): string {
  const value = row[key];
  if (typeof value !== "string") {
    throw new Error(`Expected string column "${key}"`);
  }
  return value;
}

function readNullableString(
  row: Record<string, unknown>,
  key: string,
): string | null {
  const value = row[key];
  if (value === null || value === undefined) {
    return null;
  }
  if (typeof value !== "string") {
    throw new Error(`Expected nullable string column "${key}"`);
  }
  return value;
}

function readNumber(row: Record<string, unknown>, key: string): number {
  const value = row[key];
  if (typeof value !== "number" || !Number.isFinite(value)) {
    throw new Error(`Expected number column "${key}"`);
  }
  return value;
}

function readBoolInt(row: Record<string, unknown>, key: string): boolean {
  const value = row[key];
  if (typeof value === "boolean") {
    return value;
  }
  if (typeof value === "number") {
    return value !== 0;
  }
  throw new Error(`Expected boolean/integer column "${key}"`);
}

function decodeAccountPublic(raw: unknown): AccountPublic {
  if (!isRecord(raw)) {
    throw new Error("Expected account row object");
  }
  return {
    id: readString(raw, "id"),
    email: readString(raw, "email"),
    created_at_ms: readNumber(raw, "created_at_ms"),
  };
}

function decodeAccountWithHash(raw: unknown): AccountWithHash {
  if (!isRecord(raw)) {
    throw new Error("Expected account row object");
  }
  return {
    id: readString(raw, "id"),
    email: readString(raw, "email"),
    created_at_ms: readNumber(raw, "created_at_ms"),
    password_hash: readString(raw, "password_hash"),
  };
}

function decodeProgressRow(raw: unknown): ProgressRecord {
  if (!isRecord(raw)) {
    throw new Error("Expected progress row object");
  }
  return {
    kind: readString(raw, "kind"),
    meta_id: readString(raw, "meta_id"),
    video_id: readString(raw, "video_id"),
    title: readString(raw, "title"),
    poster: readNullableString(raw, "poster"),
    position_ms: readNumber(raw, "position_ms"),
    duration_ms: readNumber(raw, "duration_ms"),
    watched: readBoolInt(raw, "watched"),
    times_watched: readNumber(raw, "times_watched"),
    updated_at_ms: readNumber(raw, "updated_at_ms"),
    removed: readBoolInt(raw, "removed"),
  };
}

function decodeLibraryRow(raw: unknown): LibraryRecord {
  if (!isRecord(raw)) {
    throw new Error("Expected library row object");
  }
  return {
    kind: readString(raw, "kind"),
    meta_id: readString(raw, "meta_id"),
    title: readString(raw, "title"),
    poster: readNullableString(raw, "poster"),
    removed: readBoolInt(raw, "removed"),
    updated_at_ms: readNumber(raw, "updated_at_ms"),
  };
}

function decodeStoredSession(raw: unknown): StoredSession {
  if (!isRecord(raw)) {
    throw new Error("Expected session row object");
  }
  return {
    token_hash: readString(raw, "token_hash"),
    created_at_ms: readNumber(raw, "created_at_ms"),
    expires_at_ms: readNumber(raw, "expires_at_ms"),
  };
}

function isUniqueConstraintError(error: unknown): boolean {
  if (!(error instanceof Error)) {
    return false;
  }
  const message = error.message.toLowerCase();
  return (
    message.includes("unique constraint") ||
    message.includes("sqlite_constraint_unique") ||
    message.includes("constraint failed")
  );
}

export class D1SyncDatabase implements SyncDatabase {
  readonly #db: D1DatabaseLike;

  constructor(db: D1DatabaseLike) {
    this.#db = db;
  }

  async createAccount(input: {
    readonly id: string;
    readonly email: string;
    readonly passwordHash: string;
    readonly createdAtMs: number;
  }): Promise<CreateAccountResult> {
    try {
      await this.#db
        .prepare(
          `INSERT INTO accounts (id, email, password_hash, created_at_ms, sync_cursor)
           VALUES (?, ?, ?, ?, 0)`,
        )
        .bind(input.id, input.email, input.passwordHash, input.createdAtMs)
        .run();
    } catch (error) {
      if (isUniqueConstraintError(error)) {
        return { ok: false, reason: "duplicate_email" };
      }
      throw error;
    }
    return {
      ok: true,
      account: {
        id: input.id,
        email: input.email,
        created_at_ms: input.createdAtMs,
      },
    };
  }

  async findAccountByEmail(email: string): Promise<AccountWithHash | null> {
    const row = await this.#db
      .prepare(
        `SELECT id, email, password_hash, created_at_ms
         FROM accounts
         WHERE email = ?`,
      )
      .bind(email)
      .first();
    return row === null ? null : decodeAccountWithHash(row);
  }

  async findAccountById(accountId: string): Promise<AccountWithHash | null> {
    const row = await this.#db
      .prepare(
        `SELECT id, email, password_hash, created_at_ms
         FROM accounts
         WHERE id = ?`,
      )
      .bind(accountId)
      .first();
    return row === null ? null : decodeAccountWithHash(row);
  }

  async updateAccountPassword(
    accountId: string,
    passwordHash: string,
  ): Promise<void> {
    await this.#db
      .prepare(
        `UPDATE accounts
         SET password_hash = ?
         WHERE id = ?`,
      )
      .bind(passwordHash, accountId)
      .run();
  }

  async createSession(input: {
    readonly tokenHash: string;
    readonly accountId: string;
    readonly createdAtMs: number;
    readonly expiresAtMs: number;
  }): Promise<void> {
    await this.#db
      .prepare(
        `INSERT INTO sessions (token_hash, account_id, created_at_ms, expires_at_ms)
         VALUES (?, ?, ?, ?)`,
      )
      .bind(
        input.tokenHash,
        input.accountId,
        input.createdAtMs,
        input.expiresAtMs,
      )
      .run();
  }

  async findSessionAccount(
    tokenHash: string,
    nowMs: number,
  ): Promise<AccountPublic | null> {
    const row = await this.#db
      .prepare(
        `SELECT a.id, a.email, a.created_at_ms
         FROM sessions s
         INNER JOIN accounts a ON a.id = s.account_id
         WHERE s.token_hash = ? AND s.expires_at_ms > ?`,
      )
      .bind(tokenHash, nowMs)
      .first();
    return row === null ? null : decodeAccountPublic(row);
  }

  async deleteSession(tokenHash: string): Promise<void> {
    await this.#db
      .prepare(`DELETE FROM sessions WHERE token_hash = ?`)
      .bind(tokenHash)
      .run();
  }

  async listActiveSessions(
    accountId: string,
    nowMs: number,
  ): Promise<readonly StoredSession[]> {
    const result = await this.#db
      .prepare(
        `SELECT token_hash, created_at_ms, expires_at_ms
         FROM sessions
         WHERE account_id = ? AND expires_at_ms > ?
         ORDER BY created_at_ms DESC, token_hash ASC`,
      )
      .bind(accountId, nowMs)
      .all();
    return result.results.map(decodeStoredSession);
  }

  async deleteOtherSessions(
    accountId: string,
    keepTokenHash: string,
    nowMs: number,
  ): Promise<number> {
    await this.#db
      .prepare(
        `DELETE FROM sessions
         WHERE account_id = ? AND expires_at_ms <= ?`,
      )
      .bind(accountId, nowMs)
      .run();
    const deleted = await this.#db
      .prepare(
        `DELETE FROM sessions
         WHERE account_id = ? AND token_hash != ? AND expires_at_ms > ?
         RETURNING token_hash`,
      )
      .bind(accountId, keepTokenHash, nowMs)
      .all();
    return deleted.results.length;
  }

  async deleteSessionForAccount(
    accountId: string,
    tokenHash: string,
  ): Promise<boolean> {
    const deleted = await this.#db
      .prepare(
        `DELETE FROM sessions
         WHERE account_id = ? AND token_hash = ?
         RETURNING token_hash`,
      )
      .bind(accountId, tokenHash)
      .first();
    return deleted !== null;
  }

  async #currentCursor(accountId: string): Promise<number> {
    const row = await this.#db
      .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
      .bind(accountId)
      .first();
    if (row === null || !isRecord(row)) {
      throw new Error("Account not found");
    }
    return readNumber(row, "sync_cursor");
  }

  async #nextCursor(accountId: string): Promise<number> {
    const row = await this.#db
      .prepare(
        `UPDATE accounts
         SET sync_cursor = sync_cursor + 1
         WHERE id = ?
         RETURNING sync_cursor`,
      )
      .bind(accountId)
      .first();
    if (row === null || !isRecord(row)) {
      throw new Error("Account not found");
    }
    return readNumber(row, "sync_cursor");
  }

  async upsertProgress(
    accountId: string,
    record: ProgressRecord,
  ): Promise<ProgressUpsertResponse> {
    const existingRow = await this.#db
      .prepare(
        `SELECT kind, meta_id, video_id, title, poster, position_ms, duration_ms,
                watched, times_watched, updated_at_ms, removed
         FROM progress
         WHERE account_id = ? AND kind = ? AND video_id = ?`,
      )
      .bind(accountId, record.kind, record.video_id)
      .first();

    if (existingRow !== null) {
      const existing = decodeProgressRow(existingRow);
      if (record.updated_at_ms < existing.updated_at_ms) {
        const cursor = await this.#currentCursor(accountId);
        return {
          cursor,
          applied: false,
          record: existing,
        };
      }
    }

    const cursor = await this.#nextCursor(accountId);
    await this.#db
      .prepare(
        `INSERT INTO progress (
           account_id, kind, meta_id, video_id, title, poster,
           position_ms, duration_ms, watched, times_watched,
           updated_at_ms, removed, server_seq
         )
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (account_id, kind, video_id) DO UPDATE SET
           meta_id = excluded.meta_id,
           title = excluded.title,
           poster = excluded.poster,
           position_ms = excluded.position_ms,
           duration_ms = excluded.duration_ms,
           watched = excluded.watched,
           times_watched = excluded.times_watched,
           updated_at_ms = excluded.updated_at_ms,
           removed = excluded.removed,
           server_seq = excluded.server_seq`,
      )
      .bind(
        accountId,
        record.kind,
        record.meta_id,
        record.video_id,
        record.title,
        record.poster,
        record.position_ms,
        record.duration_ms,
        record.watched ? 1 : 0,
        record.times_watched,
        record.updated_at_ms,
        record.removed ? 1 : 0,
        cursor,
      )
      .run();

    return {
      cursor,
      applied: true,
      record,
    };
  }

  async #upsertLibrary(
    accountId: string,
    record: LibraryRecord,
  ): Promise<{ readonly cursor: number; readonly applied: boolean }> {
    const existingRow = await this.#db
      .prepare(
        `SELECT updated_at_ms
         FROM library
         WHERE account_id = ? AND kind = ? AND meta_id = ?`,
      )
      .bind(accountId, record.kind, record.meta_id)
      .first();

    if (existingRow !== null && isRecord(existingRow)) {
      const existingUpdatedAtMs = readNumber(existingRow, "updated_at_ms");
      if (record.updated_at_ms < existingUpdatedAtMs) {
        const cursor = await this.#currentCursor(accountId);
        return { cursor, applied: false };
      }
    }

    const cursor = await this.#nextCursor(accountId);
    await this.#db
      .prepare(
        `INSERT INTO library (
           account_id, kind, meta_id, title, poster,
           removed, updated_at_ms, server_seq
         )
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (account_id, kind, meta_id) DO UPDATE SET
           title = excluded.title,
           poster = excluded.poster,
           removed = excluded.removed,
           updated_at_ms = excluded.updated_at_ms,
           server_seq = excluded.server_seq`,
      )
      .bind(
        accountId,
        record.kind,
        record.meta_id,
        record.title,
        record.poster,
        record.removed ? 1 : 0,
        record.updated_at_ms,
        cursor,
      )
      .run();

    return { cursor, applied: true };
  }

  async pushBatch(
    accountId: string,
    progress: readonly ProgressRecord[],
    library: readonly LibraryRecord[],
  ): Promise<PushResponse> {
    let appliedProgress = 0;
    let appliedLibrary = 0;
    let latestCursor: number | null = null;

    for (const item of progress) {
      const result = await this.upsertProgress(accountId, item);
      latestCursor = result.cursor;
      if (result.applied) {
        appliedProgress += 1;
      }
    }

    for (const item of library) {
      const result = await this.#upsertLibrary(accountId, item);
      latestCursor = result.cursor;
      if (result.applied) {
        appliedLibrary += 1;
      }
    }

    const cursor = latestCursor ?? (await this.#currentCursor(accountId));
    return {
      cursor,
      applied_progress: appliedProgress,
      applied_library: appliedLibrary,
    };
  }

  async pullSince(accountId: string, since: number): Promise<PullResponse> {
    const cursor = await this.#currentCursor(accountId);

    const progressResult = await this.#db
      .prepare(
        `SELECT kind, meta_id, video_id, title, poster, position_ms, duration_ms,
                watched, times_watched, updated_at_ms, removed
         FROM progress
         WHERE account_id = ? AND server_seq > ?
         ORDER BY server_seq ASC`,
      )
      .bind(accountId, since)
      .all();

    const libraryResult = await this.#db
      .prepare(
        `SELECT kind, meta_id, title, poster, removed, updated_at_ms
         FROM library
         WHERE account_id = ? AND server_seq > ?
         ORDER BY server_seq ASC`,
      )
      .bind(accountId, since)
      .all();

    return {
      cursor,
      progress: progressResult.results.map(decodeProgressRow),
      library: libraryResult.results.map(decodeLibraryRow),
    };
  }

  async clearProgressHistory(
    accountId: string,
    nowMs: number,
  ): Promise<ClearHistoryResponse> {
    const activeRows = await this.#db
      .prepare(
        `SELECT kind, video_id, updated_at_ms
         FROM progress
         WHERE account_id = ? AND removed = 0
         ORDER BY server_seq ASC`,
      )
      .bind(accountId)
      .all();

    if (activeRows.results.length === 0) {
      const cursor = await this.#currentCursor(accountId);
      return { ok: true, cleared: 0, cursor };
    }

    let latestCursor = 0;
    for (const rawRow of activeRows.results) {
      if (!isRecord(rawRow)) {
        throw new Error("Expected progress row object");
      }
      const kind = readString(rawRow, "kind");
      const videoId = readString(rawRow, "video_id");
      const prevUpdatedAtMs = readNumber(rawRow, "updated_at_ms");
      const nextUpdatedAtMs = Math.max(prevUpdatedAtMs + 1, nowMs);
      const cursor = await this.#nextCursor(accountId);

      await this.#db
        .prepare(
          `UPDATE progress
           SET removed = 1,
               position_ms = 0,
               duration_ms = 0,
               watched = 0,
               times_watched = 0,
               updated_at_ms = ?,
               server_seq = ?
           WHERE account_id = ? AND kind = ? AND video_id = ?`,
        )
        .bind(nextUpdatedAtMs, cursor, accountId, kind, videoId)
        .run();

      latestCursor = cursor;
    }

    return {
      ok: true,
      cleared: activeRows.results.length,
      cursor: latestCursor,
    };
  }

  async exportAccountData(
    accountId: string,
    nowMs: number,
  ): Promise<AccountExportResponse> {
    const accountRow = await this.#db
      .prepare(
        `SELECT id, email, created_at_ms, sync_cursor
         FROM accounts
         WHERE id = ?`,
      )
      .bind(accountId)
      .first();
    if (accountRow === null || !isRecord(accountRow)) {
      throw new Error("Account not found");
    }
    const account = decodeAccountPublic(accountRow);
    const cursor = readNumber(accountRow, "sync_cursor");

    const sessionCountRow = await this.#db
      .prepare(
        `SELECT COUNT(*) AS active_sessions
         FROM sessions
         WHERE account_id = ? AND expires_at_ms > ?`,
      )
      .bind(accountId, nowMs)
      .first();
    if (sessionCountRow === null || !isRecord(sessionCountRow)) {
      throw new Error("Failed to count active sessions");
    }
    const activeSessions = readNumber(sessionCountRow, "active_sessions");

    const progressResult = await this.#db
      .prepare(
        `SELECT kind, meta_id, video_id, title, poster, position_ms, duration_ms,
                watched, times_watched, updated_at_ms, removed
         FROM progress
         WHERE account_id = ?
         ORDER BY server_seq ASC`,
      )
      .bind(accountId)
      .all();

    const libraryResult = await this.#db
      .prepare(
        `SELECT kind, meta_id, title, poster, removed, updated_at_ms
         FROM library
         WHERE account_id = ?
         ORDER BY server_seq ASC`,
      )
      .bind(accountId)
      .all();

    return {
      exported_at_ms: nowMs,
      account,
      cursor,
      active_sessions: activeSessions,
      progress: progressResult.results.map(decodeProgressRow),
      library: libraryResult.results.map(decodeLibraryRow),
    };
  }

  async deleteAccount(accountId: string): Promise<void> {
    await this.#db
      .prepare(`DELETE FROM sessions WHERE account_id = ?`)
      .bind(accountId)
      .run();
    await this.#db
      .prepare(`DELETE FROM progress WHERE account_id = ?`)
      .bind(accountId)
      .run();
    await this.#db
      .prepare(`DELETE FROM library WHERE account_id = ?`)
      .bind(accountId)
      .run();
    await this.#db
      .prepare(`DELETE FROM accounts WHERE id = ?`)
      .bind(accountId)
      .run();
  }
}
