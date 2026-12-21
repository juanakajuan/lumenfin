export type ParseResult<T> =
  | { readonly ok: true; readonly value: T }
  | { readonly ok: false; readonly error: string };

export interface AccountPublic {
  readonly id: string;
  readonly email: string;
  readonly created_at_ms: number;
}

export interface AccountWithHash extends AccountPublic {
  readonly password_hash: string;
}

export interface AuthSessionResponse {
  readonly account: AccountPublic;
  readonly token: string;
  readonly expires_at_ms: number;
}

export interface RegisterRequest {
  readonly email: string;
  readonly password: string;
  readonly confirm_password: string;
}

export interface LoginRequest {
  readonly email: string;
  readonly password: string;
}

export interface ChangePasswordRequest {
  readonly current_password: string;
  readonly new_password: string;
  readonly confirm_password: string;
  readonly revoke_other_sessions: boolean;
}

export interface DeleteAccountRequest {
  readonly password: string;
}

export interface StoredSession {
  readonly token_hash: string;
  readonly created_at_ms: number;
  readonly expires_at_ms: number;
}

export interface SessionInfo {
  readonly id: string;
  readonly created_at_ms: number;
  readonly expires_at_ms: number;
  readonly current: boolean;
}

export interface SessionsListResponse {
  readonly sessions: readonly SessionInfo[];
}

export interface ChangePasswordResponse {
  readonly ok: true;
  readonly revoked_sessions: number;
}

export interface RevokeSessionsResponse {
  readonly ok: true;
  readonly revoked_sessions: number;
}

export interface RevokeSessionResponse {
  readonly ok: true;
  readonly revoked_current: boolean;
}

export interface ClearHistoryResponse {
  readonly ok: true;
  readonly cleared: number;
  readonly cursor: number;
}

export interface AccountExportResponse {
  readonly exported_at_ms: number;
  readonly account: AccountPublic;
  readonly cursor: number;
  readonly active_sessions: number;
  readonly progress: readonly ProgressRecord[];
  readonly library: readonly LibraryRecord[];
}

export interface ProgressRecord {
  readonly kind: string;
  readonly meta_id: string;
  readonly video_id: string;
  readonly title: string;
  readonly poster: string | null;
  readonly position_ms: number;
  readonly duration_ms: number;
  readonly watched: boolean;
  readonly times_watched: number;
  readonly updated_at_ms: number;
  readonly removed: boolean;
}

export interface LibraryRecord {
  readonly kind: string;
  readonly meta_id: string;
  readonly title: string;
  readonly poster: string | null;
  readonly removed: boolean;
  readonly updated_at_ms: number;
}

export interface PushRequest {
  readonly progress: readonly ProgressRecord[];
  readonly library: readonly LibraryRecord[];
}

export interface ProgressUpsertResponse {
  readonly cursor: number;
  readonly applied: boolean;
  readonly record: ProgressRecord;
}

export interface PushResponse {
  readonly cursor: number;
  readonly applied_progress: number;
  readonly applied_library: number;
}

export interface PullResponse {
  readonly cursor: number;
  readonly progress: readonly ProgressRecord[];
  readonly library: readonly LibraryRecord[];
}

export type D1BindValue = string | number | null;

export interface D1ResultLike<T = Record<string, unknown>> {
  readonly results: readonly T[];
  readonly success: boolean;
}

export interface D1PreparedStatementLike {
  bind(...values: readonly D1BindValue[]): D1PreparedStatementLike;
  first<T = Record<string, unknown>>(): Promise<T | null>;
  all<T = Record<string, unknown>>(): Promise<D1ResultLike<T>>;
  run(): Promise<D1ResultLike>;
}

export interface D1DatabaseLike {
  prepare(query: string): D1PreparedStatementLike;
  batch<T = Record<string, unknown>>(
    statements: readonly D1PreparedStatementLike[],
  ): Promise<readonly D1ResultLike<T>[]>;
}

const MIN_PASSWORD_LENGTH = 8;
const MAX_PASSWORD_LENGTH = 128;

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function ok<T>(value: T): ParseResult<T> {
  return { ok: true, value };
}

function fail<T>(error: string): ParseResult<T> {
  return { ok: false, error };
}

function parseEmail(raw: unknown): ParseResult<string> {
  if (typeof raw !== "string") {
    return fail("email must be a string");
  }
  const normalized = raw.trim().toLowerCase();
  const atIndex = normalized.indexOf("@");
  if (
    normalized.length === 0 ||
    atIndex <= 0 ||
    atIndex !== normalized.lastIndexOf("@")
  ) {
    return fail("email must be a valid email address");
  }
  const domain = normalized.slice(atIndex + 1);
  if (
    domain.length < 3 ||
    !domain.includes(".") ||
    domain.startsWith(".") ||
    domain.endsWith(".")
  ) {
    return fail("email must be a valid email address");
  }
  return ok(normalized);
}

