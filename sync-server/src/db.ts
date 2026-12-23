import {
  isRecord,
  type AccountExportResponse,
  type AccountPublic,
  type AccountWithHash,
  type ClearHistoryResponse,
  type D1DatabaseLike,
  type LibraryRecord,
  type ListItemRecord,
  type ListRecord,
  type ProgressRecord,
  type ProgressUpsertResponse,
  type PullResponse,
  type PushResponse,
  type ReleaseNotificationRecord,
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
    lists?: readonly ListRecord[],
    listItems?: readonly ListItemRecord[],
    releaseNotifications?: readonly ReleaseNotificationRecord[],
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

function decodeListRow(raw: unknown): ListRecord {
  if (!isRecord(raw)) {
    throw new Error("Expected list row object");
  }
  return {
    id: readString(raw, "id"),
    name: readString(raw, "name"),
    position: readNumber(raw, "position"),
    removed: readBoolInt(raw, "removed"),
    updated_at_ms: readNumber(raw, "updated_at_ms"),
  };
}

function decodeListItemRow(raw: unknown): ListItemRecord {
  if (!isRecord(raw)) {
    throw new Error("Expected list item row object");
  }
  return {
    list_id: readString(raw, "list_id"),
    kind: readString(raw, "kind"),
    meta_id: readString(raw, "meta_id"),
    title: readString(raw, "title"),
    poster: readNullableString(raw, "poster"),
    removed: readBoolInt(raw, "removed"),
    updated_at_ms: readNumber(raw, "updated_at_ms"),
  };
}

function decodeReleaseNotificationRow(raw: unknown): ReleaseNotificationRecord {
  if (!isRecord(raw)) {
    throw new Error("Expected release notification row object");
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

function sameProgressRecord(a: ProgressRecord, b: ProgressRecord): boolean {
  return (
    a.kind === b.kind &&
    a.meta_id === b.meta_id &&
    a.video_id === b.video_id &&
    a.title === b.title &&
    a.poster === b.poster &&
    a.position_ms === b.position_ms &&
    a.duration_ms === b.duration_ms &&
    a.watched === b.watched &&
    a.times_watched === b.times_watched &&
    a.updated_at_ms === b.updated_at_ms &&
    a.removed === b.removed
  );
}

function sameLibraryRecord(a: LibraryRecord, b: LibraryRecord): boolean {
  return (
    a.kind === b.kind &&
    a.meta_id === b.meta_id &&
    a.title === b.title &&
    a.poster === b.poster &&
    a.removed === b.removed &&
    a.updated_at_ms === b.updated_at_ms
  );
}

function sameListRecord(a: ListRecord, b: ListRecord): boolean {
  return (
    a.id === b.id &&
    a.name === b.name &&
    a.position === b.position &&
    a.removed === b.removed &&
    a.updated_at_ms === b.updated_at_ms
  );
}

function sameListItemRecord(a: ListItemRecord, b: ListItemRecord): boolean {
  return (
    a.list_id === b.list_id &&
    a.kind === b.kind &&
    a.meta_id === b.meta_id &&
    a.title === b.title &&
    a.poster === b.poster &&
    a.removed === b.removed &&
    a.updated_at_ms === b.updated_at_ms
  );
}

function sameReleaseNotificationRecord(
  a: ReleaseNotificationRecord,
  b: ReleaseNotificationRecord,
): boolean {
  return (
    a.kind === b.kind &&
    a.meta_id === b.meta_id &&
    a.title === b.title &&
    a.poster === b.poster &&
    a.removed === b.removed &&
    a.updated_at_ms === b.updated_at_ms
  );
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

  async upsertProgress(
    accountId: string,
    record: ProgressRecord,
  ): Promise<ProgressUpsertResponse> {
    const [cursorBump, , cursorResult, rowResult] = await this.#db.batch([
      this.#db
        .prepare(
          `UPDATE accounts
           SET sync_cursor = sync_cursor + 1
           WHERE id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM progress
               WHERE account_id = ? AND kind = ? AND video_id = ?
                 AND updated_at_ms > ?
             )
           RETURNING sync_cursor`,
        )
        .bind(
          accountId,
          accountId,
          record.kind,
          record.video_id,
          record.updated_at_ms,
        ),
      this.#db
        .prepare(
          `INSERT INTO progress (
             account_id, kind, meta_id, video_id, title, poster,
             position_ms, duration_ms, watched, times_watched,
             updated_at_ms, removed, server_seq
           )
           SELECT
             a.id, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, a.sync_cursor
           FROM accounts a
           WHERE a.id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM progress p
               WHERE p.account_id = a.id AND p.kind = ? AND p.video_id = ?
                 AND p.updated_at_ms > ?
             )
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
             server_seq = excluded.server_seq
           WHERE excluded.updated_at_ms >= progress.updated_at_ms`,
        )
        .bind(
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
          accountId,
          record.kind,
          record.video_id,
          record.updated_at_ms,
        ),
      this.#db
        .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
        .bind(accountId),
      this.#db
        .prepare(
          `SELECT kind, meta_id, video_id, title, poster, position_ms, duration_ms,
                  watched, times_watched, updated_at_ms, removed
           FROM progress
           WHERE account_id = ? AND kind = ? AND video_id = ?`,
        )
        .bind(accountId, record.kind, record.video_id),
    ]);

    const cursorRow = cursorResult?.results[0];
    if (cursorRow === undefined || !isRecord(cursorRow)) {
      throw new Error("Account not found");
    }
    const storedRow = rowResult?.results[0];
    if (storedRow === undefined) {
      throw new Error("Progress record missing after upsert");
    }
    const cursor = readNumber(cursorRow, "sync_cursor");
    const applied = (cursorBump?.results.length ?? 0) > 0;

    return {
      cursor,
      applied,
      record: decodeProgressRow(storedRow),
    };
  }

  async #upsertProgressInBatch(
    accountId: string,
    record: ProgressRecord,
  ): Promise<{ readonly cursor: number | null; readonly applied: boolean }> {
    const [cursorBump] = await this.#db.batch([
      this.#db
        .prepare(
          `UPDATE accounts
           SET sync_cursor = sync_cursor + 1
           WHERE id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM progress
               WHERE account_id = ? AND kind = ? AND video_id = ?
                 AND updated_at_ms > ?
             )
           RETURNING sync_cursor`,
        )
        .bind(
          accountId,
          accountId,
          record.kind,
          record.video_id,
          record.updated_at_ms,
        ),
      this.#db
        .prepare(
          `INSERT INTO progress (
             account_id, kind, meta_id, video_id, title, poster,
             position_ms, duration_ms, watched, times_watched,
             updated_at_ms, removed, server_seq
           )
           SELECT
             a.id, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, a.sync_cursor
           FROM accounts a
           WHERE a.id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM progress p
               WHERE p.account_id = a.id AND p.kind = ? AND p.video_id = ?
                 AND p.updated_at_ms > ?
             )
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
             server_seq = excluded.server_seq
           WHERE excluded.updated_at_ms >= progress.updated_at_ms`,
        )
        .bind(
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
          accountId,
          record.kind,
          record.video_id,
          record.updated_at_ms,
        ),
    ]);

    const bumpRow = cursorBump?.results[0];
    if (bumpRow !== undefined && isRecord(bumpRow)) {
      return {
        cursor: readNumber(bumpRow, "sync_cursor"),
        applied: true,
      };
    }
    return { cursor: null, applied: false };
  }

  async #upsertLibrary(
    accountId: string,
    record: LibraryRecord,
  ): Promise<{ readonly cursor: number | null; readonly applied: boolean }> {
    const [cursorBump] = await this.#db.batch([
      this.#db
        .prepare(
          `UPDATE accounts
           SET sync_cursor = sync_cursor + 1
           WHERE id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM library
               WHERE account_id = ? AND kind = ? AND meta_id = ?
                 AND updated_at_ms > ?
             )
           RETURNING sync_cursor`,
        )
        .bind(
          accountId,
          accountId,
          record.kind,
          record.meta_id,
          record.updated_at_ms,
        ),
      this.#db
        .prepare(
          `INSERT INTO library (
             account_id, kind, meta_id, title, poster,
             removed, updated_at_ms, server_seq
           )
           SELECT
             a.id, ?, ?, ?, ?, ?, ?, a.sync_cursor
           FROM accounts a
           WHERE a.id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM library l
               WHERE l.account_id = a.id AND l.kind = ? AND l.meta_id = ?
                 AND l.updated_at_ms > ?
             )
           ON CONFLICT (account_id, kind, meta_id) DO UPDATE SET
             title = excluded.title,
             poster = excluded.poster,
             removed = excluded.removed,
             updated_at_ms = excluded.updated_at_ms,
             server_seq = excluded.server_seq
           WHERE excluded.updated_at_ms >= library.updated_at_ms`,
        )
        .bind(
          record.kind,
          record.meta_id,
          record.title,
          record.poster,
          record.removed ? 1 : 0,
          record.updated_at_ms,
          accountId,
          record.kind,
          record.meta_id,
          record.updated_at_ms,
        ),
    ]);

    const bumpRow = cursorBump?.results[0];
    if (bumpRow !== undefined && isRecord(bumpRow)) {
      return {
        cursor: readNumber(bumpRow, "sync_cursor"),
        applied: true,
      };
    }
    return { cursor: null, applied: false };
  }

  async #upsertList(
    accountId: string,
    record: ListRecord,
  ): Promise<{ readonly cursor: number | null; readonly applied: boolean }> {
    const [cursorBump] = await this.#db.batch([
      this.#db
        .prepare(
          `UPDATE accounts
           SET sync_cursor = sync_cursor + 1
           WHERE id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM lists
               WHERE account_id = ? AND id = ?
                 AND updated_at_ms > ?
             )
           RETURNING sync_cursor`,
        )
        .bind(accountId, accountId, record.id, record.updated_at_ms),
      this.#db
        .prepare(
          `INSERT INTO lists (
             account_id, id, name, position, removed, updated_at_ms, server_seq
           )
           SELECT
             a.id, ?, ?, ?, ?, ?, a.sync_cursor
           FROM accounts a
           WHERE a.id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM lists l
               WHERE l.account_id = a.id AND l.id = ?
                 AND l.updated_at_ms > ?
             )
           ON CONFLICT (account_id, id) DO UPDATE SET
             name = excluded.name,
             position = excluded.position,
             removed = excluded.removed,
             updated_at_ms = excluded.updated_at_ms,
             server_seq = excluded.server_seq
           WHERE excluded.updated_at_ms >= lists.updated_at_ms`,
        )
        .bind(
          record.id,
          record.name,
          record.position,
          record.removed ? 1 : 0,
          record.updated_at_ms,
          accountId,
          record.id,
          record.updated_at_ms,
        ),
    ]);

    const bumpRow = cursorBump?.results[0];
    if (bumpRow !== undefined && isRecord(bumpRow)) {
      return {
        cursor: readNumber(bumpRow, "sync_cursor"),
        applied: true,
      };
    }
    return { cursor: null, applied: false };
  }

  async #upsertListItem(
    accountId: string,
    record: ListItemRecord,
  ): Promise<{ readonly cursor: number | null; readonly applied: boolean }> {
    const [cursorBump] = await this.#db.batch([
      this.#db
        .prepare(
          `UPDATE accounts
           SET sync_cursor = sync_cursor + 1
           WHERE id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM list_items
               WHERE account_id = ? AND list_id = ? AND kind = ? AND meta_id = ?
                 AND updated_at_ms > ?
             )
           RETURNING sync_cursor`,
        )
        .bind(
          accountId,
          accountId,
          record.list_id,
          record.kind,
          record.meta_id,
          record.updated_at_ms,
        ),
      this.#db
        .prepare(
          `INSERT INTO list_items (
             account_id, list_id, kind, meta_id, title, poster,
             removed, updated_at_ms, server_seq
           )
           SELECT
             a.id, ?, ?, ?, ?, ?, ?, ?, a.sync_cursor
           FROM accounts a
           WHERE a.id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM list_items li
               WHERE li.account_id = a.id AND li.list_id = ? AND li.kind = ? AND li.meta_id = ?
                 AND li.updated_at_ms > ?
             )
           ON CONFLICT (account_id, list_id, kind, meta_id) DO UPDATE SET
             title = excluded.title,
             poster = excluded.poster,
             removed = excluded.removed,
             updated_at_ms = excluded.updated_at_ms,
             server_seq = excluded.server_seq
           WHERE excluded.updated_at_ms >= list_items.updated_at_ms`,
        )
        .bind(
          record.list_id,
          record.kind,
          record.meta_id,
          record.title,
          record.poster,
          record.removed ? 1 : 0,
          record.updated_at_ms,
          accountId,
          record.list_id,
          record.kind,
          record.meta_id,
          record.updated_at_ms,
        ),
    ]);

    const bumpRow = cursorBump?.results[0];
    if (bumpRow !== undefined && isRecord(bumpRow)) {
      return {
        cursor: readNumber(bumpRow, "sync_cursor"),
        applied: true,
      };
    }
    return { cursor: null, applied: false };
  }

  async #upsertReleaseNotification(
    accountId: string,
    record: ReleaseNotificationRecord,
  ): Promise<{ readonly cursor: number | null; readonly applied: boolean }> {
    const [cursorBump] = await this.#db.batch([
      this.#db
        .prepare(
          `UPDATE accounts
           SET sync_cursor = sync_cursor + 1
           WHERE id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM release_notifications
               WHERE account_id = ? AND kind = ? AND meta_id = ?
                 AND updated_at_ms > ?
             )
           RETURNING sync_cursor`,
        )
        .bind(
          accountId,
          accountId,
          record.kind,
          record.meta_id,
          record.updated_at_ms,
        ),
      this.#db
        .prepare(
          `INSERT INTO release_notifications (
             account_id, kind, meta_id, title, poster,
             removed, updated_at_ms, server_seq
           )
           SELECT
             a.id, ?, ?, ?, ?, ?, ?, a.sync_cursor
           FROM accounts a
           WHERE a.id = ?
             AND NOT EXISTS (
               SELECT 1
               FROM release_notifications rn
               WHERE rn.account_id = a.id AND rn.kind = ? AND rn.meta_id = ?
                 AND rn.updated_at_ms > ?
             )
           ON CONFLICT (account_id, kind, meta_id) DO UPDATE SET
             title = excluded.title,
             poster = excluded.poster,
             removed = excluded.removed,
             updated_at_ms = excluded.updated_at_ms,
             server_seq = excluded.server_seq
           WHERE excluded.updated_at_ms >= release_notifications.updated_at_ms`,
        )
        .bind(
          record.kind,
          record.meta_id,
          record.title,
          record.poster,
          record.removed ? 1 : 0,
          record.updated_at_ms,
          accountId,
          record.kind,
          record.meta_id,
          record.updated_at_ms,
        ),
    ]);

    const bumpRow = cursorBump?.results[0];
    if (bumpRow !== undefined && isRecord(bumpRow)) {
      return {
        cursor: readNumber(bumpRow, "sync_cursor"),
        applied: true,
      };
    }
    return { cursor: null, applied: false };
  }

  async pushBatch(
    accountId: string,
    progress: readonly ProgressRecord[],
    library: readonly LibraryRecord[],
    lists: readonly ListRecord[] = [],
    listItems: readonly ListItemRecord[] = [],
    releaseNotifications: readonly ReleaseNotificationRecord[] = [],
  ): Promise<PushResponse> {
    const readStmts = [
      this.#db
        .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
        .bind(accountId),
    ];
    let progressIdx = -1;
    let libraryIdx = -1;
    let listsIdx = -1;
    let listItemsIdx = -1;
    let releaseNotificationsIdx = -1;

    if (progress.length > 0) {
      progressIdx = readStmts.length;
      readStmts.push(
        this.#db
          .prepare(
            `SELECT kind, meta_id, video_id, title, poster, position_ms, duration_ms,
                    watched, times_watched, updated_at_ms, removed
             FROM progress
             WHERE account_id = ?`,
          )
          .bind(accountId),
      );
    }
    if (library.length > 0) {
      libraryIdx = readStmts.length;
      readStmts.push(
        this.#db
          .prepare(
            `SELECT kind, meta_id, title, poster, removed, updated_at_ms
             FROM library
             WHERE account_id = ?`,
          )
          .bind(accountId),
      );
    }
    if (lists.length > 0) {
      listsIdx = readStmts.length;
      readStmts.push(
        this.#db
          .prepare(
            `SELECT id, name, position, removed, updated_at_ms
             FROM lists
             WHERE account_id = ?`,
          )
          .bind(accountId),
      );
    }
    if (listItems.length > 0) {
      listItemsIdx = readStmts.length;
      readStmts.push(
        this.#db
          .prepare(
            `SELECT list_id, kind, meta_id, title, poster, removed, updated_at_ms
             FROM list_items
             WHERE account_id = ?`,
          )
          .bind(accountId),
      );
    }
    if (releaseNotifications.length > 0) {
      releaseNotificationsIdx = readStmts.length;
      readStmts.push(
        this.#db
          .prepare(
            `SELECT kind, meta_id, title, poster, removed, updated_at_ms
             FROM release_notifications
             WHERE account_id = ?`,
          )
          .bind(accountId),
      );
    }

    const readResults = await this.#db.batch(readStmts);
    const cursorRow = readResults[0]?.results[0];
    if (cursorRow === undefined || !isRecord(cursorRow)) {
      throw new Error("Account not found");
    }
    let latestCursor = readNumber(cursorRow, "sync_cursor");

    const existingProgress = new Map<string, ProgressRecord>();
    if (progressIdx >= 0) {
      for (const raw of readResults[progressIdx]?.results ?? []) {
        const rec = decodeProgressRow(raw);
        existingProgress.set(`${rec.kind}\0${rec.video_id}`, rec);
      }
    }

    const existingLibrary = new Map<string, LibraryRecord>();
    if (libraryIdx >= 0) {
      for (const raw of readResults[libraryIdx]?.results ?? []) {
        const rec = decodeLibraryRow(raw);
        existingLibrary.set(`${rec.kind}\0${rec.meta_id}`, rec);
      }
    }

    const existingLists = new Map<string, ListRecord>();
    if (listsIdx >= 0) {
      for (const raw of readResults[listsIdx]?.results ?? []) {
        const rec = decodeListRow(raw);
        existingLists.set(rec.id, rec);
      }
    }

    const existingListItems = new Map<string, ListItemRecord>();
    if (listItemsIdx >= 0) {
      for (const raw of readResults[listItemsIdx]?.results ?? []) {
        const rec = decodeListItemRow(raw);
        existingListItems.set(`${rec.list_id}\0${rec.kind}\0${rec.meta_id}`, rec);
      }
    }

    const existingReleaseNotifications = new Map<
      string,
      ReleaseNotificationRecord
    >();
    if (releaseNotificationsIdx >= 0) {
      for (const raw of readResults[releaseNotificationsIdx]?.results ?? []) {
        const rec = decodeReleaseNotificationRow(raw);
        existingReleaseNotifications.set(`${rec.kind}\0${rec.meta_id}`, rec);
      }
    }

    let appliedProgress = 0;
    let appliedLibrary = 0;
    let appliedLists = 0;
    let appliedListItems = 0;
    let appliedReleaseNotifications = 0;

    for (const item of progress) {
      const key = `${item.kind}\0${item.video_id}`;
      const existing = existingProgress.get(key);
      if (
        existing !== undefined &&
        (existing.updated_at_ms > item.updated_at_ms ||
          sameProgressRecord(existing, item))
      ) {
        continue;
      }
      const result = await this.#upsertProgressInBatch(accountId, item);
      if (result.cursor !== null) {
        latestCursor = Math.max(latestCursor, result.cursor);
      }
      if (result.applied) {
        appliedProgress += 1;
        existingProgress.set(key, item);
      }
    }

    for (const item of library) {
      const key = `${item.kind}\0${item.meta_id}`;
      const existing = existingLibrary.get(key);
      if (
        existing !== undefined &&
        (existing.updated_at_ms > item.updated_at_ms ||
          sameLibraryRecord(existing, item))
      ) {
        continue;
      }
      const result = await this.#upsertLibrary(accountId, item);
      if (result.cursor !== null) {
        latestCursor = Math.max(latestCursor, result.cursor);
      }
      if (result.applied) {
        appliedLibrary += 1;
        existingLibrary.set(key, item);
      }
    }

    for (const item of lists) {
      const existing = existingLists.get(item.id);
      if (
        existing !== undefined &&
        (existing.updated_at_ms > item.updated_at_ms ||
          sameListRecord(existing, item))
      ) {
        continue;
      }
      const result = await this.#upsertList(accountId, item);
      if (result.cursor !== null) {
        latestCursor = Math.max(latestCursor, result.cursor);
      }
      if (result.applied) {
        appliedLists += 1;
        existingLists.set(item.id, item);
      }
    }

    for (const item of listItems) {
      const key = `${item.list_id}\0${item.kind}\0${item.meta_id}`;
      const existing = existingListItems.get(key);
      if (
        existing !== undefined &&
        (existing.updated_at_ms > item.updated_at_ms ||
          sameListItemRecord(existing, item))
      ) {
        continue;
      }
      const result = await this.#upsertListItem(accountId, item);
      if (result.cursor !== null) {
        latestCursor = Math.max(latestCursor, result.cursor);
      }
      if (result.applied) {
        appliedListItems += 1;
        existingListItems.set(key, item);
      }
    }

    for (const item of releaseNotifications) {
      const key = `${item.kind}\0${item.meta_id}`;
      const existing = existingReleaseNotifications.get(key);
      if (
        existing !== undefined &&
        (existing.updated_at_ms > item.updated_at_ms ||
          sameReleaseNotificationRecord(existing, item))
      ) {
        continue;
      }
      const result = await this.#upsertReleaseNotification(accountId, item);
      if (result.cursor !== null) {
        latestCursor = Math.max(latestCursor, result.cursor);
      }
      if (result.applied) {
        appliedReleaseNotifications += 1;
        existingReleaseNotifications.set(key, item);
      }
    }

    return {
      cursor: latestCursor,
      applied_progress: appliedProgress,
      applied_library: appliedLibrary,
      applied_lists: appliedLists,
      applied_list_items: appliedListItems,
      applied_release_notifications: appliedReleaseNotifications,
    };
  }

  async pullSince(accountId: string, since: number): Promise<PullResponse> {
    const [
      cursorResult,
      progressResult,
      libraryResult,
      listsResult,
      listItemsResult,
      releaseNotificationsResult,
    ] = await this.#db.batch([
      this.#db
        .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
        .bind(accountId),
      this.#db
        .prepare(
          `SELECT kind, meta_id, video_id, title, poster, position_ms, duration_ms,
                  watched, times_watched, updated_at_ms, removed
           FROM progress
           WHERE account_id = ? AND server_seq > ?
           ORDER BY server_seq ASC`,
        )
        .bind(accountId, since),
      this.#db
        .prepare(
          `SELECT kind, meta_id, title, poster, removed, updated_at_ms
           FROM library
           WHERE account_id = ? AND server_seq > ?
           ORDER BY server_seq ASC`,
        )
        .bind(accountId, since),
      this.#db
        .prepare(
          `SELECT id, name, position, removed, updated_at_ms
           FROM lists
           WHERE account_id = ? AND server_seq > ?
           ORDER BY server_seq ASC`,
        )
        .bind(accountId, since),
      this.#db
        .prepare(
          `SELECT list_id, kind, meta_id, title, poster, removed, updated_at_ms
           FROM list_items
           WHERE account_id = ? AND server_seq > ?
           ORDER BY server_seq ASC`,
        )
        .bind(accountId, since),
      this.#db
        .prepare(
          `SELECT kind, meta_id, title, poster, removed, updated_at_ms
           FROM release_notifications
           WHERE account_id = ? AND server_seq > ?
           ORDER BY server_seq ASC`,
        )
        .bind(accountId, since),
    ]);

    const cursorRow = cursorResult?.results[0];
    if (cursorRow === undefined || !isRecord(cursorRow)) {
      throw new Error("Account not found");
    }

    return {
      cursor: readNumber(cursorRow, "sync_cursor"),
      progress: (progressResult?.results ?? []).map(decodeProgressRow),
      library: (libraryResult?.results ?? []).map(decodeLibraryRow),
      lists: (listsResult?.results ?? []).map(decodeListRow),
      list_items: (listItemsResult?.results ?? []).map(decodeListItemRow),
      release_notifications: (
        releaseNotificationsResult?.results ?? []
      ).map(decodeReleaseNotificationRow),
    };
  }

  async clearProgressHistory(
    accountId: string,
    nowMs: number,
  ): Promise<ClearHistoryResponse> {
    const [clearedResult, cursorResult] = await this.#db.batch([
      this.#db
        .prepare(
          `WITH targets AS MATERIALIZED (
             SELECT
               p.kind,
               p.video_id,
               (SELECT sync_cursor FROM accounts WHERE id = ?) +
                 ROW_NUMBER() OVER (ORDER BY p.server_seq ASC, p.kind ASC, p.video_id ASC) AS next_seq
             FROM progress p
             WHERE p.account_id = ? AND p.removed = 0
           )
           UPDATE progress
           SET removed = 1,
               position_ms = 0,
               duration_ms = 0,
               watched = 0,
               times_watched = 0,
               updated_at_ms = MAX(updated_at_ms + 1, ?),
               server_seq = (
                 SELECT t.next_seq
                 FROM targets t
                 WHERE t.kind = progress.kind AND t.video_id = progress.video_id
               )
           WHERE account_id = ?
             AND removed = 0
             AND EXISTS (
               SELECT 1
               FROM targets t
               WHERE t.kind = progress.kind AND t.video_id = progress.video_id
             )
           RETURNING server_seq`,
        )
        .bind(accountId, accountId, nowMs, accountId),
      this.#db
        .prepare(
          `UPDATE accounts
           SET sync_cursor = MAX(
             sync_cursor,
             COALESCE((SELECT MAX(server_seq) FROM progress WHERE account_id = ?), sync_cursor)
           )
           WHERE id = ?
           RETURNING sync_cursor`,
        )
        .bind(accountId, accountId),
    ]);

    const cursorRow = cursorResult?.results[0];
    if (cursorRow === undefined || !isRecord(cursorRow)) {
      throw new Error("Account not found");
    }

    return {
      ok: true,
      cleared: clearedResult?.results.length ?? 0,
      cursor: readNumber(cursorRow, "sync_cursor"),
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

    const listsResult = await this.#db
      .prepare(
        `SELECT id, name, position, removed, updated_at_ms
         FROM lists
         WHERE account_id = ?
         ORDER BY server_seq ASC`,
      )
      .bind(accountId)
      .all();

    const listItemsResult = await this.#db
      .prepare(
        `SELECT list_id, kind, meta_id, title, poster, removed, updated_at_ms
         FROM list_items
         WHERE account_id = ?
         ORDER BY server_seq ASC`,
      )
      .bind(accountId)
      .all();

    const releaseNotificationsResult = await this.#db
      .prepare(
        `SELECT kind, meta_id, title, poster, removed, updated_at_ms
         FROM release_notifications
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
      lists: listsResult.results.map(decodeListRow),
      list_items: listItemsResult.results.map(decodeListItemRow),
      release_notifications: releaseNotificationsResult.results.map(
        decodeReleaseNotificationRow,
      ),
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
      .prepare(`DELETE FROM list_items WHERE account_id = ?`)
      .bind(accountId)
      .run();
    await this.#db
      .prepare(`DELETE FROM lists WHERE account_id = ?`)
      .bind(accountId)
      .run();
    await this.#db
      .prepare(`DELETE FROM release_notifications WHERE account_id = ?`)
      .bind(accountId)
      .run();
    await this.#db
      .prepare(`DELETE FROM accounts WHERE id = ?`)
      .bind(accountId)
      .run();
  }
}
