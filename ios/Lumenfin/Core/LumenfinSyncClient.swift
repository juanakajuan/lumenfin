import Foundation

// MARK: - Errors

public enum SyncError: LocalizedError, Sendable, Equatable {
    case invalidBaseURL
    case invalidCredentials(String)
    case missingAuthToken
    case serverError(statusCode: Int, message: String)
    case httpStatus(Int)
    case networkFailure(String)
    case invalidResponse
    case decodingFailure(String)

    public var errorDescription: String? {
        switch self {
        case .invalidBaseURL:
            return "The sync server URL is not valid."
        case .invalidCredentials(let message):
            return message
        case .missingAuthToken:
            return "Sign in to a Lumenfin account before syncing."
        case .serverError(let statusCode, let message):
            return "Sync server error (\(statusCode)): \(message)"
        case .httpStatus(let statusCode):
            return "Sync server returned HTTP \(statusCode)."
        case .networkFailure(let message):
            return message
        case .invalidResponse:
            return "Unexpected response from the sync server."
        case .decodingFailure(let message):
            return "Failed to decode sync response: \(message)"
        }
    }
}

// MARK: - Wire Models

public struct SyncAccount: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public let email: String
    public let createdAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case id
        case email
        case createdAtMs = "created_at_ms"
    }

    public init(id: String, email: String, createdAtMs: Int64) {
        self.id = id
        self.email = email
        self.createdAtMs = createdAtMs
    }
}

public struct SyncAccountSession: Codable, Hashable, Sendable {
    public let account: SyncAccount
    public let token: String
    public let expiresAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case account
        case token
        case expiresAtMs = "expires_at_ms"
    }

    public init(account: SyncAccount, token: String, expiresAtMs: Int64) {
        self.account = account
        self.token = token
        self.expiresAtMs = expiresAtMs
    }
}

public struct SyncMeResponse: Codable, Hashable, Sendable {
    public let account: SyncAccount
    public let expiresAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case account
        case expiresAtMs = "expires_at_ms"
    }

    public init(account: SyncAccount, expiresAtMs: Int64) {
        self.account = account
        self.expiresAtMs = expiresAtMs
    }
}

public struct SyncProgressRecord: Codable, Hashable, Identifiable, Sendable {
    public var id: String { progressKey }

    public var progressKey: String {
        "\(kind)::\(metaId)::\(videoId)"
    }

    public let kind: String
    public let metaId: String
    public let videoId: String
    public let title: String
    public let poster: String?
    public let positionMs: Int64
    public let durationMs: Int64
    public let watched: Bool
    public let timesWatched: Int
    public let updatedAtMs: Int64
    public let removed: Bool

    enum CodingKeys: String, CodingKey {
        case kind
        case metaId = "meta_id"
        case videoId = "video_id"
        case title
        case poster
        case positionMs = "position_ms"
        case durationMs = "duration_ms"
        case watched
        case timesWatched = "times_watched"
        case updatedAtMs = "updated_at_ms"
        case removed
    }

    public init(
        kind: String,
        metaId: String,
        videoId: String,
        title: String,
        poster: String? = nil,
        positionMs: Int64,
        durationMs: Int64,
        watched: Bool = false,
        timesWatched: Int = 0,
        updatedAtMs: Int64,
        removed: Bool = false
    ) {
        self.kind = kind
        self.metaId = metaId
        self.videoId = videoId
        self.title = title
        self.poster = poster
        self.positionMs = max(0, positionMs)
        self.durationMs = max(0, durationMs)
        self.watched = watched
        self.timesWatched = max(0, timesWatched)
        self.updatedAtMs = max(0, updatedAtMs)
        self.removed = removed
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(kind, forKey: .kind)
        try container.encode(metaId, forKey: .metaId)
        try container.encode(videoId, forKey: .videoId)
        try container.encode(title, forKey: .title)
        try container.encode(poster, forKey: .poster)
        try container.encode(positionMs, forKey: .positionMs)
        try container.encode(durationMs, forKey: .durationMs)
        try container.encode(watched, forKey: .watched)
        try container.encode(timesWatched, forKey: .timesWatched)
        try container.encode(updatedAtMs, forKey: .updatedAtMs)
        try container.encode(removed, forKey: .removed)
    }
}

