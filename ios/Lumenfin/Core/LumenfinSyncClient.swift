import Foundation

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

public struct SyncAccount: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public let email: String
    public let createdAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case id
        case email
        case createdAtMs = "created_at_ms"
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
}

public struct SyncMeResponse: Codable, Hashable, Sendable {
    public let account: SyncAccount
    public let expiresAtMs: Int64?

    enum CodingKeys: String, CodingKey {
        case account
        case expiresAtMs = "expires_at_ms"
    }
}

public struct SyncProgressRecord: Codable, Hashable, Identifiable, Sendable {
    public var id: String { progressKey }

    public static func progressKey(kind: String, videoId: String) -> String {
        "\(kind)::\(videoId)"
    }

    public var progressKey: String {
        Self.progressKey(kind: kind, videoId: videoId)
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
    public let watchPeriods: WatchPeriods?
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
        case watchPeriods = "watch_periods"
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
        watchPeriods: WatchPeriods? = nil,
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
        self.watchPeriods = removed ? nil : watchPeriods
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
        if !removed, let watchPeriods {
            try container.encode(watchPeriods, forKey: .watchPeriods)
        }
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

public struct SyncListRecord: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let position: Int64
    public let removed: Bool
    public let updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case id
        case name
        case position
        case removed
        case updatedAtMs = "updated_at_ms"
    }

    public init(
        id: String,
        name: String,
        position: Int64 = 0,
        removed: Bool = false,
        updatedAtMs: Int64
    ) {
        self.id = id
        self.name = name
        self.position = position
        self.removed = removed
        self.updatedAtMs = max(0, updatedAtMs)
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try container.decode(String.self, forKey: .id)
        self.name = try container.decodeIfPresent(String.self, forKey: .name) ?? ""
        self.position = try container.decodeIfPresent(Int64.self, forKey: .position) ?? 0
        self.removed = try container.decodeIfPresent(Bool.self, forKey: .removed) ?? false
        self.updatedAtMs = try container.decode(Int64.self, forKey: .updatedAtMs)
    }
}

public struct SyncListItemRecord: Codable, Hashable, Identifiable, Sendable {
    public var id: String { listItemKey }

    public var listItemKey: String {
        WatchlistConstants.listItemKey(listId: listId, kind: kind, id: metaId)
    }

    public let listId: String
    public let kind: String
    public let metaId: String
    public let title: String
    public let poster: String?
    public let removed: Bool
    public let updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case listId = "list_id"
        case kind
        case metaId = "meta_id"
        case title
        case poster
        case removed
        case updatedAtMs = "updated_at_ms"
    }

    public init(
        listId: String,
        kind: String,
        metaId: String,
        title: String,
        poster: String? = nil,
        removed: Bool = false,
        updatedAtMs: Int64
    ) {
        self.listId = listId
        self.kind = kind
        self.metaId = metaId
        self.title = title
        self.poster = poster
        self.removed = removed
        self.updatedAtMs = max(0, updatedAtMs)
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.listId = try container.decode(String.self, forKey: .listId)
        self.kind = try container.decode(String.self, forKey: .kind)
        self.metaId = try container.decode(String.self, forKey: .metaId)
        self.title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
        self.poster = try container.decodeIfPresent(String.self, forKey: .poster)
        self.removed = try container.decodeIfPresent(Bool.self, forKey: .removed) ?? false
        self.updatedAtMs = try container.decode(Int64.self, forKey: .updatedAtMs)
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(listId, forKey: .listId)
        try container.encode(kind, forKey: .kind)
        try container.encode(metaId, forKey: .metaId)
        try container.encode(title, forKey: .title)
        try container.encode(poster, forKey: .poster)
        try container.encode(removed, forKey: .removed)
        try container.encode(updatedAtMs, forKey: .updatedAtMs)
    }
}

public enum StarRating: Int, Codable, CaseIterable, Sendable {
    case one = 1, two, three, four, five
}

public struct SyncRatingRecord: Codable, Hashable, Sendable {
    public let kind: String
    public let metaId: String
    public let title: String
    public let poster: String?
    public let stars: StarRating?
    public let updatedAtMs: Int64

