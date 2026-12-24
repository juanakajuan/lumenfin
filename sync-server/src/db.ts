import {
  isRecord,
  type AccountExportResponse,
  type AccountPublic,
  type AccountWithHash,
  type ClearHistoryResponse,
  type D1BindValue,
  type D1DatabaseLike,
  type D1PreparedStatementLike,
  type LibraryRecord,
  type ListItemRecord,
  type ListRecord,
  type ProgressRecord,
  type ProgressUpsertResponse,
  type PullResponse,
  type PushResponse,
  isStarRating,
  type RatingRecord,
  type ReleaseNotificationRecord,
  type SessionAccount,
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
  ): Promise<SessionAccount | null>;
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
    ratings?: readonly RatingRecord[],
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

const MAX_ITEMS_PER_BATCH_CHUNK = 40;

type SyncTableName =
  | "progress"
  | "library"
  | "lists"
  | "list_items"
  | "release_notifications"
  | "ratings";

interface TimestampedRecord {
  readonly updated_at_ms: number;
}

interface SyncTableSpec<TRecord extends TimestampedRecord> {
  readonly table: SyncTableName;
  readonly keyColumns: readonly string[];
  readonly columns: readonly string[];
  readonly keyValues: (record: TRecord) => readonly D1BindValue[];
  readonly columnValues: (record: TRecord) => readonly D1BindValue[];
  readonly decode: (raw: unknown) => TRecord;
}

interface CompiledSyncTableSpec<TRecord extends TimestampedRecord>
  extends SyncTableSpec<TRecord> {
  readonly cursorBumpSql: string;
  readonly upsertSql: string;
  readonly selectAllSql: string;
  readonly selectSinceSql: string;
  readonly selectByKeySql: string;
}

interface PreparedPushItem {
  readonly table: SyncTableName;
  readonly statements: readonly [
    D1PreparedStatementLike,
    D1PreparedStatementLike,
  ];
}