function parseNonEmptyString(
  obj: Record<string, unknown>,
  field: string,
): ParseResult<string> {
  const value = obj[field];
  if (typeof value !== "string" || value.trim().length === 0) {
    return fail(`${field} must be a non-empty string`);
  }
  return ok(value);
}

function parseString(
  obj: Record<string, unknown>,
  field: string,
): ParseResult<string> {
  const value = obj[field];
  if (typeof value !== "string") {
    return fail(`${field} must be a string`);
  }
  return ok(value);
}

function parseNullableString(
  obj: Record<string, unknown>,
  field: string,
): ParseResult<string | null> {
  const value = obj[field];
  if (value === null) {
    return ok(null);
  }
  if (typeof value === "string") {
    return ok(value);
  }
  return fail(`${field} must be a string or null`);
}

function parseNonNegativeInt(
  obj: Record<string, unknown>,
  field: string,
): ParseResult<number> {
  const value = obj[field];
  if (
    typeof value !== "number" ||
    !Number.isSafeInteger(value) ||
    value < 0
  ) {
    return fail(`${field} must be a non-negative integer`);
  }
  return ok(value);
}

function parseBoolean(
  obj: Record<string, unknown>,
  field: string,
): ParseResult<boolean> {
  const value = obj[field];
  if (typeof value !== "boolean") {
    return fail(`${field} must be a boolean`);
  }
  return ok(value);
}

export function parseRegisterRequest(
  input: unknown,
): ParseResult<RegisterRequest> {
  if (!isRecord(input)) {
    return fail("request body must be a JSON object");
  }
  const email = parseEmail(input["email"]);
  if (!email.ok) {
    return email;
  }
  const password = input["password"];
  if (typeof password !== "string") {
    return fail("password must be a string");
  }
  if (password.length < MIN_PASSWORD_LENGTH) {
    return fail(`password must be at least ${MIN_PASSWORD_LENGTH} characters`);
  }
  if (password.length > MAX_PASSWORD_LENGTH) {
    return fail(`password must be at most ${MAX_PASSWORD_LENGTH} characters`);
  }
  const confirmPassword = input["confirm_password"];
  if (typeof confirmPassword !== "string") {
    return fail("confirm_password must be a string");
  }
  if (password !== confirmPassword) {
    return fail("password and confirm_password do not match");
  }
  return ok({
    email: email.value,
    password,
    confirm_password: confirmPassword,
  });
}

export function parseLoginRequest(input: unknown): ParseResult<LoginRequest> {
  if (!isRecord(input)) {
    return fail("request body must be a JSON object");
  }
  const email = parseEmail(input["email"]);
  if (!email.ok) {
    return email;
  }
  const password = input["password"];
  if (
    typeof password !== "string" ||
    password.length === 0 ||
    password.length > MAX_PASSWORD_LENGTH
  ) {
    return fail("password must be a non-empty string");
  }
  return ok({
    email: email.value,
    password,
  });
}

export function parseChangePasswordRequest(
  input: unknown,
): ParseResult<ChangePasswordRequest> {
  if (!isRecord(input)) {
    return fail("request body must be a JSON object");
  }
  const currentPassword = input["current_password"];
  if (
    typeof currentPassword !== "string" ||
    currentPassword.length === 0 ||
    currentPassword.length > MAX_PASSWORD_LENGTH
  ) {
    return fail(
      `current_password must be a non-empty string of at most ${MAX_PASSWORD_LENGTH} characters`,
    );
  }
  const newPassword = input["new_password"];
  if (typeof newPassword !== "string") {
    return fail("new_password must be a string");
  }
  if (newPassword.length < MIN_PASSWORD_LENGTH) {
    return fail(
      `new_password must be at least ${MIN_PASSWORD_LENGTH} characters`,
    );
  }
  if (newPassword.length > MAX_PASSWORD_LENGTH) {
    return fail(
      `new_password must be at most ${MAX_PASSWORD_LENGTH} characters`,
    );
  }
  const confirmPassword = input["confirm_password"];
  if (typeof confirmPassword !== "string") {
    return fail("confirm_password must be a string");
  }
  if (confirmPassword !== newPassword) {
    return fail("new_password and confirm_password do not match");
  }
  if (newPassword === currentPassword) {
    return fail("new_password must differ from current_password");
  }
  const rawRevokeOther = input["revoke_other_sessions"];
  let revokeOtherSessions = true;
  if (rawRevokeOther !== undefined) {
    if (typeof rawRevokeOther !== "boolean") {
      return fail("revoke_other_sessions must be a boolean");
    }
    revokeOtherSessions = rawRevokeOther;
  }
  return ok({
    current_password: currentPassword,
    new_password: newPassword,
    confirm_password: confirmPassword,
    revoke_other_sessions: revokeOtherSessions,
  });
}