public struct SyncLibraryRecord: Codable, Hashable, Identifiable, Sendable {
    public var id: String { libraryKey }

    public var libraryKey: String {
        "\(kind)::\(metaId)"
    }

    public let kind: String
    public let metaId: String
    public let title: String
    public let poster: String?
    public let removed: Bool
    public let updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case kind
        case metaId = "meta_id"
        case title
        case poster
        case removed
        case updatedAtMs = "updated_at_ms"
    }

    public init(
        kind: String,
        metaId: String,
        title: String,
        poster: String? = nil,
        removed: Bool = false,
        updatedAtMs: Int64
    ) {
        self.kind = kind
        self.metaId = metaId
        self.title = title
        self.poster = poster
        self.removed = removed
        self.updatedAtMs = max(0, updatedAtMs)
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(kind, forKey: .kind)
        try container.encode(metaId, forKey: .metaId)
        try container.encode(title, forKey: .title)
        try container.encode(poster, forKey: .poster)
        try container.encode(removed, forKey: .removed)
        try container.encode(updatedAtMs, forKey: .updatedAtMs)
    }
}

public struct SyncProgressPutResponse: Codable, Hashable, Sendable {
    public let applied: Bool
    public let cursor: Int64
    public let record: SyncProgressRecord?

    enum CodingKeys: String, CodingKey {
        case applied
        case cursor
        case record
    }

    public init(applied: Bool = false, cursor: Int64 = 0, record: SyncProgressRecord? = nil) {
        self.applied = applied
        self.cursor = cursor
        self.record = record
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.applied = try container.decodeIfPresent(Bool.self, forKey: .applied) ?? false
        self.cursor = try container.decodeIfPresent(Int64.self, forKey: .cursor) ?? 0
        self.record = try container.decodeIfPresent(SyncProgressRecord.self, forKey: .record)
    }
}

public struct SessionInfo: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public let createdAtMs: Int64
    public let expiresAtMs: Int64
    public let current: Bool

    enum CodingKeys: String, CodingKey {
        case id
        case createdAtMs = "created_at_ms"
        case expiresAtMs = "expires_at_ms"
        case current
    }

    public init(
        id: String,
        createdAtMs: Int64,
        expiresAtMs: Int64,
        current: Bool = false
    ) {
        self.id = id
        self.createdAtMs = createdAtMs
        self.expiresAtMs = expiresAtMs
        self.current = current
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try container.decode(String.self, forKey: .id)
        self.createdAtMs = try container.decode(Int64.self, forKey: .createdAtMs)
        self.expiresAtMs = try container.decode(Int64.self, forKey: .expiresAtMs)
        self.current = try container.decodeIfPresent(Bool.self, forKey: .current) ?? false
    }
}

public struct SessionsListResponse: Codable, Hashable, Sendable {
    public let sessions: [SessionInfo]

    enum CodingKeys: String, CodingKey {
        case sessions
    }

    public init(sessions: [SessionInfo] = []) {
        self.sessions = sessions
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.sessions = try container.decodeIfPresent([SessionInfo].self, forKey: .sessions) ?? []
    }
}

public struct ChangePasswordResponse: Codable, Hashable, Sendable {
    public let ok: Bool
    public let revokedSessions: Int

    enum CodingKeys: String, CodingKey {
        case ok
        case revokedSessions = "revoked_sessions"
    }

    public init(ok: Bool = false, revokedSessions: Int = 0) {
        self.ok = ok
        self.revokedSessions = revokedSessions
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.ok = try container.decodeIfPresent(Bool.self, forKey: .ok) ?? false
        self.revokedSessions = try container.decodeIfPresent(Int.self, forKey: .revokedSessions) ?? 0
    }
}

public struct RevokeSessionsResponse: Codable, Hashable, Sendable {
    public let ok: Bool
    public let revokedSessions: Int

    enum CodingKeys: String, CodingKey {
        case ok
        case revokedSessions = "revoked_sessions"
    }

