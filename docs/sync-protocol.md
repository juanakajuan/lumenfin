# Lumenfin sync protocol specification

This reference defines the HTTP API, JSON schemas, conflict rules, and resume rules for Lumenfin account sync. Desktop and iOS clients use this protocol to sync watch progress and library items across devices.

## Authentication and headers

All request and response bodies use UTF-8 JSON with `Content-Type: application/json`.

Protected endpoints require a bearer token in the `Authorization` header:

```http
Authorization: Bearer <token>
```

Error responses return a JSON object with an `error` string:

```json
{
	"error": "Invalid email or password."
}
```

## Data models

### Account

| Field | Type | Description |
| --- | --- | --- |
| `id` | `string` | Unique account identifier. |
| `email` | `string` | Lowercase account email address. |
| `created_at_ms` | `integer` | Account creation time in Unix epoch milliseconds. |

### ProgressRecord

A `ProgressRecord` tracks playback state for one `(kind, meta_id, video_id)` tuple.

| Field | Type | Description |
| --- | --- | --- |
| `kind` | `string` | Media kind, such as `"movie"` or `"series"`. |
| `meta_id` | `string` | Catalog metadata identifier, such as `"tt0903747"`. |
| `video_id` | `string` | Episode or movie video identifier, such as `"tt0903747:1:1"`. |
| `title` | `string` | Display title of the movie or series. |
| `poster` | `string \| null` | Poster URL, or `null` when absent. Do not omit the key. |
| `position_ms` | `integer` | Exact playback position in milliseconds. Must be `>= 0`. |
| `duration_ms` | `integer` | Total media duration in milliseconds. Must be `>= 0`. |
| `watched` | `boolean` | Explicit watched flag. Never set automatically from a percentage threshold. |
| `times_watched` | `integer` | Number of explicit completions. Must be `>= 0`. |
| `updated_at_ms` | `integer` | Client write timestamp in Unix epoch milliseconds. |
| `removed` | `boolean` | Soft-delete tombstone flag. |

### LibraryRecord

A `LibraryRecord` tracks library membership for one `(kind, meta_id)` tuple.

| Field | Type | Description |
| --- | --- | --- |
| `kind` | `string` | Media kind, such as `"movie"` or `"series"`. |
| `meta_id` | `string` | Catalog metadata identifier. |
| `title` | `string` | Display title of the media item. |
| `poster` | `string \| null` | Poster URL, or `null` when absent. Do not omit the key. |
| `removed` | `boolean` | Soft-delete tombstone flag. Set `true` when the user removes an item from the library. |
| `updated_at_ms` | `integer` | Client write timestamp in Unix epoch milliseconds. |

## Endpoints

### `GET /v1/health`

Check whether the sync server is reachable. No authentication is required.

Response `200 OK`:

```json
{
	"ok": true,
	"service": "lumenfin-sync"
}
```

### `POST /v1/auth/register`

Create a new account and return a session token. No authentication is required.

Request body:

```json
{
	"email": "user@example.com",
	"password": "correct-horse-battery-staple",
	"confirm_password": "correct-horse-battery-staple"
}
```

Response `201 Created`:

```json
{
	"account": {
		"id": "acc_01J...",
		"email": "user@example.com",
		"created_at_ms": 1765872000000
	},
	"token": "tok_...",
	"expires_at_ms": 1768464000000
}
```

Status codes:

- `201 Created`: Account created and session issued.
- `400 Bad Request`: Email is invalid, password is too short, or `confirm_password` does not match `password`.
- `409 Conflict`: An account with `email` already exists.

### `POST /v1/auth/login`

Authenticate an existing account and return a session token. No authentication is required.

Request body:

```json
{
	"email": "user@example.com",
	"password": "correct-horse-battery-staple"
}
```

Response `200 OK`:

```json
{
	"account": {
		"id": "acc_01J...",
		"email": "user@example.com",
		"created_at_ms": 1765872000000
	},
	"token": "tok_...",
	"expires_at_ms": 1768464000000
}
```

Status codes:

- `200 OK`: Credentials verified and session issued.
- `400 Bad Request`: Missing or malformed `email` or `password`.
- `401 Unauthorized`: Email or password is incorrect.

### `POST /v1/auth/logout`

Revoke the active bearer token. Authentication is required.

Response `200 OK`:

```json
{
	"ok": true,
	"service": "lumenfin-sync"
}
```

Status codes:

- `200 OK`: Token revoked.
- `401 Unauthorized`: Token is missing, expired, or already revoked.

### `GET /v1/auth/me`

Return the authenticated account and token expiry. Authentication is required.

Response `200 OK`:

```json
{
	"account": {
		"id": "acc_01J...",
		"email": "user@example.com",
		"created_at_ms": 1765872000000
	},
	"expires_at_ms": 1768464000000
}
```

Status codes:

- `200 OK`: Session is valid.
- `401 Unauthorized`: Token is missing, expired, or revoked.