    var key: String { WatchlistConstants.savedMetaKey(kind: kind, id: metaId) }

    enum CodingKeys: String, CodingKey {
        case kind, title, poster, stars
        case metaId = "meta_id"
        case updatedAtMs = "updated_at_ms"
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(kind, forKey: .kind)
        try container.encode(metaId, forKey: .metaId)
        try container.encode(title, forKey: .title)
        try container.encode(poster, forKey: .poster)
        try container.encode(stars, forKey: .stars)
        try container.encode(updatedAtMs, forKey: .updatedAtMs)
    }
}

public struct SyncReleaseNotificationRecord: Codable, Hashable, Identifiable, Sendable {
    public var id: String { releaseNotificationKey }

    public var releaseNotificationKey: String {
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

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.kind = try container.decode(String.self, forKey: .kind)
        self.metaId = try container.decode(String.self, forKey: .metaId)
        self.title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
        self.poster = try container.decodeIfPresent(String.self, forKey: .poster)
        self.removed = try container.decodeIfPresent(Bool.self, forKey: .removed) ?? false
        self.updatedAtMs = try container.decode(Int64.self, forKey: .updatedAtMs)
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

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.sessions = try container.decodeIfPresent([SessionInfo].self, forKey: .sessions) ?? []
    }
}

public typealias ChangePasswordResponse = RevokeSessionsResponse

public struct RevokeSessionsResponse: Codable, Hashable, Sendable {
    public let ok: Bool
    public let revokedSessions: Int

    enum CodingKeys: String, CodingKey {
        case ok
        case revokedSessions = "revoked_sessions"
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
    public let lists: [SyncListRecord]
    public let listItems: [SyncListItemRecord]
    public let releaseNotifications: [SyncReleaseNotificationRecord]
    public let ratings: [SyncRatingRecord]

    enum CodingKeys: String, CodingKey {
        case exportedAtMs = "exported_at_ms"
        case account
        case cursor
        case activeSessions = "active_sessions"
        case progress
        case library
        case lists
        case listItems = "list_items"
        case releaseNotifications = "release_notifications"
        case ratings
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.exportedAtMs = try container.decode(Int64.self, forKey: .exportedAtMs)
        self.account = try container.decode(SyncAccount.self, forKey: .account)
        self.cursor = try container.decodeIfPresent(Int64.self, forKey: .cursor) ?? 0
        self.activeSessions = try container.decodeIfPresent(Int.self, forKey: .activeSessions) ?? 0
        self.progress = try container.decodeIfPresent([SyncProgressRecord].self, forKey: .progress) ?? []
        self.library = try container.decodeIfPresent([SyncLibraryRecord].self, forKey: .library) ?? []
        self.lists = try container.decodeIfPresent([SyncListRecord].self, forKey: .lists) ?? []
        self.listItems = try container.decodeIfPresent([SyncListItemRecord].self, forKey: .listItems) ?? []
        self.releaseNotifications = try container.decodeIfPresent([SyncReleaseNotificationRecord].self, forKey: .releaseNotifications) ?? []
        self.ratings = try container.decodeIfPresent([SyncRatingRecord].self, forKey: .ratings) ?? []
    }
}

public struct SyncPushResponse: Codable, Hashable, Sendable {
    public let appliedProgress: Int
    public let appliedLibrary: Int
    public let appliedLists: Int
    public let appliedListItems: Int
    public let appliedReleaseNotifications: Int
    public let appliedRatings: Int
    public let cursor: Int64

    enum CodingKeys: String, CodingKey {
        case appliedProgress = "applied_progress"
        case appliedLibrary = "applied_library"
        case appliedLists = "applied_lists"
        case appliedListItems = "applied_list_items"
        case appliedReleaseNotifications = "applied_release_notifications"
        case appliedRatings = "applied_ratings"
        case cursor
    }