export function parseDeleteAccountRequest(
  input: unknown,
): ParseResult<DeleteAccountRequest> {
  if (!isRecord(input)) {
    return fail("request body must be a JSON object");
  }
  const password = input["password"];
  if (
    typeof password !== "string" ||
    password.length === 0 ||
    password.length > MAX_PASSWORD_LENGTH
  ) {
    return fail(
      `password must be a non-empty string of at most ${MAX_PASSWORD_LENGTH} characters`,
    );
  }
  return ok({ password });
}

export function parseSessionId(raw: string): ParseResult<string> {
  if (!/^[0-9a-f]{24}$/.test(raw)) {
    return fail("session id must be a 24-character lowercase hex string");
  }
  return ok(raw);
}

export function parseProgressRecord(
  input: unknown,
): ParseResult<ProgressRecord> {
  if (!isRecord(input)) {
    return fail("progress record must be a JSON object");
  }
  const kind = parseNonEmptyString(input, "kind");
  if (!kind.ok) return kind;
  const metaId = parseNonEmptyString(input, "meta_id");
  if (!metaId.ok) return metaId;
  const videoId = parseNonEmptyString(input, "video_id");
  if (!videoId.ok) return videoId;
  const title = parseString(input, "title");
  if (!title.ok) return title;
  const poster = parseNullableString(input, "poster");
  if (!poster.ok) return poster;
  const positionMs = parseNonNegativeInt(input, "position_ms");
  if (!positionMs.ok) return positionMs;
  const durationMs = parseNonNegativeInt(input, "duration_ms");
  if (!durationMs.ok) return durationMs;
  const watched = parseBoolean(input, "watched");
  if (!watched.ok) return watched;
  const timesWatched = parseNonNegativeInt(input, "times_watched");
  if (!timesWatched.ok) return timesWatched;
  const updatedAtMs = parseNonNegativeInt(input, "updated_at_ms");
  if (!updatedAtMs.ok) return updatedAtMs;
  const removed = parseBoolean(input, "removed");
  if (!removed.ok) return removed;

  return ok({
    kind: kind.value,
    meta_id: metaId.value,
    video_id: videoId.value,
    title: title.value,
    poster: poster.value,
    position_ms: positionMs.value,
    duration_ms: durationMs.value,
    watched: watched.value,
    times_watched: timesWatched.value,
    updated_at_ms: updatedAtMs.value,
    removed: removed.value,
  });
}

export function parseLibraryRecord(input: unknown): ParseResult<LibraryRecord> {
  if (!isRecord(input)) {
    return fail("library record must be a JSON object");
  }
  const kind = parseNonEmptyString(input, "kind");
  if (!kind.ok) return kind;
  const metaId = parseNonEmptyString(input, "meta_id");
  if (!metaId.ok) return metaId;
  const title = parseString(input, "title");
  if (!title.ok) return title;
  const poster = parseNullableString(input, "poster");
  if (!poster.ok) return poster;
  const removed = parseBoolean(input, "removed");
  if (!removed.ok) return removed;
  const updatedAtMs = parseNonNegativeInt(input, "updated_at_ms");
  if (!updatedAtMs.ok) return updatedAtMs;

  return ok({
    kind: kind.value,
    meta_id: metaId.value,
    title: title.value,
    poster: poster.value,
    removed: removed.value,
    updated_at_ms: updatedAtMs.value,
  });
}

export function parsePushRequest(input: unknown): ParseResult<PushRequest> {
  if (!isRecord(input)) {
    return fail("request body must be a JSON object");
  }
  const rawProgress = input["progress"];
  const rawLibrary = input["library"];
  if (!Array.isArray(rawProgress)) {
    return fail("progress must be an array");
  }
  if (!Array.isArray(rawLibrary)) {
    return fail("library must be an array");
  }

  const progress: ProgressRecord[] = [];
  for (let i = 0; i < rawProgress.length; i++) {
    const parsed = parseProgressRecord(rawProgress[i]);
    if (!parsed.ok) {
      return fail(`progress[${i}]: ${parsed.error}`);
    }
    progress.push(parsed.value);
  }

  const library: LibraryRecord[] = [];
  for (let i = 0; i < rawLibrary.length; i++) {
    const parsed = parseLibraryRecord(rawLibrary[i]);
    if (!parsed.ok) {
      return fail(`library[${i}]: ${parsed.error}`);
    }
    library.push(parsed.value);
  }

  return ok({ progress, library });
}

export function parseSinceCursor(raw: string | null): ParseResult<number> {
  if (raw === null || raw.length === 0) {
    return ok(0);
  }
  if (!/^\d+$/.test(raw)) {
    return fail("since must be a non-negative integer");
  }
  const parsed = Number(raw);
  if (!Number.isSafeInteger(parsed) || parsed < 0) {
    return fail("since must be a non-negative integer");
  }
  return ok(parsed);
}