### `PUT /v1/sync/progress`

Upsert one `ProgressRecord`. Authentication is required.

Request body:

```json
{
	"kind": "series",
	"meta_id": "tt0903747",
	"video_id": "tt0903747:1:1",
	"title": "Breaking Bad",
	"poster": "https://images.metahub.space/poster/medium/tt0903747/img",
	"position_ms": 1770000,
	"duration_ms": 1800000,
	"watched": false,
	"times_watched": 0,
	"updated_at_ms": 1765872401000,
	"removed": false
}
```

Response `200 OK`:

```json
{
	"applied": true,
	"cursor": 42,
	"record": {
		"kind": "series",
		"meta_id": "tt0903747",
		"video_id": "tt0903747:1:1",
		"title": "Breaking Bad",
		"poster": "https://images.metahub.space/poster/medium/tt0903747/img",
		"position_ms": 1770000,
		"duration_ms": 1800000,
		"watched": false,
		"times_watched": 0,
		"updated_at_ms": 1765872401000,
		"removed": false
	}
}
```

If the server already holds a newer `updated_at_ms` for `(kind, meta_id, video_id)`, the server sets `applied` to `false` and returns the stored winning `record`.

Status codes:

- `200 OK`: Record evaluated and winning state returned.
- `400 Bad Request`: Required field missing or negative integer supplied.
- `401 Unauthorized`: Token is missing, expired, or revoked.

### `POST /v1/sync/push`

Upsert a batch of progress records and library records. Authentication is required.

Request body:

```json
{
	"progress": [
		{
			"kind": "series",
			"meta_id": "tt0903747",
			"video_id": "tt0903747:1:1",
			"title": "Breaking Bad",
			"poster": "https://images.metahub.space/poster/medium/tt0903747/img",
			"position_ms": 1770000,
			"duration_ms": 1800000,
			"watched": false,
			"times_watched": 0,
			"updated_at_ms": 1765872401000,
			"removed": false
		}
	],
	"library": [
		{
			"kind": "series",
			"meta_id": "tt0903747",
			"title": "Breaking Bad",
			"poster": "https://images.metahub.space/poster/medium/tt0903747/img",
			"removed": false,
			"updated_at_ms": 1765872401000
		}
	]
}
```

Response `200 OK`:

```json
{
	"applied_progress": 1,
	"applied_library": 1,
	"cursor": 44
}
```

Status codes:

- `200 OK`: Batch processed.
- `400 Bad Request`: Malformed payload or invalid record fields.
- `401 Unauthorized`: Token is missing, expired, or revoked.

### `GET /v1/sync/pull?since=<cursor>`

Fetch all progress and library changes with a server cursor greater than `since`. Authentication is required. Pass `since=0` on the first sync for a device.

Response `200 OK`:

```json
{
	"cursor": 44,
	"progress": [
		{
			"kind": "series",
			"meta_id": "tt0903747",
			"video_id": "tt0903747:1:1",
			"title": "Breaking Bad",
			"poster": "https://images.metahub.space/poster/medium/tt0903747/img",
			"position_ms": 1770000,
			"duration_ms": 1800000,
			"watched": false,
			"times_watched": 0,
			"updated_at_ms": 1765872401000,
			"removed": false
		}
	],
	"library": [
		{
			"kind": "series",
			"meta_id": "tt0903747",
			"title": "Breaking Bad",
			"poster": "https://images.metahub.space/poster/medium/tt0903747/img",
			"removed": false,
			"updated_at_ms": 1765872401000
		}
	]
}
```

Status codes:

- `200 OK`: Delta records returned with the latest server `cursor`.
- `400 Bad Request`: `since` is not a non-negative integer.
- `401 Unauthorized`: Token is missing, expired, or revoked.

## Exact-position resume invariant

All Lumenfin clients must enforce these rules:

1. Store the exact playback position in `position_ms` whenever playback pauses, seeks, ticks on the sync interval, or closes.
2. Seek to the exact `position_ms` value when the user taps Resume.
3. Never set `watched` to `true` from a percentage threshold. For example, a 30-minute episode stopped at 29 minutes 30 seconds (`position_ms: 1770000`, `duration_ms: 1800000`) stays `watched: false` and resumes at 29 minutes 30 seconds.
4. Never auto-advance to the next episode when the user taps Resume. Only move to the next episode when the user explicitly selects Next Episode or selects another episode from the episode list.

## Conflict resolution and delta cursors

Conflict resolution uses Last-Write-Wins on `updated_at_ms`:

1. Each progress key is `(kind, meta_id, video_id)`. Each library key is `(kind, meta_id)`.
2. On write, the server compares the incoming `updated_at_ms` against the stored `updated_at_ms`.
3. The server applies the write only when incoming `updated_at_ms >= stored.updated_at_ms`.
4. Every applied write increments a per-account monotonic integer `cursor` on the server.
5. Clients persist the last `cursor` returned by `GET /v1/sync/pull` and pass it as `since=<cursor>` on the next pull.
6. Clients represent deletions with `removed: true` and a fresh `updated_at_ms` so other devices receive the tombstone on their next pull.