function compileSyncTableSpec<TRecord extends TimestampedRecord>(
  spec: SyncTableSpec<TRecord>,
): CompiledSyncTableSpec<TRecord> {
  const keyColumnSet = new Set(spec.keyColumns);
  const updateColumns = spec.columns.filter((col) => !keyColumnSet.has(col));
  const keyWhere = spec.keyColumns.map((col) => `${col} = ?`).join(" AND ");
  const aliasedKeyWhere = spec.keyColumns
    .map((col) => `existing.${col} = ?`)
    .join(" AND ");
  const columnList = spec.columns.join(", ");
  const placeholders = spec.columns.map(() => "?").join(", ");
  const conflictTarget = ["account_id", ...spec.keyColumns].join(", ");
  const updateAssignments = [...updateColumns, "server_seq"]
    .map((col) => `${col} = excluded.${col}`)
    .join(",\n        ");

  return {
    ...spec,
    cursorBumpSql: `UPDATE accounts
      SET sync_cursor = sync_cursor + 1
      WHERE id = ?
        AND NOT EXISTS (
          SELECT 1
          FROM ${spec.table}
          WHERE account_id = ? AND ${keyWhere}
            AND updated_at_ms > ?
        )
      RETURNING sync_cursor`,
    upsertSql: `INSERT INTO ${spec.table} (
        account_id, ${columnList}, server_seq
      )
      SELECT
        a.id, ${placeholders}, a.sync_cursor
      FROM accounts a
      WHERE a.id = ?
        AND NOT EXISTS (
          SELECT 1
          FROM ${spec.table} existing
          WHERE existing.account_id = a.id AND ${aliasedKeyWhere}
            AND existing.updated_at_ms > ?
        )
      ON CONFLICT (${conflictTarget}) DO UPDATE SET
        ${updateAssignments}
      WHERE excluded.updated_at_ms >= ${spec.table}.updated_at_ms`,
    selectAllSql: `SELECT ${columnList}
      FROM ${spec.table}
      WHERE account_id = ?
      ORDER BY server_seq ASC`,
    selectSinceSql: `SELECT ${columnList}
      FROM ${spec.table}
      WHERE account_id = ? AND server_seq > ?
      ORDER BY server_seq ASC`,
    selectByKeySql: `SELECT ${columnList}
      FROM ${spec.table}
      WHERE account_id = ? AND ${keyWhere}`,
  };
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

function decodeSessionAccount(raw: unknown): SessionAccount {
  if (!isRecord(raw)) {
    throw new Error("Expected session account row object");
  }
  return {
    account: decodeAccountPublic(raw),
    expires_at_ms: readNumber(raw, "expires_at_ms"),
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
    ...(raw.watch_month_ms == null ? {} : {
      watch_periods: {
        month_ms: readNumber(raw, "watch_month_ms"),
        year_ms: readNumber(raw, "watch_year_ms"),
      },
    }),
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

function decodeRatingRow(raw: unknown): RatingRecord {
  if (!isRecord(raw)) {
    throw new Error("Expected rating row object");
  }
  const stars = raw["stars"];
  if (stars !== null && !isStarRating(stars)) {
    throw new Error("Expected stars to be null or an integer from 1 to 5");
  }
  return {
    kind: readString(raw, "kind"),
    meta_id: readString(raw, "meta_id"),
    title: readString(raw, "title"),
    poster: readNullableString(raw, "poster"),
    stars,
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

const PROGRESS_SPEC: CompiledSyncTableSpec<ProgressRecord> =
  compileSyncTableSpec({
    table: "progress",
    keyColumns: ["kind", "video_id"],
    columns: [
      "kind",
      "meta_id",
      "video_id",
      "title",
      "poster",
      "position_ms",
      "duration_ms",
      "watched",
      "times_watched",
      "watch_month_ms",
      "watch_year_ms",
      "updated_at_ms",
      "removed",
    ],
    keyValues: (record) => [record.kind, record.video_id],
    columnValues: (record) => [
      record.kind,
      record.meta_id,
      record.video_id,
      record.title,
      record.poster,
      record.position_ms,
      record.duration_ms,
      record.watched ? 1 : 0,
      record.times_watched,
      record.watch_periods?.month_ms ?? null,
      record.watch_periods?.year_ms ?? null,
      record.updated_at_ms,
      record.removed ? 1 : 0,
    ],
    decode: decodeProgressRow,
  });

const LIBRARY_SPEC: CompiledSyncTableSpec<LibraryRecord> = compileSyncTableSpec(
  {
    table: "library",
    keyColumns: ["kind", "meta_id"],
    columns: ["kind", "meta_id", "title", "poster", "removed", "updated_at_ms"],
    keyValues: (record) => [record.kind, record.meta_id],
    columnValues: (record) => [
      record.kind,
      record.meta_id,
      record.title,
      record.poster,
      record.removed ? 1 : 0,
      record.updated_at_ms,
    ],
    decode: decodeLibraryRow,
  },
);

const LISTS_SPEC: CompiledSyncTableSpec<ListRecord> = compileSyncTableSpec({
  table: "lists",
  keyColumns: ["id"],
  columns: ["id", "name", "position", "removed", "updated_at_ms"],
  keyValues: (record) => [record.id],
  columnValues: (record) => [
    record.id,
    record.name,
    record.position,
    record.removed ? 1 : 0,
    record.updated_at_ms,
  ],
  decode: decodeListRow,
});

const LIST_ITEMS_SPEC: CompiledSyncTableSpec<ListItemRecord> =
  compileSyncTableSpec({
    table: "list_items",
    keyColumns: ["list_id", "kind", "meta_id"],
    columns: [
      "list_id",
      "kind",
      "meta_id",
      "title",
      "poster",
      "removed",
      "updated_at_ms",
    ],
    keyValues: (record) => [record.list_id, record.kind, record.meta_id],
    columnValues: (record) => [
      record.list_id,
      record.kind,
      record.meta_id,
      record.title,
      record.poster,
      record.removed ? 1 : 0,
      record.updated_at_ms,
    ],
    decode: decodeListItemRow,
  });

const RELEASE_NOTIFICATIONS_SPEC: CompiledSyncTableSpec<ReleaseNotificationRecord> =
  compileSyncTableSpec({
    table: "release_notifications",
    keyColumns: ["kind", "meta_id"],
    columns: ["kind", "meta_id", "title", "poster", "removed", "updated_at_ms"],
    keyValues: (record) => [record.kind, record.meta_id],
    columnValues: (record) => [
      record.kind,
      record.meta_id,
      record.title,
      record.poster,
      record.removed ? 1 : 0,
      record.updated_at_ms,
    ],
    decode: decodeReleaseNotificationRow,
  });

const RATINGS_SPEC: CompiledSyncTableSpec<RatingRecord> = compileSyncTableSpec({
  table: "ratings",
  keyColumns: ["kind", "meta_id"],
  columns: ["kind", "meta_id", "title", "poster", "stars", "updated_at_ms"],
  keyValues: (record) => [record.kind, record.meta_id],
  columnValues: (record) => [
    record.kind,
    record.meta_id,
    record.title,
    record.poster,
    record.stars,
    record.updated_at_ms,
  ],
  decode: decodeRatingRow,
});

function recordKey<TRecord extends TimestampedRecord>(
  spec: CompiledSyncTableSpec<TRecord>,
  record: TRecord,
): string {
  return JSON.stringify(spec.keyValues(record));
}

function recordsEqual<TRecord extends TimestampedRecord>(
  spec: CompiledSyncTableSpec<TRecord>,
  a: TRecord,
  b: TRecord,
): boolean {
  const aValues = spec.columnValues(a);
  const bValues = spec.columnValues(b);
  if (aValues.length !== bValues.length) {
    return false;
  }
  for (let i = 0; i < aValues.length; i++) {
    if (aValues[i] !== bValues[i]) {
      return false;
    }
  }
  return true;
}

function buildLwwUpsertStatements<TRecord extends TimestampedRecord>(
  spec: CompiledSyncTableSpec<TRecord>,
  accountId: string,
  record: TRecord,
  cursorBumpStmt: D1PreparedStatementLike,
  upsertStmt: D1PreparedStatementLike,
): readonly [D1PreparedStatementLike, D1PreparedStatementLike] {
  const keyValues = spec.keyValues(record);
  return [
    cursorBumpStmt.bind(
      accountId,
      accountId,
      ...keyValues,
      record.updated_at_ms,
    ),
    upsertStmt.bind(
      ...spec.columnValues(record),
      accountId,
      ...keyValues,
      record.updated_at_ms,
    ),
  ];
}

function prepareTablePushItems<TRecord extends TimestampedRecord>(
  db: D1DatabaseLike,
  spec: CompiledSyncTableSpec<TRecord>,
  accountId: string,
  records: readonly TRecord[],
): PreparedPushItem[] {
  if (records.length === 0) {
    return [];
  }
  const cursorBumpStmt = db.prepare(spec.cursorBumpSql);
  const upsertStmt = db.prepare(spec.upsertSql);
  return records.map((record) => ({
    table: spec.table,
    statements: buildLwwUpsertStatements(
      spec,
      accountId,
      record,
      cursorBumpStmt,
      upsertStmt,
    ),
  }));
}

function filterAndPrepareTablePushItems<TRecord extends TimestampedRecord>(
  db: D1DatabaseLike,
  spec: CompiledSyncTableSpec<TRecord>,
  accountId: string,
  records: readonly TRecord[],
  existingRows: readonly unknown[],
): PreparedPushItem[] {
  if (records.length === 0) {
    return [];
  }
  const existingByKey = new Map<string, TRecord>();
  for (const raw of existingRows) {
    const decoded = spec.decode(raw);
    existingByKey.set(recordKey(spec, decoded), decoded);
  }

  const toWrite: TRecord[] = [];
  for (const item of records) {
    const key = recordKey(spec, item);
    const existing = existingByKey.get(key);
    if (
      existing !== undefined &&
      (existing.updated_at_ms > item.updated_at_ms ||
        recordsEqual(spec, existing, item))
    ) {
      continue;
    }
    toWrite.push(item);
    existingByKey.set(key, item);
  }

  return prepareTablePushItems(db, spec, accountId, toWrite);
}

function buildSelectStatement<TRecord extends TimestampedRecord>(
  db: D1DatabaseLike,
  spec: CompiledSyncTableSpec<TRecord>,
  accountId: string,
  since?: number,
): D1PreparedStatementLike {
  if (since === undefined) {
    return db.prepare(spec.selectAllSql).bind(accountId);
  }
  return db.prepare(spec.selectSinceSql).bind(accountId, since);
}

function buildSelectByKeyStatement<TRecord extends TimestampedRecord>(
  db: D1DatabaseLike,
  spec: CompiledSyncTableSpec<TRecord>,
  accountId: string,
  record: TRecord,
): D1PreparedStatementLike {
  return db
    .prepare(spec.selectByKeySql)
    .bind(accountId, ...spec.keyValues(record));
}

async function runBatchPush(
  db: D1DatabaseLike,
  accountId: string,
  items: readonly PreparedPushItem[],
  initialCursor: number,
): Promise<PushResponse> {
  const applied: Record<SyncTableName, number> = {
    progress: 0,
    library: 0,
    lists: 0,
    list_items: 0,
    release_notifications: 0,
    ratings: 0,
  };

  if (items.length === 0) {
    return {
      cursor: initialCursor,
      applied_progress: 0,
      applied_library: 0,
      applied_lists: 0,
      applied_list_items: 0,
      applied_release_notifications: 0,
      applied_ratings: 0,
    };
  }

  let cursor: number | null = null;
  for (
    let offset = 0;
    offset < items.length;
    offset += MAX_ITEMS_PER_BATCH_CHUNK
  ) {
    const chunk = items.slice(offset, offset + MAX_ITEMS_PER_BATCH_CHUNK);
    const isLastChunk = offset + chunk.length >= items.length;
    const statements: D1PreparedStatementLike[] = [];
    for (const item of chunk) {
      statements.push(item.statements[0], item.statements[1]);
    }
    if (isLastChunk) {
      statements.push(
        db
          .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
          .bind(accountId),
      );
    }

    const results = await db.batch(statements);
    for (let i = 0; i < chunk.length; i++) {
      const item = chunk[i];
      const cursorBump = results[i * 2];
      if (item !== undefined && (cursorBump?.results.length ?? 0) > 0) {
        applied[item.table] += 1;
      }
    }

    if (isLastChunk) {
      const cursorRow = results[chunk.length * 2]?.results[0];
      if (cursorRow === undefined || !isRecord(cursorRow)) {
        throw new Error("Account not found");
      }
      cursor = readNumber(cursorRow, "sync_cursor");
    }
  }

  if (cursor === null) {
    throw new Error("Account not found");
  }

  return {
    cursor,
    applied_progress: applied.progress,
    applied_library: applied.library,
    applied_lists: applied.lists,
    applied_list_items: applied.list_items,
    applied_release_notifications: applied.release_notifications,
    applied_ratings: applied.ratings,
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
  ): Promise<SessionAccount | null> {
    const row = await this.#db
      .prepare(
        `SELECT a.id, a.email, a.created_at_ms, s.expires_at_ms
         FROM sessions s
         INNER JOIN accounts a ON a.id = s.account_id
         WHERE s.token_hash = ? AND s.expires_at_ms > ?`,
      )
      .bind(tokenHash, nowMs)
      .first();
    return row === null ? null : decodeSessionAccount(row);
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
    const [, deleted] = await this.#db.batch([
      this.#db
        .prepare(
          `DELETE FROM sessions
           WHERE account_id = ? AND expires_at_ms <= ?`,
        )
        .bind(accountId, nowMs),
      this.#db
        .prepare(
          `DELETE FROM sessions
           WHERE account_id = ? AND token_hash != ? AND expires_at_ms > ?
           RETURNING token_hash`,
        )
        .bind(accountId, keepTokenHash, nowMs),
    ]);
    return deleted?.results.length ?? 0;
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
    const [cursorBumpStmt, upsertStmt] = buildLwwUpsertStatements(
      PROGRESS_SPEC,
      accountId,
      record,
      this.#db.prepare(PROGRESS_SPEC.cursorBumpSql),
      this.#db.prepare(PROGRESS_SPEC.upsertSql),
    );
    const [cursorBump, , cursorResult, rowResult] = await this.#db.batch([
      cursorBumpStmt,
      upsertStmt,
      this.#db
        .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
        .bind(accountId),
      buildSelectByKeyStatement(this.#db, PROGRESS_SPEC, accountId, record),
    ]);

    const cursorRow = cursorResult?.results[0];
    if (cursorRow === undefined || !isRecord(cursorRow)) {
      throw new Error("Account not found");
    }
    const storedRow = rowResult?.results[0];
    if (storedRow === undefined) {
      throw new Error("Progress record missing after upsert");
    }

    return {
      cursor: readNumber(cursorRow, "sync_cursor"),
      applied: (cursorBump?.results.length ?? 0) > 0,
      record: PROGRESS_SPEC.decode(storedRow),
    };
  }

  async pushBatch(
    accountId: string,
    progress: readonly ProgressRecord[],
    library: readonly LibraryRecord[],
    lists: readonly ListRecord[] = [],
    listItems: readonly ListItemRecord[] = [],
    releaseNotifications: readonly ReleaseNotificationRecord[] = [],
    ratings: readonly RatingRecord[] = [],
  ): Promise<PushResponse> {
    const readStmts: D1PreparedStatementLike[] = [
      this.#db
        .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
        .bind(accountId),
    ];

    const queueRead = <TRecord extends TimestampedRecord>(
      spec: CompiledSyncTableSpec<TRecord>,
      records: readonly TRecord[],
    ): number => {
      if (records.length === 0) {
        return -1;
      }
      const index = readStmts.length;
      readStmts.push(buildSelectStatement(this.#db, spec, accountId));
      return index;
    };

    const progressIdx = queueRead(PROGRESS_SPEC, progress);
    const libraryIdx = queueRead(LIBRARY_SPEC, library);
    const listsIdx = queueRead(LISTS_SPEC, lists);
    const listItemsIdx = queueRead(LIST_ITEMS_SPEC, listItems);
    const releaseNotificationsIdx = queueRead(
      RELEASE_NOTIFICATIONS_SPEC,
      releaseNotifications,
    );
    const ratingsIdx = queueRead(RATINGS_SPEC, ratings);

    const readResults = await this.#db.batch(readStmts);
    const cursorRow = readResults[0]?.results[0];
    if (cursorRow === undefined || !isRecord(cursorRow)) {
      throw new Error("Account not found");
    }
    const initialCursor = readNumber(cursorRow, "sync_cursor");

    const rowsAt = (index: number): readonly unknown[] =>
      index >= 0 ? (readResults[index]?.results ?? []) : [];

    const items: PreparedPushItem[] = [
      ...filterAndPrepareTablePushItems(
        this.#db,
        PROGRESS_SPEC,
        accountId,
        progress,
        rowsAt(progressIdx),
      ),
      ...filterAndPrepareTablePushItems(
        this.#db,
        LIBRARY_SPEC,
        accountId,
        library,
        rowsAt(libraryIdx),
      ),
      ...filterAndPrepareTablePushItems(
        this.#db,
        LISTS_SPEC,
        accountId,
        lists,
        rowsAt(listsIdx),
      ),
      ...filterAndPrepareTablePushItems(
        this.#db,
        LIST_ITEMS_SPEC,
        accountId,
        listItems,
        rowsAt(listItemsIdx),
      ),
      ...filterAndPrepareTablePushItems(
        this.#db,
        RELEASE_NOTIFICATIONS_SPEC,
        accountId,
        releaseNotifications,
        rowsAt(releaseNotificationsIdx),
      ),
      ...filterAndPrepareTablePushItems(
        this.#db,
        RATINGS_SPEC,
        accountId,
        ratings,
        rowsAt(ratingsIdx),
      ),
    ];

    return runBatchPush(this.#db, accountId, items, initialCursor);
  }

  async pullSince(accountId: string, since: number): Promise<PullResponse> {
    const [
      cursorResult,
      progressResult,
      libraryResult,
      listsResult,
      listItemsResult,
      releaseNotificationsResult,
      ratingsResult,
    ] = await this.#db.batch([
      this.#db
        .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
        .bind(accountId),
      buildSelectStatement(this.#db, PROGRESS_SPEC, accountId, since),
      buildSelectStatement(this.#db, LIBRARY_SPEC, accountId, since),
      buildSelectStatement(this.#db, LISTS_SPEC, accountId, since),
      buildSelectStatement(this.#db, LIST_ITEMS_SPEC, accountId, since),
      buildSelectStatement(
        this.#db,
        RELEASE_NOTIFICATIONS_SPEC,
        accountId,
        since,
      ),
      buildSelectStatement(this.#db, RATINGS_SPEC, accountId, since),
    ]);

    const cursorRow = cursorResult?.results[0];
    if (cursorRow === undefined || !isRecord(cursorRow)) {
      throw new Error("Account not found");
    }

    return {
      cursor: readNumber(cursorRow, "sync_cursor"),
      progress: (progressResult?.results ?? []).map(PROGRESS_SPEC.decode),
      library: (libraryResult?.results ?? []).map(LIBRARY_SPEC.decode),
      lists: (listsResult?.results ?? []).map(LISTS_SPEC.decode),
      list_items: (listItemsResult?.results ?? []).map(LIST_ITEMS_SPEC.decode),
      release_notifications: (
        releaseNotificationsResult?.results ?? []
      ).map(RELEASE_NOTIFICATIONS_SPEC.decode),
      ratings: (ratingsResult?.results ?? []).map(RATINGS_SPEC.decode),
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
               watch_month_ms = NULL,
               watch_year_ms = NULL,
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
    const [
      accountResult,
      sessionCountResult,
      progressResult,
      libraryResult,
      listsResult,
      listItemsResult,
      releaseNotificationsResult,
      ratingsResult,
    ] = await this.#db.batch([
      this.#db
        .prepare(
          `SELECT id, email, created_at_ms, sync_cursor
           FROM accounts
           WHERE id = ?`,
        )
        .bind(accountId),
      this.#db
        .prepare(
          `SELECT COUNT(*) AS active_sessions
           FROM sessions
           WHERE account_id = ? AND expires_at_ms > ?`,
        )
        .bind(accountId, nowMs),
      buildSelectStatement(this.#db, PROGRESS_SPEC, accountId),
      buildSelectStatement(this.#db, LIBRARY_SPEC, accountId),
      buildSelectStatement(this.#db, LISTS_SPEC, accountId),
      buildSelectStatement(this.#db, LIST_ITEMS_SPEC, accountId),
      buildSelectStatement(this.#db, RELEASE_NOTIFICATIONS_SPEC, accountId),
      buildSelectStatement(this.#db, RATINGS_SPEC, accountId),
    ]);

    const accountRow = accountResult?.results[0];
    if (accountRow === undefined || !isRecord(accountRow)) {
      throw new Error("Account not found");
    }
    const sessionCountRow = sessionCountResult?.results[0];
    if (sessionCountRow === undefined || !isRecord(sessionCountRow)) {
      throw new Error("Failed to count active sessions");
    }

    return {
      exported_at_ms: nowMs,
      account: decodeAccountPublic(accountRow),
      cursor: readNumber(accountRow, "sync_cursor"),
      active_sessions: readNumber(sessionCountRow, "active_sessions"),
      progress: (progressResult?.results ?? []).map(PROGRESS_SPEC.decode),
      library: (libraryResult?.results ?? []).map(LIBRARY_SPEC.decode),
      lists: (listsResult?.results ?? []).map(LISTS_SPEC.decode),
      list_items: (listItemsResult?.results ?? []).map(LIST_ITEMS_SPEC.decode),
      release_notifications: (
        releaseNotificationsResult?.results ?? []
      ).map(RELEASE_NOTIFICATIONS_SPEC.decode),
      ratings: (ratingsResult?.results ?? []).map(RATINGS_SPEC.decode),
    };
  }

  async deleteAccount(accountId: string): Promise<void> {
    await this.#db.batch([
      this.#db
        .prepare(`DELETE FROM sessions WHERE account_id = ?`)
        .bind(accountId),
      this.#db
        .prepare(`DELETE FROM progress WHERE account_id = ?`)
        .bind(accountId),
      this.#db
        .prepare(`DELETE FROM library WHERE account_id = ?`)
        .bind(accountId),
      this.#db
        .prepare(`DELETE FROM list_items WHERE account_id = ?`)
        .bind(accountId),
      this.#db
        .prepare(`DELETE FROM lists WHERE account_id = ?`)
        .bind(accountId),
      this.#db
        .prepare(`DELETE FROM release_notifications WHERE account_id = ?`)
        .bind(accountId),
      this.#db
        .prepare(`DELETE FROM ratings WHERE account_id = ?`)
        .bind(accountId),
      this.#db.prepare(`DELETE FROM accounts WHERE id = ?`).bind(accountId),
    ]);
  }
}