    public init(
        appliedProgress: Int,
        appliedLibrary: Int,
        appliedLists: Int = 0,
        appliedListItems: Int = 0,
        appliedReleaseNotifications: Int = 0,
        appliedRatings: Int = 0,
        cursor: Int64
    ) {
        self.appliedProgress = appliedProgress
        self.appliedLibrary = appliedLibrary
        self.appliedLists = appliedLists
        self.appliedListItems = appliedListItems
        self.appliedReleaseNotifications = appliedReleaseNotifications
        self.appliedRatings = appliedRatings
        self.cursor = cursor
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.appliedProgress = try container.decodeIfPresent(Int.self, forKey: .appliedProgress) ?? 0
        self.appliedLibrary = try container.decodeIfPresent(Int.self, forKey: .appliedLibrary) ?? 0
        self.appliedLists = try container.decodeIfPresent(Int.self, forKey: .appliedLists) ?? 0
        self.appliedListItems = try container.decodeIfPresent(Int.self, forKey: .appliedListItems) ?? 0
        self.appliedReleaseNotifications = try container.decodeIfPresent(Int.self, forKey: .appliedReleaseNotifications) ?? 0
        self.appliedRatings = try container.decodeIfPresent(Int.self, forKey: .appliedRatings) ?? 0
        self.cursor = try container.decodeIfPresent(Int64.self, forKey: .cursor) ?? 0
    }
}

public struct SyncPullResponse: Codable, Hashable, Sendable {
    public let cursor: Int64
    public let progress: [SyncProgressRecord]
    public let library: [SyncLibraryRecord]
    public let lists: [SyncListRecord]
    public let listItems: [SyncListItemRecord]
    public let releaseNotifications: [SyncReleaseNotificationRecord]
    public let ratings: [SyncRatingRecord]

    enum CodingKeys: String, CodingKey {
        case cursor
        case progress
        case library
        case lists
        case listItems = "list_items"
        case releaseNotifications = "release_notifications"
        case ratings
    }

    public init(
        cursor: Int64,
        progress: [SyncProgressRecord] = [],
        library: [SyncLibraryRecord] = [],
        lists: [SyncListRecord] = [],
        listItems: [SyncListItemRecord] = [],
        releaseNotifications: [SyncReleaseNotificationRecord] = [],
        ratings: [SyncRatingRecord] = []
    ) {
        self.cursor = cursor
        self.progress = progress
        self.library = library
        self.lists = lists
        self.listItems = listItems
        self.releaseNotifications = releaseNotifications
        self.ratings = ratings
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.cursor = try container.decodeIfPresent(Int64.self, forKey: .cursor) ?? 0
        self.progress = try container.decodeIfPresent([SyncProgressRecord].self, forKey: .progress) ?? []
        self.library = try container.decodeIfPresent([SyncLibraryRecord].self, forKey: .library) ?? []
        self.lists = try container.decodeIfPresent([SyncListRecord].self, forKey: .lists) ?? []
        self.listItems = try container.decodeIfPresent([SyncListItemRecord].self, forKey: .listItems) ?? []
        self.releaseNotifications = try container.decodeIfPresent([SyncReleaseNotificationRecord].self, forKey: .releaseNotifications) ?? []
        self.ratings = try container.decodeIfPresent([SyncRatingRecord].self, forKey: .ratings) ?? []
    }
}

public struct PendingProgressRecord: Codable, Hashable, Sendable {
    public let seq: UInt64
    public let record: SyncProgressRecord

    public init(seq: UInt64, record: SyncProgressRecord) {
        self.seq = seq
        self.record = record
    }
}

public struct SyncPushAck: Equatable, Sendable {
    public var fullPushSeq: UInt64?
    public var progress: [(key: String, seq: UInt64)]
    public var progressOverrides: [(key: String, seq: UInt64)]
    public var lists: [(key: String, seq: UInt64)]
    public var listItems: [(key: String, seq: UInt64)]
    public var releaseNotifications: [(key: String, seq: UInt64)]
    public var ratings: [(key: String, seq: UInt64)]
    public var markInitialized: Bool

