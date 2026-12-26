import {
  isRecord,
  type AccountExportResponse,
  type AccountPublic,
  type AccountWithHash,
  type AuthenticatedSessionAccount,
  type ClearHistoryResponse,
  type D1BindValue,
  type D1DatabaseLike,
  type D1ResultLike,
  type PushRequest,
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
  ): Promise<AuthenticatedSessionAccount | null>;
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

const TEXT_ENCODER = new TextEncoder();
const MAX_BATCH_CHUNK_ROWS = 1_000;
const MAX_BATCH_CHUNK_JSON_BYTES = 250 * 1024;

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
  readonly batchReadSql: string;
  readonly batchUpsertSql: string;
  readonly advanceCursorSql: string;
  readonly selectAllSql: string;
  readonly selectSinceSql: string;
  readonly selectByKeySql: string;
}

interface JsonBatchChunk {
  readonly json: string;
  readonly rows: number;
  readonly bytes: number;
}

interface PreparedReadStatement {
  readonly statement: D1PreparedStatementLike;
  readonly bytes: number;
}

interface TableWriteChunk {
  readonly table: SyncTableName;
  readonly batchUpsertSql: string;
  readonly advanceCursorSql: string;
  readonly chunk: JsonBatchChunk;
}

interface KeyedRecord<TRecord extends TimestampedRecord> {
  readonly key: string;
  readonly record: TRecord;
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
  const readKeyColumns = spec.keyColumns
    .map((col, idx) => `json_extract(je.value, '$[${idx}]') AS ${col}`)
    .join(",\n        ");
  const storedColumns = spec.columns.map((col) => `stored.${col}`).join(", ");
  const storedKeyMatch = spec.keyColumns
    .map((col) => `stored.${col} = incoming.${col}`)
    .join(" AND ");
  const incomingColumns = spec.columns
    .map((col, idx) => `json_extract(je.value, '$[${idx}]') AS ${col}`)
    .join(",\n        ");
  const existingJoinMatch = spec.keyColumns
    .map((col) => `existing.${col} = inc.${col}`)
    .join(" AND ");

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
    batchReadSql: `WITH incoming AS (
        SELECT
          ${readKeyColumns}
        FROM json_each(?) AS je
      )
      SELECT ${storedColumns}
      FROM incoming
      CROSS JOIN ${spec.table} AS stored
      WHERE stored.account_id = ? AND ${storedKeyMatch}`,
    batchUpsertSql: `WITH incoming AS (
        SELECT
          je.key AS ord,
          ${incomingColumns}
        FROM json_each(?) AS je
      ),
      eligible AS MATERIALIZED (
        SELECT
          inc.*,
          a.sync_cursor + ROW_NUMBER() OVER (ORDER BY inc.ord ASC) AS next_seq
        FROM incoming inc
        INNER JOIN accounts a ON a.id = ?
        LEFT JOIN ${spec.table} existing
          ON existing.account_id = a.id AND ${existingJoinMatch}
        WHERE existing.account_id IS NULL
           OR inc.updated_at_ms >= existing.updated_at_ms
      )
      INSERT INTO ${spec.table} (
        account_id, ${columnList}, server_seq
      )
      SELECT
        ?, ${columnList}, next_seq
      FROM eligible
      WHERE true
      ON CONFLICT (${conflictTarget}) DO UPDATE SET
        ${updateAssignments}
      WHERE excluded.updated_at_ms >= ${spec.table}.updated_at_ms`,
    advanceCursorSql: `UPDATE accounts
      SET sync_cursor = MAX(
        sync_cursor,
        COALESCE((SELECT MAX(server_seq) FROM ${spec.table} WHERE account_id = ?), sync_cursor)
      )
      WHERE id = ?
      RETURNING sync_cursor`,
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

function decodeAuthenticatedSessionAccount(
  raw: unknown,
): AuthenticatedSessionAccount {
  if (!isRecord(raw)) {
    throw new Error("Expected session account row object");
  }
  return {
    account: decodeAccountPublic(raw),
    expires_at_ms: readNumber(raw, "expires_at_ms"),
    sync_cursor: readNumber(raw, "sync_cursor"),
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

function decodeLibraryRow(raw: unknown, label: string): LibraryRecord {
  if (!isRecord(raw)) {
    throw new Error(`Expected ${label} row object`);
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
    ...decodeLibraryRow(raw, "list item"),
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

function mediaTable(
  table: "library" | "release_notifications",
  label: string,
): CompiledSyncTableSpec<LibraryRecord> {
  return compileSyncTableSpec({
    table,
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
    decode: (raw) => decodeLibraryRow(raw, label),
  });
}

const LIBRARY_SPEC = mediaTable("library", "library");
const RELEASE_NOTIFICATIONS_SPEC = mediaTable(
  "release_notifications",
  "release notification",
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

function encodeJsonChunks(
  rows: readonly (readonly D1BindValue[])[],
  maxRows = MAX_BATCH_CHUNK_ROWS,
  maxBytes = MAX_BATCH_CHUNK_JSON_BYTES,
): JsonBatchChunk[] {
  if (rows.length === 0) {
    return [];
  }
  const chunks: JsonBatchChunk[] = [];
  let current: string[] = [];
  let currentBytes = 2;

  for (const row of rows) {
    const serialized = JSON.stringify(row);
    const rowBytes = TEXT_ENCODER.encode(serialized).byteLength;
    const addedBytes = current.length === 0 ? rowBytes : rowBytes + 1;
    if (
      current.length > 0 &&
      (current.length >= maxRows || currentBytes + addedBytes > maxBytes)
    ) {
      chunks.push({
        json: `[${current.join(",")}]`,
        rows: current.length,
        bytes: currentBytes,
      });
      current = [serialized];
      currentBytes = 2 + rowBytes;
    } else {
      current.push(serialized);
      currentBytes += addedBytes;
    }
  }

  if (current.length > 0) {
    chunks.push({
      json: `[${current.join(",")}]`,
      rows: current.length,
      bytes: currentBytes,
    });
  }
  return chunks;
}

function dedupeIncomingRecords<TRecord extends TimestampedRecord>(
  spec: CompiledSyncTableSpec<TRecord>,
  records: readonly TRecord[],
): KeyedRecord<TRecord>[] {
  if (records.length === 0) {
    return [];
  }
  const byKey = new Map<string, TRecord>();
  for (const item of records) {
    const key = recordKey(spec, item);
    const prev = byKey.get(key);
    if (prev === undefined || item.updated_at_ms >= prev.updated_at_ms) {
      byKey.set(key, item);
    }
  }
  const deduped: KeyedRecord<TRecord>[] = [];
  for (const [key, record] of byKey) {
    deduped.push({ key, record });
  }
  return deduped;
}

function filterTableRecords<TRecord extends TimestampedRecord>(
  spec: CompiledSyncTableSpec<TRecord>,
  dedupedRecords: readonly KeyedRecord<TRecord>[],
  existingRows: readonly unknown[],
): TRecord[] {
  if (dedupedRecords.length === 0) {
    return [];
  }
  const existingByKey = new Map<string, TRecord>();
  for (const raw of existingRows) {
    const decoded = spec.decode(raw);
    existingByKey.set(recordKey(spec, decoded), decoded);
  }

  const toWrite: TRecord[] = [];
  for (const { key, record } of dedupedRecords) {
    const existing = existingByKey.get(key);
    if (
      existing !== undefined &&
      (existing.updated_at_ms > record.updated_at_ms ||
        recordsEqual(spec, existing, record))
    ) {
      continue;
    }
    toWrite.push(record);
  }
  return toWrite;
}

async function executeChunkedReadBatches(
  db: D1DatabaseLike,
  entries: readonly PreparedReadStatement[],
): Promise<D1ResultLike[]> {
  const allResults: D1ResultLike[] = [];
  let batch: D1PreparedStatementLike[] = [];
  let batchBytes = 0;

  const flush = async (): Promise<void> => {
    if (batch.length === 0) {
      return;
    }
    const results = await db.batch(batch);
    if (results.length !== batch.length || results.some((r) => !r.success)) {
      throw new Error("Incomplete sync read");
    }
    allResults.push(...results);
    batch = [];
    batchBytes = 0;
  };

  for (const entry of entries) {
    if (
      batch.length > 0 &&
      batchBytes + entry.bytes > MAX_BATCH_CHUNK_JSON_BYTES
    ) {
      await flush();
    }
    batch.push(entry.statement);
    batchBytes += entry.bytes;
  }
  await flush();
  return allResults;
}

function snapshotStatements(
  db: D1DatabaseLike,
  accountId: string,
  since?: number,
): D1PreparedStatementLike[] {
  return [
    PROGRESS_SPEC,
    LIBRARY_SPEC,
    LISTS_SPEC,
    LIST_ITEMS_SPEC,
    RELEASE_NOTIFICATIONS_SPEC,
    RATINGS_SPEC,
  ].map((spec) => since === undefined
    ? db.prepare(spec.selectAllSql).bind(accountId)
    : db.prepare(spec.selectSinceSql).bind(accountId, since)
  );
}

function decodeSnapshot(results: readonly D1ResultLike[]): PushRequest {
  const [progress, library, lists, items, notifications, ratings] = results;
  if (!progress || !library || !lists || !items || !notifications || !ratings) {
    throw new Error("Incomplete sync snapshot");
  }
  return {
    progress: progress.results.map(PROGRESS_SPEC.decode),
    library: library.results.map(LIBRARY_SPEC.decode),
    lists: lists.results.map(LISTS_SPEC.decode),
    list_items: items.results.map(LIST_ITEMS_SPEC.decode),
    release_notifications: notifications.results.map(RELEASE_NOTIFICATIONS_SPEC.decode),
    ratings: ratings.results.map(RATINGS_SPEC.decode),
  };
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
  chunks: readonly TableWriteChunk[],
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

  if (chunks.length === 0) {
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

  const cursorSelectStmt = db.prepare(
    `SELECT sync_cursor FROM accounts WHERE id = ?`,
  );
  let cursor = initialCursor;
  let group: TableWriteChunk[] = [];
  let groupRows = 0;
  let groupBytes = 0;

  const flushGroup = async (): Promise<void> => {
    if (group.length === 0) {
      return;
    }
    const statements: D1PreparedStatementLike[] = [
      cursorSelectStmt.bind(accountId),
    ];
    for (const entry of group) {
      statements.push(
        db
          .prepare(entry.batchUpsertSql)
          .bind(entry.chunk.json, accountId, accountId),
        db.prepare(entry.advanceCursorSql).bind(accountId, accountId),
      );
    }

    const results = await db.batch(statements);
    if (
      results.length !== statements.length ||
      results.some((r) => !r.success)
    ) {
      throw new Error("Incomplete sync write");
    }

    const startRow = results[0]?.results[0];
    if (startRow === undefined || !isRecord(startRow)) {
      throw new Error("Account not found");
    }
    let prevCursor = readNumber(startRow, "sync_cursor");

    for (let i = 0; i < group.length; i++) {
      const entry = group[i];
      const nextRow = results[2 + i * 2]?.results[0];
      if (entry === undefined || nextRow === undefined || !isRecord(nextRow)) {
        throw new Error("Account not found");
      }
      const nextCursor = readNumber(nextRow, "sync_cursor");
      applied[entry.table] += nextCursor - prevCursor;
      prevCursor = nextCursor;
    }

    cursor = prevCursor;
    group = [];
    groupRows = 0;
    groupBytes = 0;
  };

  for (const entry of chunks) {
    if (
      group.length > 0 &&
      (groupRows + entry.chunk.rows > MAX_BATCH_CHUNK_ROWS ||
        groupBytes + entry.chunk.bytes > MAX_BATCH_CHUNK_JSON_BYTES)
    ) {
      await flushGroup();
    }
    group.push(entry);
    groupRows += entry.chunk.rows;
    groupBytes += entry.chunk.bytes;
  }
  await flushGroup();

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
  ): Promise<AuthenticatedSessionAccount | null> {
    const row = await this.#db
      .prepare(
        `SELECT a.id, a.email, a.created_at_ms, a.sync_cursor, s.expires_at_ms
         FROM sessions s
         INNER JOIN accounts a ON a.id = s.account_id
         WHERE s.token_hash = ? AND s.expires_at_ms > ?`,
      )
      .bind(tokenHash, nowMs)
      .first();
    return row === null ? null : decodeAuthenticatedSessionAccount(row);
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
    const readEntries: PreparedReadStatement[] = [
      {
        statement: this.#db
          .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
          .bind(accountId),
        bytes: 0,
      },
    ];

    const queueRead = <TRecord extends TimestampedRecord>(
      spec: CompiledSyncTableSpec<TRecord>,
      records: readonly TRecord[],
    ): ((results: readonly D1ResultLike[]) => TableWriteChunk[]) => {
      if (records.length === 0) return () => [];
      const deduped = dedupeIncomingRecords(spec, records);
      const start = readEntries.length;
      const keyChunks = encodeJsonChunks(
        deduped.map(({ record }) => spec.keyValues(record)),
      );
      const readStmt = this.#db.prepare(spec.batchReadSql);
      for (const chunk of keyChunks) {
        readEntries.push({
          statement: readStmt.bind(chunk.json, accountId),
          bytes: chunk.bytes,
        });
      }
      const end = readEntries.length;
      return (results: readonly D1ResultLike[]): TableWriteChunk[] => {
        const toWrite = filterTableRecords(
          spec,
          deduped,
          results.slice(start, end).flatMap((result) => result.results),
        );
        if (toWrite.length === 0) {
          return [];
        }
        return encodeJsonChunks(
          toWrite.map((record) => spec.columnValues(record)),
        ).map((chunk) => ({
          table: spec.table,
          batchUpsertSql: spec.batchUpsertSql,
          advanceCursorSql: spec.advanceCursorSql,
          chunk,
        }));
      };
    };

    const prepareWrites = [
      queueRead(PROGRESS_SPEC, progress),
      queueRead(LIBRARY_SPEC, library),
      queueRead(LISTS_SPEC, lists),
      queueRead(LIST_ITEMS_SPEC, listItems),
      queueRead(RELEASE_NOTIFICATIONS_SPEC, releaseNotifications),
      queueRead(RATINGS_SPEC, ratings),
    ];

    const readResults = await executeChunkedReadBatches(this.#db, readEntries);
    const cursorRow = readResults[0]?.results[0];
    if (cursorRow === undefined || !isRecord(cursorRow)) {
      throw new Error("Account not found");
    }
    const initialCursor = readNumber(cursorRow, "sync_cursor");

    const writeChunks = prepareWrites.flatMap((prepare) =>
      prepare(readResults),
    );
    return runBatchPush(this.#db, accountId, writeChunks, initialCursor);
  }

  async pullSince(accountId: string, since: number): Promise<PullResponse> {
    const [cursorResult, ...snapshot] = await this.#db.batch([
      this.#db
        .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
        .bind(accountId),
      ...snapshotStatements(this.#db, accountId, since),
    ]);

    const cursorRow = cursorResult?.results[0];
    if (cursorRow === undefined || !isRecord(cursorRow)) {
      throw new Error("Account not found");
    }

    return {
      cursor: readNumber(cursorRow, "sync_cursor"),
      ...decodeSnapshot(snapshot),
    };
  }

  async clearProgressHistory(
    accountId: string,
    nowMs: number,
  ): Promise<ClearHistoryResponse> {
    const [beforeResult, , cursorResult] = await this.#db.batch([
      this.#db
        .prepare(`SELECT sync_cursor FROM accounts WHERE id = ?`)
        .bind(accountId),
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
               server_seq = targets.next_seq
           FROM targets
           WHERE progress.account_id = ?
             AND progress.kind = targets.kind
             AND progress.video_id = targets.video_id
             AND progress.removed = 0`,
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

    const beforeRow = beforeResult?.results[0];
    const cursorRow = cursorResult?.results[0];
    if (
      beforeRow === undefined ||
      !isRecord(beforeRow) ||
      cursorRow === undefined ||
      !isRecord(cursorRow)
    ) {
      throw new Error("Account not found");
    }

    const beforeCursor = readNumber(beforeRow, "sync_cursor");
    const afterCursor = readNumber(cursorRow, "sync_cursor");

    return {
      ok: true,
      cleared: afterCursor - beforeCursor,
      cursor: afterCursor,
    };
  }

  async exportAccountData(
    accountId: string,
    nowMs: number,
  ): Promise<AccountExportResponse> {
    const [accountResult, sessionCountResult, ...snapshot] = await this.#db.batch([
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
      ...snapshotStatements(this.#db, accountId),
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
      ...decodeSnapshot(snapshot),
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