    public init(ok: Bool = false, revokedSessions: Int = 0) {
        self.ok = ok
        self.revokedSessions = revokedSessions
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.ok = try container.decodeIfPresent(Bool.self, forKey: .ok) ?? false
        self.revokedSessions = try container.decodeIfPresent(Int.self, forKey: .revokedSessions) ?? 0
    }
}

public struct RevokeSessionResponse: Codable, Hashable, Sendable {
    public let ok: Bool
    public let revokedCurrent: Bool

    enum CodingKeys: String, CodingKey {
        case ok
        case revokedCurrent = "revoked_current"
    }

    public init(ok: Bool = false, revokedCurrent: Bool = false) {
        self.ok = ok
        self.revokedCurrent = revokedCurrent
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.ok = try container.decodeIfPresent(Bool.self, forKey: .ok) ?? false
        self.revokedCurrent = try container.decodeIfPresent(Bool.self, forKey: .revokedCurrent) ?? false
    }
}

public struct ClearHistoryResponse: Codable, Hashable, Sendable {
    public let ok: Bool
    public let cleared: Int
    public let cursor: Int64

    enum CodingKeys: String, CodingKey {
        case ok
        case cleared
        case cursor
    }

    public init(ok: Bool = false, cleared: Int = 0, cursor: Int64 = 0) {
        self.ok = ok
        self.cleared = cleared
        self.cursor = cursor
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.ok = try container.decodeIfPresent(Bool.self, forKey: .ok) ?? false
        self.cleared = try container.decodeIfPresent(Int.self, forKey: .cleared) ?? 0
        self.cursor = try container.decodeIfPresent(Int64.self, forKey: .cursor) ?? 0
    }
}

public struct CloudAccountExport: Codable, Hashable, Sendable {
    public let exportedAtMs: Int64
    public let account: SyncAccount
    public let cursor: Int64
    public let activeSessions: Int
    public let progress: [SyncProgressRecord]
    public let library: [SyncLibraryRecord]

    enum CodingKeys: String, CodingKey {
        case exportedAtMs = "exported_at_ms"
        case account
        case cursor
        case activeSessions = "active_sessions"
        case progress
        case library
    }

    public init(
        exportedAtMs: Int64,
        account: SyncAccount,
        cursor: Int64 = 0,
        activeSessions: Int = 0,
        progress: [SyncProgressRecord] = [],
        library: [SyncLibraryRecord] = []
    ) {
        self.exportedAtMs = exportedAtMs
        self.account = account
        self.cursor = cursor
        self.activeSessions = activeSessions
        self.progress = progress
        self.library = library
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.exportedAtMs = try container.decode(Int64.self, forKey: .exportedAtMs)
        self.account = try container.decode(SyncAccount.self, forKey: .account)
        self.cursor = try container.decodeIfPresent(Int64.self, forKey: .cursor) ?? 0
        self.activeSessions = try container.decodeIfPresent(Int.self, forKey: .activeSessions) ?? 0
        self.progress = try container.decodeIfPresent([SyncProgressRecord].self, forKey: .progress) ?? []
        self.library = try container.decodeIfPresent([SyncLibraryRecord].self, forKey: .library) ?? []
    }
}

public struct SyncPushResponse: Codable, Hashable, Sendable {
    public let appliedProgress: Int
    public let appliedLibrary: Int
    public let cursor: Int64

    enum CodingKeys: String, CodingKey {
        case appliedProgress = "applied_progress"
        case appliedLibrary = "applied_library"
        case cursor
    }

    public init(appliedProgress: Int, appliedLibrary: Int, cursor: Int64) {
        self.appliedProgress = appliedProgress
        self.appliedLibrary = appliedLibrary
        self.cursor = cursor
    }
}

public struct SyncPullResponse: Codable, Hashable, Sendable {
    public let cursor: Int64
    public let progress: [SyncProgressRecord]
    public let library: [SyncLibraryRecord]

    enum CodingKeys: String, CodingKey {
        case cursor
        case progress
        case library
    }

    public init(
        cursor: Int64,
        progress: [SyncProgressRecord],
        library: [SyncLibraryRecord]
    ) {
        self.cursor = cursor
        self.progress = progress
        self.library = library
    }
}