    public init(
        fullPushSeq: UInt64? = nil,
        progress: [(key: String, seq: UInt64)] = [],
        progressOverrides: [(key: String, seq: UInt64)] = [],
        lists: [(key: String, seq: UInt64)] = [],
        listItems: [(key: String, seq: UInt64)] = [],
        releaseNotifications: [(key: String, seq: UInt64)] = [],
        ratings: [(key: String, seq: UInt64)] = [],
        markInitialized: Bool = false
    ) {
        self.fullPushSeq = fullPushSeq
        self.progress = progress
        self.progressOverrides = progressOverrides
        self.lists = lists
        self.listItems = listItems
        self.releaseNotifications = releaseNotifications
        self.ratings = ratings
        self.markInitialized = markInitialized
    }

    public var isEmpty: Bool {
        fullPushSeq == nil
            && progress.isEmpty
            && progressOverrides.isEmpty
            && lists.isEmpty
            && listItems.isEmpty
            && releaseNotifications.isEmpty
            && ratings.isEmpty
            && !markInitialized
    }

    public static func == (lhs: SyncPushAck, rhs: SyncPushAck) -> Bool {
        lhs.fullPushSeq == rhs.fullPushSeq
            && lhs.markInitialized == rhs.markInitialized
            && pairsEqual(lhs.progress, rhs.progress)
            && pairsEqual(lhs.progressOverrides, rhs.progressOverrides)
            && pairsEqual(lhs.lists, rhs.lists)
            && pairsEqual(lhs.listItems, rhs.listItems)
            && pairsEqual(lhs.releaseNotifications, rhs.releaseNotifications)
            && pairsEqual(lhs.ratings, rhs.ratings)
    }

    private static func pairsEqual(
        _ lhs: [(key: String, seq: UInt64)],
        _ rhs: [(key: String, seq: UInt64)]
    ) -> Bool {
        guard lhs.count == rhs.count else { return false }
        for (a, b) in zip(lhs, rhs) where a.key != b.key || a.seq != b.seq {
            return false
        }
        return true
    }
}

public struct SyncDirtyState: Codable, Equatable, Sendable {
    public var fullPush: Bool
    public var fullPushSeq: UInt64
    public var nextSeq: UInt64
    public var progress: [String: UInt64]
    public var progressOverrides: [String: PendingProgressRecord]
    public var lists: [String: UInt64]
    public var listItems: [String: UInt64]
    public var releaseNotifications: [String: UInt64]
    public var ratings: [String: UInt64]

    public init(
        fullPush: Bool = false,
        fullPushSeq: UInt64 = 0,
        nextSeq: UInt64 = 0,
        progress: [String: UInt64] = [:],
        progressOverrides: [String: PendingProgressRecord] = [:],
        lists: [String: UInt64] = [:],
        listItems: [String: UInt64] = [:],
        releaseNotifications: [String: UInt64] = [:],
        ratings: [String: UInt64] = [:]
    ) {
        self.fullPush = fullPush
        self.fullPushSeq = fullPushSeq
        self.nextSeq = nextSeq
        self.progress = progress
        self.progressOverrides = progressOverrides
        self.lists = lists
        self.listItems = listItems
        self.releaseNotifications = releaseNotifications
        self.ratings = ratings
    }

    enum CodingKeys: String, CodingKey {
        case fullPush = "full_push"
        case fullPushSeq = "full_push_seq"
        case nextSeq = "next_seq"
        case progress
        case progressOverrides = "progress_overrides"
        case lists
        case listItems = "list_items"
        case releaseNotifications = "release_notifications"
        case ratings
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.fullPush = try c.decodeIfPresent(Bool.self, forKey: .fullPush) ?? false
        self.fullPushSeq = try c.decodeIfPresent(UInt64.self, forKey: .fullPushSeq) ?? 0
        self.nextSeq = try c.decodeIfPresent(UInt64.self, forKey: .nextSeq) ?? 0
        self.progress = try c.decodeIfPresent([String: UInt64].self, forKey: .progress) ?? [:]
        self.progressOverrides = try c.decodeIfPresent([String: PendingProgressRecord].self, forKey: .progressOverrides) ?? [:]
        self.lists = try c.decodeIfPresent([String: UInt64].self, forKey: .lists) ?? [:]
        self.listItems = try c.decodeIfPresent([String: UInt64].self, forKey: .listItems) ?? [:]
        self.releaseNotifications = try c.decodeIfPresent([String: UInt64].self, forKey: .releaseNotifications) ?? [:]
        self.ratings = try c.decodeIfPresent([String: UInt64].self, forKey: .ratings) ?? [:]
    }