## Local testing and Cloudflare deployment

### Run locally

Start the local Node.js sync server before running local client tests:

```bash
node sync-server/dev-server.mjs
```

Verify the server responds on `/v1/health`:

```bash
curl -s http://127.0.0.1:8787/v1/health
```

### Deploy to Cloudflare Workers and D1

Use the `cf` CLI to create the D1 database, apply migrations, and deploy `sync-server/`:

1. Authenticate with Cloudflare if you have not signed in yet:

```bash
cf auth login
```

2. Create the D1 database and note its returned database ID:

```bash
cf d1 create --name lumenfin-sync
```

3. Set the returned database ID in `sync-server/cloudflare.config.ts`, then apply `sync-server/schema.sql`:

```bash
cd sync-server
cf d1 query <database-id> --sql "$(cat ./schema.sql)"
```

4. Deploy the Worker from `sync-server/`:

```bash
cf deploy
```

5. Verify the deployed Worker health endpoint:

```bash
curl -s https://<your-worker-host>/v1/health
```

## iOS integration guide

Copy `docs/ios/LumenfinSyncClient.swift` into `ios/Lumenfin/Core/LumenfinSyncClient.swift`.

### Wire `AppStore.swift`

Add the sync client, stored session token, and last cursor to `AppStore`. Replace the percentage-based resume check in `startPlayback(meta:episode:stream:)` with exact-position resume:

```swift
// In AppStore.swift
@ObservationIgnored private let syncClient: LumenfinSyncClient
private var syncCursor: Int64 = 0

// Exact-position resume: never check `isCompleted` or percentage thresholds,
// and never auto-advance to the next episode on Resume.
public func exactResumeSeconds(for meta: MediaMeta, videoId: String) -> Double {
	guard let existing = history.first(where: {
		$0.meta.kind == meta.kind && $0.meta.id == meta.id && $0.videoId == videoId
	}) else {
		return 0
	}
	let record = SyncProgressRecord(
		kind: existing.meta.kind,
		metaId: existing.meta.id,
		videoId: existing.videoId,
		title: existing.meta.name,
		poster: existing.meta.poster?.absoluteString,
		positionMs: Int64(max(0, existing.positionSeconds) * 1000.0),
		durationMs: Int64(max(0, existing.durationSeconds) * 1000.0),
		watched: false,
		timesWatched: 0,
		updatedAtMs: Int64(existing.updatedAt.timeIntervalSince1970 * 1000.0),
		removed: false
	)
	return LumenfinSyncLogic.exactResumePositionSeconds(for: record)
}

public func pushProgressToSync(
	meta: MediaMeta,
	videoId: String,
	positionSeconds: Double,
	durationSeconds: Double
) async {
	let record = SyncProgressRecord(
		kind: meta.kind,
		metaId: meta.id,
		videoId: videoId,
		title: meta.name,
		poster: meta.poster?.absoluteString,
		positionMs: Int64(max(0, positionSeconds) * 1000.0),
		durationMs: Int64(max(0, durationSeconds) * 1000.0),
		watched: false,
		timesWatched: 0,
		updatedAtMs: Int64(Date().timeIntervalSince1970 * 1000.0),
		removed: false
	)
	if let response = try? await syncClient.pushProgress(record) {
		syncCursor = max(syncCursor, response.cursor)
	}
}

public func pullFromSync() async throws {
	let delta = try await syncClient.pull(since: syncCursor)
	let mergedProgress = LumenfinSyncLogic.mergeProgress(
		local: localProgressRecords(),
		remote: delta.progress
	)
	let mergedLibrary = LumenfinSyncLogic.mergeLibrary(
		local: localLibraryRecords(),
		remote: delta.library
	)
	applyMergedSyncState(progress: mergedProgress, library: mergedLibrary)
	syncCursor = max(syncCursor, delta.cursor)
	saveProfile()
}
```

### Wire `PlayerView.swift`

In `PlayerView.swift`, call `store.pushProgressToSync(...)` inside `persistProgress(force:)` so exact `position_ms` is pushed on pause, seek, and close. Keep `AVPlayer.seek(to:toleranceBefore:.zero,toleranceAfter:.zero)` so playback lands on the exact millisecond:

```swift
// In PlayerView.swift
private func persistProgress(force: Bool) {
	guard controller.duration > 1 else { return }
	if force || controller.currentTime > 0 {
		let position = controller.currentTime
		let duration = controller.duration
		store.recordProgress(
			meta: session.meta,
			episode: session.episode,
			stream: session.stream,
			positionSeconds: position,
			durationSeconds: duration
		)
		Task {
			await store.pushProgressToSync(
				meta: session.meta,
				videoId: session.videoId,
				positionSeconds: position,
				durationSeconds: duration
			)
		}
	}
}
```