// MARK: - Pure Merge and Exact-Resume Helpers

public enum LumenfinSyncLogic: Sendable {
    /// Returns the exact playback resume offset in seconds.
    /// Never rounds up to completed and never auto-advances to the next episode.
    public static func exactResumePositionSeconds(for record: SyncProgressRecord) -> Double {
        guard !record.removed, record.positionMs > 0 else {
            return 0
        }
        return Double(record.positionMs) / 1000.0
    }

    /// Merges local and remote progress records using Last-Write-Wins on `updatedAtMs`.
    /// When timestamps are equal, the remote record wins so all clients converge.
    public static func mergeProgress(
        local: [SyncProgressRecord],
        remote: [SyncProgressRecord]
    ) -> [SyncProgressRecord] {
        var byKey: [String: SyncProgressRecord] = [:]
        byKey.reserveCapacity(local.count + remote.count)

        for item in local {
            if let existing = byKey[item.progressKey] {
                if item.updatedAtMs >= existing.updatedAtMs {
                    byKey[item.progressKey] = item
                }
            } else {
                byKey[item.progressKey] = item
            }
        }

        for item in remote {
            if let existing = byKey[item.progressKey] {
                if item.updatedAtMs >= existing.updatedAtMs {
                    byKey[item.progressKey] = item
                }
            } else {
                byKey[item.progressKey] = item
            }
        }

        return byKey.values.sorted { lhs, rhs in
            if lhs.updatedAtMs != rhs.updatedAtMs {
                return lhs.updatedAtMs > rhs.updatedAtMs
            }
            return lhs.progressKey < rhs.progressKey
        }
    }

    /// Merges local and remote library records using Last-Write-Wins on `updatedAtMs`.
    /// When timestamps are equal, the remote record wins so all clients converge.
    public static func mergeLibrary(
        local: [SyncLibraryRecord],
        remote: [SyncLibraryRecord]
    ) -> [SyncLibraryRecord] {
        var byKey: [String: SyncLibraryRecord] = [:]
        byKey.reserveCapacity(local.count + remote.count)

        for item in local {
            if let existing = byKey[item.libraryKey] {
                if item.updatedAtMs >= existing.updatedAtMs {
                    byKey[item.libraryKey] = item
                }
            } else {
                byKey[item.libraryKey] = item
            }
        }

        for item in remote {
            if let existing = byKey[item.libraryKey] {
                if item.updatedAtMs >= existing.updatedAtMs {
                    byKey[item.libraryKey] = item
                }
            } else {
                byKey[item.libraryKey] = item
            }
        }

        return byKey.values.sorted { lhs, rhs in
            if lhs.updatedAtMs != rhs.updatedAtMs {
                return lhs.updatedAtMs > rhs.updatedAtMs
            }
            return lhs.libraryKey < rhs.libraryKey
        }
    }
}

// MARK: - Sync HTTP Client