    public var isEmpty: Bool {
        !fullPush
            && progress.isEmpty
            && progressOverrides.isEmpty
            && lists.isEmpty
            && listItems.isEmpty
            && releaseNotifications.isEmpty
            && ratings.isEmpty
    }

    private mutating func allocSeq() -> UInt64 {
        nextSeq = nextSeq < UInt64.max ? nextSeq + 1 : UInt64.max
        return nextSeq
    }

    public mutating func markFullPush() {
        fullPush = true
        fullPushSeq = allocSeq()
    }

    public mutating func markProgress(kind: String, videoId: String) {
        let key = SyncProgressRecord.progressKey(kind: kind, videoId: videoId)
        let seq = allocSeq()
        progressOverrides.removeValue(forKey: key)
        progress[key] = seq
    }

    public mutating func markProgressOverride(_ record: SyncProgressRecord) {
        let key = record.progressKey
        let seq = allocSeq()
        progress.removeValue(forKey: key)
        progressOverrides[key] = PendingProgressRecord(seq: seq, record: record)
    }

    public mutating func markList(id: String) {
        let seq = allocSeq()
        lists[id] = seq
    }

    public mutating func markListItem(key: String) {
        let seq = allocSeq()
        listItems[key] = seq
    }

    public mutating func markReleaseNotification(key: String) {
        let seq = allocSeq()
        releaseNotifications[key] = seq
    }

    public mutating func markRating(key: String) {
        let seq = allocSeq()
        ratings[key] = seq
    }

    public mutating func clearProgress() {
        progress.removeAll()
        progressOverrides.removeAll()
    }

    @discardableResult
    public mutating func ack(_ ack: SyncPushAck) -> Bool {
        var changed = false
        if let seq = ack.fullPushSeq, fullPush, fullPushSeq <= seq {
            fullPush = false
            changed = true
        }
        if Self.ackSeqMap(&progress, acked: ack.progress) {
            changed = true
        }
        for (key, seq) in ack.progressOverrides {
            if let pending = progressOverrides[key], pending.seq <= seq {
                progressOverrides.removeValue(forKey: key)
                changed = true
            }
        }
        if Self.ackSeqMap(&lists, acked: ack.lists) {
            changed = true
        }
        if Self.ackSeqMap(&listItems, acked: ack.listItems) {
            changed = true
        }
        if Self.ackSeqMap(&ratings, acked: ack.ratings) {
            changed = true
        }
        if Self.ackSeqMap(&releaseNotifications, acked: ack.releaseNotifications) {
            changed = true
        }
        return changed
    }

