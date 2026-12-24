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

export interface SessionAccount {
  readonly account: AccountPublic;
  readonly expires_at_ms: number;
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
  readonly lists: readonly ListRecord[];
  readonly list_items: readonly ListItemRecord[];
  readonly release_notifications: readonly ReleaseNotificationRecord[];
  readonly ratings: readonly RatingRecord[];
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
  readonly watch_periods?: {
    readonly month_ms: number;
    readonly year_ms: number;
  };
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

export interface ListRecord {
  readonly id: string;
  readonly name: string;
  readonly position: number;
  readonly removed: boolean;
  readonly updated_at_ms: number;
}

export interface ListItemRecord {
  readonly list_id: string;
  readonly kind: string;
  readonly meta_id: string;
  readonly title: string;
  readonly poster: string | null;
  readonly removed: boolean;
  readonly updated_at_ms: number;
}

export interface ReleaseNotificationRecord {
  readonly kind: string;
  readonly meta_id: string;
  readonly title: string;
  readonly poster: string | null;
  readonly removed: boolean;
  readonly updated_at_ms: number;
}

export type StarRating = 1 | 2 | 3 | 4 | 5;

export function isStarRating(value: unknown): value is StarRating {
  return (
    value === 1 || value === 2 || value === 3 || value === 4 || value === 5
  );
}

export interface RatingRecord {
  readonly kind: string;
  readonly meta_id: string;
  readonly title: string;
  readonly poster: string | null;
  readonly stars: StarRating | null;
  readonly updated_at_ms: number;
}

export interface PushRequest {
  readonly progress: readonly ProgressRecord[];
  readonly library: readonly LibraryRecord[];
  readonly lists: readonly ListRecord[];
  readonly list_items: readonly ListItemRecord[];
  readonly release_notifications: readonly ReleaseNotificationRecord[];
  readonly ratings: readonly RatingRecord[];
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
  readonly applied_lists: number;
  readonly applied_list_items: number;
  readonly applied_release_notifications: number;
  readonly applied_ratings: number;
}

export interface PullResponse {
  readonly cursor: number;
  readonly progress: readonly ProgressRecord[];
  readonly library: readonly LibraryRecord[];
  readonly lists: readonly ListRecord[];
  readonly list_items: readonly ListItemRecord[];
  readonly release_notifications: readonly ReleaseNotificationRecord[];
  readonly ratings: readonly RatingRecord[];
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
const LIST_ID_PATTERN = /^[a-zA-Z0-9_-]{1,64}$/;
const MAX_LIST_NAME_LENGTH = 120;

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

function parseNewPassword(
  obj: Record<string, unknown>,
  field: string,
): ParseResult<string> {
  const value = obj[field];
  if (typeof value !== "string") {
    return fail(`${field} must be a string`);
  }
  if (value.length < MIN_PASSWORD_LENGTH) {
    return fail(`${field} must be at least ${MIN_PASSWORD_LENGTH} characters`);
  }
  if (value.length > MAX_PASSWORD_LENGTH) {
    return fail(`${field} must be at most ${MAX_PASSWORD_LENGTH} characters`);
  }
  return ok(value);
}

function parseExistingPassword(
  obj: Record<string, unknown>,
  field: string,
): ParseResult<string> {
  const value = obj[field];
  if (
    typeof value !== "string" ||
    value.length === 0 ||
    value.length > MAX_PASSWORD_LENGTH
  ) {
    return fail(
      `${field} must be a non-empty string of at most ${MAX_PASSWORD_LENGTH} characters`,
    );
  }
  return ok(value);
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
  if (value === null || value === undefined) {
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

function parseSafeInt(
  obj: Record<string, unknown>,
  field: string,
): ParseResult<number> {
  const value = obj[field];
  if (typeof value !== "number" || !Number.isSafeInteger(value)) {
    return fail(`${field} must be a safe integer`);
  }
  return ok(value);
}

function parseListId(
  obj: Record<string, unknown>,
  field: string,
): ParseResult<string> {
  const value = obj[field];
  if (typeof value !== "string" || !LIST_ID_PATTERN.test(value)) {
    return fail(`${field} must be 1-64 characters matching [a-zA-Z0-9_-]`);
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

function parseArrayField<T>(
  obj: Record<string, unknown>,
  field: string,
  parseItem: (item: unknown) => ParseResult<T>,
  required: boolean,
): ParseResult<readonly T[]> {
  const raw = obj[field];
  if (raw === undefined && !required) {
    return ok([]);
  }
  if (!Array.isArray(raw)) {
    return fail(`${field} must be an array`);
  }
  const items: T[] = [];
  for (let i = 0; i < raw.length; i++) {
    const parsed = parseItem(raw[i]);
    if (!parsed.ok) {
      return fail(`${field}[${i}]: ${parsed.error}`);
    }
    items.push(parsed.value);
  }
  return ok(items);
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
  const password = parseNewPassword(input, "password");
  if (!password.ok) {
    return password;
  }
  const confirmPassword = parseString(input, "confirm_password");
  if (!confirmPassword.ok) {
    return confirmPassword;
  }
  if (password.value !== confirmPassword.value) {
    return fail("password and confirm_password do not match");
  }
  return ok({
    email: email.value,
    password: password.value,
    confirm_password: confirmPassword.value,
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
  const password = parseExistingPassword(input, "password");
  if (!password.ok) {
    return password;
  }
  return ok({
    email: email.value,
    password: password.value,
  });
}

export function parseChangePasswordRequest(
  input: unknown,
): ParseResult<ChangePasswordRequest> {
  if (!isRecord(input)) {
    return fail("request body must be a JSON object");
  }
  const currentPassword = parseExistingPassword(input, "current_password");
  if (!currentPassword.ok) {
    return currentPassword;
  }
  const newPassword = parseNewPassword(input, "new_password");
  if (!newPassword.ok) {
    return newPassword;
  }
  const confirmPassword = parseString(input, "confirm_password");
  if (!confirmPassword.ok) {
    return confirmPassword;
  }
  if (confirmPassword.value !== newPassword.value) {
    return fail("new_password and confirm_password do not match");
  }
  if (newPassword.value === currentPassword.value) {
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
    current_password: currentPassword.value,
    new_password: newPassword.value,
    confirm_password: confirmPassword.value,
    revoke_other_sessions: revokeOtherSessions,
  });
}

export function parseDeleteAccountRequest(
  input: unknown,
): ParseResult<DeleteAccountRequest> {
  if (!isRecord(input)) {
    return fail("request body must be a JSON object");
  }
  const password = parseExistingPassword(input, "password");
  if (!password.ok) {
    return password;
  }
  return ok({ password: password.value });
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
  let periods: ProgressRecord["watch_periods"];
  if (input.watch_periods !== undefined) {
    if (!isRecord(input.watch_periods)) return fail("watch_periods must be an object");
    const month = parseNonNegativeInt(input.watch_periods, "month_ms");
    if (!month.ok) return month;
    const year = parseNonNegativeInt(input.watch_periods, "year_ms");
    if (!year.ok) return year;
    if (month.value > year.value) return fail("month_ms cannot exceed year_ms");
    periods = { month_ms: month.value, year_ms: year.value };
  }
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
    ...(periods && !removed.value ? { watch_periods: periods } : {}),
    updated_at_ms: updatedAtMs.value,
    removed: removed.value,
  });
}

function parseLibraryRecord(input: unknown): ParseResult<LibraryRecord> {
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

function parseListRecord(input: unknown): ParseResult<ListRecord> {
  if (!isRecord(input)) {
    return fail("list record must be a JSON object");
  }
  const id = parseListId(input, "id");
  if (!id.ok) return id;
  const name = parseString(input, "name");
  if (!name.ok) return name;
  if (name.value.length > MAX_LIST_NAME_LENGTH) {
    return fail(`name must be at most ${MAX_LIST_NAME_LENGTH} characters`);
  }
  const position = parseSafeInt(input, "position");
  if (!position.ok) return position;
  const removed = parseBoolean(input, "removed");
  if (!removed.ok) return removed;
  if (!removed.value && name.value.trim().length === 0) {
    return fail("name must be a non-empty string when removed is false");
  }
  const updatedAtMs = parseNonNegativeInt(input, "updated_at_ms");
  if (!updatedAtMs.ok) return updatedAtMs;

  return ok({
    id: id.value,
    name: name.value,
    position: position.value,
    removed: removed.value,
    updated_at_ms: updatedAtMs.value,
  });
}

function parseListItemRecord(input: unknown): ParseResult<ListItemRecord> {
  if (!isRecord(input)) {
    return fail("list item record must be a JSON object");
  }
  const listId = parseListId(input, "list_id");
  if (!listId.ok) return listId;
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
    list_id: listId.value,
    kind: kind.value,
    meta_id: metaId.value,
    title: title.value,
    poster: poster.value,
    removed: removed.value,
    updated_at_ms: updatedAtMs.value,
  });
}

export function parseReleaseNotificationRecord(
  input: unknown,
): ParseResult<ReleaseNotificationRecord> {
  if (!isRecord(input)) {
    return fail("release notification record must be a JSON object");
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

function parseRatingRecord(input: unknown): ParseResult<RatingRecord> {
  if (!isRecord(input)) {
    return fail("rating record must be a JSON object");
  }
  const kind = parseNonEmptyString(input, "kind");
  if (!kind.ok) return kind;
  const metaId = parseNonEmptyString(input, "meta_id");
  if (!metaId.ok) return metaId;
  const title = parseString(input, "title");
  if (!title.ok) return title;
  const poster = parseNullableString(input, "poster");
  if (!poster.ok) return poster;
  const stars = input["stars"];
  if (stars !== null && !isStarRating(stars)) {
    return fail("stars must be null or an integer from 1 to 5");
  }
  const updatedAtMs = parseNonNegativeInt(input, "updated_at_ms");
  if (!updatedAtMs.ok) return updatedAtMs;

  return ok({
    kind: kind.value,
    meta_id: metaId.value,
    title: title.value,
    poster: poster.value,
    stars,
    updated_at_ms: updatedAtMs.value,
  });
}

export function parsePushRequest(input: unknown): ParseResult<PushRequest> {
  if (!isRecord(input)) {
    return fail("request body must be a JSON object");
  }
  const progress = parseArrayField(
    input,
    "progress",
    parseProgressRecord,
    true,
  );
  if (!progress.ok) return progress;
  const library = parseArrayField(input, "library", parseLibraryRecord, true);
  if (!library.ok) return library;
  const lists = parseArrayField(input, "lists", parseListRecord, false);
  if (!lists.ok) return lists;
  const listItems = parseArrayField(
    input,
    "list_items",
    parseListItemRecord,
    false,
  );
  if (!listItems.ok) return listItems;
  const releaseNotifications = parseArrayField(
    input,
    "release_notifications",
    parseReleaseNotificationRecord,
    false,
  );
  if (!releaseNotifications.ok) return releaseNotifications;
  const ratings = parseArrayField(input, "ratings", parseRatingRecord, false);
  if (!ratings.ok) return ratings;

  return ok({
    progress: progress.value,
    library: library.value,
    lists: lists.value,
    list_items: listItems.value,
    release_notifications: releaseNotifications.value,
    ratings: ratings.value,
  });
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