public actor LumenfinSyncClient {
    private static let defaultSession: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 15
        config.timeoutIntervalForResource = 30
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        config.httpAdditionalHeaders = [
            "User-Agent": "Lumenfin-iOS/1.0",
            "Accept": "application/json",
        ]
        return URLSession(configuration: config)
    }()

    private let baseURL: URL
    private let session: URLSession
    private let encoder: JSONEncoder
    private let decoder: JSONDecoder
    private var authToken: String?

    public init(
        baseURL: URL,
        authToken: String? = nil,
        session: URLSession? = nil
    ) {
        self.baseURL = baseURL
        self.authToken = Self.normalizeToken(authToken)
        self.encoder = JSONEncoder()
        self.decoder = JSONDecoder()

        self.session = session ?? Self.defaultSession
    }

    public static func normalizeServerURL(_ raw: String) throws -> URL {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty,
              var components = URLComponents(string: trimmed)
        else {
            throw SyncError.invalidBaseURL
        }

        guard components.user == nil,
              components.password == nil,
              components.query == nil,
              components.percentEncodedQuery == nil,
              components.fragment == nil,
              components.percentEncodedFragment == nil
        else {
            throw SyncError.invalidBaseURL
        }

        let scheme = components.scheme?.lowercased()
        let host = components.host?.lowercased()
        switch scheme {
        case "https":
            guard let host, !host.isEmpty else {
                throw SyncError.invalidBaseURL
            }
        case "http":
            guard isLoopbackHost(host) else {
                throw SyncError.invalidBaseURL
            }
        default:
            throw SyncError.invalidBaseURL
        }

        while components.path.hasSuffix("/") {
            components.path.removeLast()
        }

        guard let normalized = components.url else {
            throw SyncError.invalidBaseURL
        }
        return normalized
    }

    private static func isLoopbackHost(_ host: String?) -> Bool {
        guard let host else { return false }
        return host == "localhost" || host == "127.0.0.1" || host == "::1" || host == "[::1]"
    }

    public func currentToken() -> String? {
        authToken
    }

    public func setAuthToken(_ token: String?) {
        authToken = Self.normalizeToken(token)
    }

    public func health() async throws -> Bool {
        let url = try makeURL(path: "/v1/health")
        let response: HealthResponse = try await send(
            method: "GET",
            url: url,
            requiresAuth: false
        )
        return response.ok
    }

    public func register(
        email: String,
        password: String,
        confirmPassword: String
    ) async throws -> SyncAccountSession {
        let normalizedEmail = email.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !normalizedEmail.isEmpty, !password.isEmpty else {
            throw SyncError.invalidCredentials("Enter an email address and password.")
        }
        guard password == confirmPassword else {
            throw SyncError.invalidCredentials("Password confirmation does not match.")
        }

        let payload = RegisterRequest(
            email: normalizedEmail,
            password: password,
            confirmPassword: confirmPassword
        )
        let url = try makeURL(path: "/v1/auth/register")
        let accountSession: SyncAccountSession = try await send(
            method: "POST",
            url: url,
            body: payload,
            requiresAuth: false
        )
        authToken = Self.normalizeToken(accountSession.token)
        return accountSession
    }

    public func login(
        email: String,
        password: String
    ) async throws -> SyncAccountSession {
        let normalizedEmail = email.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !normalizedEmail.isEmpty, !password.isEmpty else {
            throw SyncError.invalidCredentials("Enter an email address and password.")
        }

        let payload = LoginRequest(email: normalizedEmail, password: password)
        let url = try makeURL(path: "/v1/auth/login")
        let accountSession: SyncAccountSession = try await send(
            method: "POST",
            url: url,
            body: payload,
            requiresAuth: false
        )
        authToken = Self.normalizeToken(accountSession.token)
        return accountSession
    }

    public func logout() async throws {
        let url = try makeURL(path: "/v1/auth/logout")
        let _: EmptyOrOkResponse = try await send(
            method: "POST",
            url: url,
            requiresAuth: true
        )
        authToken = nil
    }

    public func me() async throws -> SyncMeResponse {
        let url = try makeURL(path: "/v1/auth/me")
        return try await send(
            method: "GET",
            url: url,
            requiresAuth: true
        )
    }

    public func pushProgress(_ record: SyncProgressRecord) async throws -> SyncProgressPutResponse {
        let url = try makeURL(path: "/v1/sync/progress")
        return try await send(
            method: "PUT",
            url: url,
            body: record,
            requiresAuth: true
        )
    }

    public func pushBatch(
        progress: [SyncProgressRecord],
        library: [SyncLibraryRecord]
    ) async throws -> SyncPushResponse {
        let payload = PushBatchRequest(progress: progress, library: library)
        let url = try makeURL(path: "/v1/sync/push")
        return try await send(
            method: "POST",
            url: url,
            body: payload,
            requiresAuth: true
        )
    }

    public func pull(since cursor: Int64 = 0) async throws -> SyncPullResponse {
        let clampedCursor = max(0, cursor)
        let url = try makeURL(
            path: "/v1/sync/pull",
            queryItems: [URLQueryItem(name: "since", value: String(clampedCursor))]
        )
        return try await send(
            method: "GET",
            url: url,
            requiresAuth: true
        )
    }

    public func changePassword(
        currentPassword: String,
        newPassword: String,
        confirmPassword: String,
        revokeOtherSessions: Bool = true
    ) async throws -> ChangePasswordResponse {
        guard !currentPassword.isEmpty else {
            throw SyncError.invalidCredentials("Enter your current password.")
        }
        guard currentPassword.count <= 128 else {
            throw SyncError.invalidCredentials("Current password is too long.")
        }
        guard newPassword.count >= 8 else {
            throw SyncError.invalidCredentials("New password must be at least 8 characters.")
        }
        guard newPassword.count <= 128 else {
            throw SyncError.invalidCredentials("New password must be at most 128 characters.")
        }
        guard newPassword == confirmPassword else {
            throw SyncError.invalidCredentials("New passwords do not match.")
        }
        guard newPassword != currentPassword else {
            throw SyncError.invalidCredentials("New password must be different from your current password.")
        }

        let payload = ChangePasswordRequest(
            currentPassword: currentPassword,
            newPassword: newPassword,
            confirmPassword: confirmPassword,
            revokeOtherSessions: revokeOtherSessions
        )
        let url = try makeURL(path: "/v1/auth/password")
        return try await send(
            method: "POST",
            url: url,
            body: payload,
            requiresAuth: true
        )
    }

    public func listSessions() async throws -> SessionsListResponse {
        let url = try makeURL(path: "/v1/auth/sessions")
        return try await send(
            method: "GET",
            url: url,
            requiresAuth: true
        )
    }

    public func revokeOtherSessions() async throws -> RevokeSessionsResponse {
        let url = try makeURL(path: "/v1/auth/sessions")
        return try await send(
            method: "DELETE",
            url: url,
            requiresAuth: true
        )
    }

    public func revokeSession(sessionId: String) async throws -> RevokeSessionResponse {
        let normalizedId = try Self.validateSessionId(sessionId)
        let url = try makeURL(path: "/v1/auth/sessions/\(normalizedId)")
        return try await send(
            method: "DELETE",
            url: url,
            requiresAuth: true
        )
    }

    public func clearCloudHistory() async throws -> ClearHistoryResponse {
        let url = try makeURL(path: "/v1/sync/history/clear")
        return try await send(
            method: "POST",
            url: url,
            requiresAuth: true
        )
    }

    public func exportCloudAccount() async throws -> CloudAccountExport {
        let url = try makeURL(path: "/v1/account/export")
        return try await send(
            method: "GET",
            url: url,
            requiresAuth: true
        )
    }

    public func deleteAccount(password: String) async throws {
        guard !password.isEmpty else {
            throw SyncError.invalidCredentials("Enter your password to confirm account deletion.")
        }
        guard password.count <= 128 else {
            throw SyncError.invalidCredentials("Password is too long.")
        }

        let payload = DeleteAccountRequest(password: password)
        let url = try makeURL(path: "/v1/account")
        let _: EmptyOrOkResponse = try await send(
            method: "DELETE",
            url: url,
            body: payload,
            requiresAuth: true
        )
        authToken = nil
    }

    // MARK: - Static Account Management Convenience Methods

    public static func changePassword(
        baseURL: URL,
        token: String,
        currentPassword: String,
        newPassword: String,
        confirmPassword: String,
        revokeOtherSessions: Bool = true
    ) async throws -> ChangePasswordResponse {
        let normalized = try normalizeServerURL(baseURL.absoluteString)
        let client = LumenfinSyncClient(baseURL: normalized, authToken: token)
        return try await client.changePassword(
            currentPassword: currentPassword,
            newPassword: newPassword,
            confirmPassword: confirmPassword,
            revokeOtherSessions: revokeOtherSessions
        )
    }

    public static func listSessions(
        baseURL: URL,
        token: String
    ) async throws -> SessionsListResponse {
        let normalized = try normalizeServerURL(baseURL.absoluteString)
        let client = LumenfinSyncClient(baseURL: normalized, authToken: token)
        return try await client.listSessions()
    }

    public static func revokeOtherSessions(
        baseURL: URL,
        token: String
    ) async throws -> RevokeSessionsResponse {
        let normalized = try normalizeServerURL(baseURL.absoluteString)
        let client = LumenfinSyncClient(baseURL: normalized, authToken: token)
        return try await client.revokeOtherSessions()
    }

    public static func revokeSession(
        baseURL: URL,
        token: String,
        sessionId: String
    ) async throws -> RevokeSessionResponse {
        let normalized = try normalizeServerURL(baseURL.absoluteString)
        let client = LumenfinSyncClient(baseURL: normalized, authToken: token)
        return try await client.revokeSession(sessionId: sessionId)
    }

    public static func clearCloudHistory(
        baseURL: URL,
        token: String
    ) async throws -> ClearHistoryResponse {
        let normalized = try normalizeServerURL(baseURL.absoluteString)
        let client = LumenfinSyncClient(baseURL: normalized, authToken: token)
        return try await client.clearCloudHistory()
    }

    public static func exportCloudAccount(
        baseURL: URL,
        token: String
    ) async throws -> CloudAccountExport {
        let normalized = try normalizeServerURL(baseURL.absoluteString)
        let client = LumenfinSyncClient(baseURL: normalized, authToken: token)
        return try await client.exportCloudAccount()
    }

    public static func deleteAccount(
        baseURL: URL,
        token: String,
        password: String
    ) async throws {
        let normalized = try normalizeServerURL(baseURL.absoluteString)
        let client = LumenfinSyncClient(baseURL: normalized, authToken: token)
        try await client.deleteAccount(password: password)
    }

    // MARK: - Private Wire Types

    private struct RegisterRequest: Encodable, Sendable {
        let email: String
        let password: String
        let confirmPassword: String

        enum CodingKeys: String, CodingKey {
            case email
            case password
            case confirmPassword = "confirm_password"
        }
    }

    private struct LoginRequest: Encodable, Sendable {
        let email: String
        let password: String

        enum CodingKeys: String, CodingKey {
            case email
            case password
        }
    }

    private struct PushBatchRequest: Encodable, Sendable {
        let progress: [SyncProgressRecord]
        let library: [SyncLibraryRecord]

        enum CodingKeys: String, CodingKey {
            case progress
            case library
        }
    }

    private struct ChangePasswordRequest: Encodable, Sendable {
        let currentPassword: String
        let newPassword: String
        let confirmPassword: String
        let revokeOtherSessions: Bool

        enum CodingKeys: String, CodingKey {
            case currentPassword = "current_password"
            case newPassword = "new_password"
            case confirmPassword = "confirm_password"
            case revokeOtherSessions = "revoke_other_sessions"
        }
    }

    private struct DeleteAccountRequest: Encodable, Sendable {
        let password: String

        enum CodingKeys: String, CodingKey {
            case password
        }
    }

    private struct HealthResponse: Decodable, Sendable {
        let ok: Bool
    }

    private struct EmptyOrOkResponse: Decodable, Sendable {
        let ok: Bool?
    }

    private struct NestedErrorMessage: Decodable, Sendable {
        let message: String?
    }

    private enum ErrorField: Decodable, Sendable {
        case string(String)
        case object(NestedErrorMessage)

        init(from decoder: any Decoder) throws {
            let container = try decoder.singleValueContainer()
            if let value = try? container.decode(String.self) {
                self = .string(value)
            } else if let nested = try? container.decode(NestedErrorMessage.self) {
                self = .object(nested)
            } else {
                self = .object(NestedErrorMessage(message: nil))
            }
        }

        var message: String? {
            switch self {
            case .string(let value):
                return value
            case .object(let nested):
                return nested.message
            }
        }
    }

    private struct ErrorEnvelope: Decodable, Sendable {
        let error: ErrorField?
        let message: String?

        var rawMessage: String? {
            if let errorMessage = error?.message {
                return errorMessage
            }
            return message
        }
    }

    // MARK: - Request Execution

    private static func validateSessionId(_ sessionId: String) throws -> String {
        guard sessionId.utf8.count == 24,
              sessionId.utf8.allSatisfy({ byte in
                  (0x30 ... 0x39).contains(byte)
                      || (0x61 ... 0x66).contains(byte)
                      || (0x41 ... 0x46).contains(byte)
              })
        else {
            throw SyncError.invalidCredentials("Invalid session ID.")
        }
        return sessionId.lowercased()
    }

    private static func sanitizeAPIError(_ raw: String) -> String? {
        let collapsed = raw
            .split(whereSeparator: \.isWhitespace)
            .map { word in
                String(word.unicodeScalars.filter { $0.properties.generalCategory != .control })
            }
            .filter { !$0.isEmpty }
            .joined(separator: " ")

        guard !collapsed.isEmpty else {
            return nil
        }

        let lower = collapsed.lowercased()
        if lower.hasPrefix("<!doctype") || lower.hasPrefix("<html") {
            return nil
        }

        let maxChars = 160
        if collapsed.count > maxChars {
            return String(collapsed.prefix(maxChars - 1)) + "…"
        }
        return collapsed
    }

    private static func normalizeToken(_ token: String?) -> String? {
        guard let trimmed = token?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty
        else {
            return nil
        }
        return trimmed
    }

    private func makeURL(path: String, queryItems: [URLQueryItem] = []) throws -> URL {
        guard var components = URLComponents(url: baseURL, resolvingAgainstBaseURL: true) else {
            throw SyncError.invalidBaseURL
        }
        let basePath = components.path.hasSuffix("/")
            ? String(components.path.dropLast())
            : components.path
        let normalizedPath = path.hasPrefix("/") ? path : "/\(path)"
        components.path = basePath + normalizedPath
        if !queryItems.isEmpty {
            components.queryItems = queryItems
        }
        guard let resolved = components.url else {
            throw SyncError.invalidBaseURL
        }
        return resolved
    }

    private func send<ResponsePayload: Decodable & Sendable>(
        method: String,
        url: URL,
        requiresAuth: Bool
    ) async throws -> ResponsePayload {
        var request = URLRequest(url: url)
        request.httpMethod = method
        return try await execute(request: request, requiresAuth: requiresAuth)
    }

    private func send<RequestBody: Encodable & Sendable, ResponsePayload: Decodable & Sendable>(
        method: String,
        url: URL,
        body: RequestBody,
        requiresAuth: Bool
    ) async throws -> ResponsePayload {
        var request = URLRequest(url: url)
        request.httpMethod = method
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try encoder.encode(body)
        return try await execute(request: request, requiresAuth: requiresAuth)
    }

    private func execute<ResponsePayload: Decodable & Sendable>(
        request: URLRequest,
        requiresAuth: Bool
    ) async throws -> ResponsePayload {
        var authorizedRequest = request
        if requiresAuth {
            guard let token = authToken else {
                throw SyncError.missingAuthToken
            }
            authorizedRequest.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }

        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: authorizedRequest)
        } catch is CancellationError {
            throw CancellationError()
        } catch let error as URLError where error.code == .cancelled {
            throw CancellationError()
        } catch {
            throw SyncError.networkFailure(error.localizedDescription)
        }

        guard let httpResponse = response as? HTTPURLResponse else {
            throw SyncError.invalidResponse
        }

        guard (200 ..< 300).contains(httpResponse.statusCode) else {
            if let envelope = try? decoder.decode(ErrorEnvelope.self, from: data),
               let rawMessage = envelope.rawMessage,
               let sanitized = Self.sanitizeAPIError(rawMessage)
            {
                throw SyncError.serverError(statusCode: httpResponse.statusCode, message: sanitized)
            }
            throw SyncError.httpStatus(httpResponse.statusCode)
        }

        if ResponsePayload.self == EmptyOrOkResponse.self, data.isEmpty {
            guard let empty = EmptyOrOkResponse(ok: true) as? ResponsePayload else {
                throw SyncError.invalidResponse
            }
            return empty
        }

        // Decode the expected success payload first (single-pass); only inspect ErrorEnvelope on decode failure.
        do {
            return try decoder.decode(ResponsePayload.self, from: data)
        } catch let decodeError {
            if !data.isEmpty,
               let envelope = try? decoder.decode(ErrorEnvelope.self, from: data),
               let rawError = envelope.error?.message,
               let sanitized = Self.sanitizeAPIError(rawError)
            {
                throw SyncError.serverError(statusCode: httpResponse.statusCode, message: sanitized)
            }
            throw SyncError.decodingFailure(decodeError.localizedDescription)
        }
    }
}