    private static func ackSeqMap(
        _ map: inout [String: UInt64],
        acked: [(key: String, seq: UInt64)]
    ) -> Bool {
        var changed = false
        for (key, seq) in acked {
            if let current = map[key], current <= seq {
                map.removeValue(forKey: key)
                changed = true
            }
        }
        return changed
    }
}

public enum LumenfinSyncLogic: Sendable {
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
}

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
            guard NetworkSecurity.isLoopback(host: host) else {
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

    public static let pushBatchChunkSize = 400

    public func pushBatch(
        progress: [SyncProgressRecord],
        library: [SyncLibraryRecord],
        lists: [SyncListRecord] = [],
        listItems: [SyncListItemRecord] = [],
        releaseNotifications: [SyncReleaseNotificationRecord] = [],
        ratings: [SyncRatingRecord] = []
    ) async throws -> SyncPushResponse {
        let url = try makeURL(path: "/v1/sync/push")
        let totalCount = progress.count
            + library.count
            + lists.count
            + listItems.count
            + releaseNotifications.count
            + ratings.count
        if totalCount <= Self.pushBatchChunkSize {
            let payload = PushBatchRequest(
                progress: progress,
                library: library,
                lists: lists,
                listItems: listItems,
                releaseNotifications: releaseNotifications,
                ratings: ratings
            )
            return try await send(
                method: "POST",
                url: url,
                body: payload,
                requiresAuth: true
            )
        }

        var listOffset = 0
        var listItemOffset = 0
        var releaseNotificationOffset = 0
        var ratingOffset = 0
        var libraryOffset = 0
        var progressOffset = 0
        var totalAppliedProgress = 0
        var totalAppliedLibrary = 0
        var totalAppliedLists = 0
        var totalAppliedListItems = 0
        var totalAppliedReleaseNotifications = 0
        var totalAppliedRatings = 0
        var maxCursor: Int64 = 0

        while listOffset < lists.count
            || listItemOffset < listItems.count
            || releaseNotificationOffset < releaseNotifications.count
            || ratingOffset < ratings.count
            || libraryOffset < library.count
            || progressOffset < progress.count
        {
            var remaining = Self.pushBatchChunkSize

            let listTake = min(remaining, lists.count - listOffset)
            let listSlice = Array(lists[listOffset..<(listOffset + listTake)])
            listOffset += listTake
            remaining -= listTake

            let listItemTake = min(remaining, listItems.count - listItemOffset)
            let listItemSlice = Array(listItems[listItemOffset..<(listItemOffset + listItemTake)])
            listItemOffset += listItemTake
            remaining -= listItemTake

            let releaseNotificationTake = min(remaining, releaseNotifications.count - releaseNotificationOffset)
            let releaseNotificationSlice = Array(
                releaseNotifications[releaseNotificationOffset..<(releaseNotificationOffset + releaseNotificationTake)]
            )
            releaseNotificationOffset += releaseNotificationTake
            remaining -= releaseNotificationTake

            let ratingTake = min(remaining, ratings.count - ratingOffset)
            let ratingSlice = Array(ratings[ratingOffset..<(ratingOffset + ratingTake)])
            ratingOffset += ratingTake
            remaining -= ratingTake

            let libraryTake = min(remaining, library.count - libraryOffset)
            let librarySlice = Array(library[libraryOffset..<(libraryOffset + libraryTake)])
            libraryOffset += libraryTake
            remaining -= libraryTake

            let progressTake = min(remaining, progress.count - progressOffset)
            let progressSlice = Array(progress[progressOffset..<(progressOffset + progressTake)])
            progressOffset += progressTake

            let payload = PushBatchRequest(
                progress: progressSlice,
                library: librarySlice,
                lists: listSlice,
                listItems: listItemSlice,
                releaseNotifications: releaseNotificationSlice,
                ratings: ratingSlice
            )
            let response: SyncPushResponse = try await send(
                method: "POST",
                url: url,
                body: payload,
                requiresAuth: true
            )
            totalAppliedProgress += response.appliedProgress
            totalAppliedLibrary += response.appliedLibrary
            totalAppliedLists += response.appliedLists
            totalAppliedListItems += response.appliedListItems
            totalAppliedReleaseNotifications += response.appliedReleaseNotifications
            totalAppliedRatings += response.appliedRatings
            maxCursor = max(maxCursor, response.cursor)
        }

        return SyncPushResponse(
            appliedProgress: totalAppliedProgress,
            appliedLibrary: totalAppliedLibrary,
            appliedLists: totalAppliedLists,
            appliedListItems: totalAppliedListItems,
            appliedReleaseNotifications: totalAppliedReleaseNotifications,
            appliedRatings: totalAppliedRatings,
            cursor: maxCursor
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
        let lists: [SyncListRecord]
        let listItems: [SyncListItemRecord]
        let releaseNotifications: [SyncReleaseNotificationRecord]
        let ratings: [SyncRatingRecord]

        enum CodingKeys: String, CodingKey {
            case progress
            case library
            case lists
            case listItems = "list_items"
            case releaseNotifications = "release_notifications"
            case ratings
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
