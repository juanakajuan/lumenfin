import Foundation
import Network
import Observation
import os
#if canImport(UIKit)
import UIKit

private final class BackgroundTaskHandle: Sendable {
    private struct State {
        var id: UIBackgroundTaskIdentifier = .invalid
        var ended: Bool = false
    }

    private let state = OSAllocatedUnfairLock(initialState: State())

    @MainActor
    init(name: String) {
        guard UIApplication.shared.applicationState != .active else { return }
        let handle = self
        let started = UIApplication.shared.beginBackgroundTask(withName: name) {
            handle.end()
        }
        guard started != .invalid else { return }
        let shouldEndImmediately = state.withLock { current -> Bool in
            if current.ended {
                return true
            }
            current.id = started
            return false
        }
        if shouldEndImmediately {
            UIApplication.shared.endBackgroundTask(started)
        }
    }

    func end() {
        let id = state.withLock { current -> UIBackgroundTaskIdentifier in
            current.ended = true
            let taken = current.id
            current.id = .invalid
            return taken
        }
        guard id != .invalid else { return }
        Task { @MainActor in
            UIApplication.shared.endBackgroundTask(id)
        }
    }
}
#endif

public enum AppStoreProfileError: LocalizedError, Sendable, Equatable {
    case profileNotFound
    case cannotDeleteLastProfile
    case invalidPin
    case pinRequired
    case addonNotFound
    case invalidPersistenceData(String)

    public var errorDescription: String? {
        switch self {
        case .profileNotFound:
            return "Profile not found."
        case .cannotDeleteLastProfile:
            return "Cannot delete the last remaining profile."
        case .invalidPin:
            return "Incorrect PIN."
        case .pinRequired:
            return "Enter the profile PIN to continue."
        case .addonNotFound:
            return "Add-on not found."
        case .invalidPersistenceData(let reason):
            return reason
        }
    }
}

public struct SeasonWatchSummary: Equatable, Sendable {
    public let watched: Int
    public let total: Int
    public let allReleasedWatched: Bool

    public static let empty = SeasonWatchSummary(watched: 0, total: 0, allReleasedWatched: false)
}

public struct DetailWatchSnapshot: Sendable {
    public let seasonStats: [Int: SeasonWatchSummary]
    public let watchedVideoIds: Set<String>
    public let historyByVideoId: [String: WatchHistoryEntry]
    private let minUnwatchedRegularSE: (season: Int, episode: Int)?
    private let minUnwatchedSpecialEpisode: Int?

    public init(
        seasonStats: [Int: SeasonWatchSummary],
        watchedVideoIds: Set<String>,
        historyByVideoId: [String: WatchHistoryEntry],
        minUnwatchedRegularSE: (season: Int, episode: Int)?,
        minUnwatchedSpecialEpisode: Int?
    ) {
        self.seasonStats = seasonStats
        self.watchedVideoIds = watchedVideoIds
        self.historyByVideoId = historyByVideoId
        self.minUnwatchedRegularSE = minUnwatchedRegularSE
        self.minUnwatchedSpecialEpisode = minUnwatchedSpecialEpisode
    }

    public func seasonStats(for season: Int) -> SeasonWatchSummary {
        seasonStats[season] ?? .empty
    }

    public func historyEntry(for episode: VideoEpisode) -> WatchHistoryEntry? {
        historyByVideoId[episode.id]
    }

    public func isWatched(_ episode: VideoEpisode) -> Bool {
        watchedVideoIds.contains(episode.id)
    }

    public func hasUnwatchedEpisodesBefore(_ episode: VideoEpisode) -> Bool {
        if episode.season > 0 {
            guard let earliest = minUnwatchedRegularSE else { return false }
            return earliest.season < episode.season
                || (earliest.season == episode.season && earliest.episode < episode.episode)
        }
        guard let earliest = minUnwatchedSpecialEpisode else { return false }
        return earliest < episode.episode
    }
}

@MainActor
@Observable
public final class AppStore {
    public static let defaultSyncServerURL = "https://lumenfin-sync.juanix.workers.dev"
    public static let coreCinemetaManifestId = "com.linvo.cinemeta"
    private static let maxSearchHistoryCount = 12
    private static let releaseCheckCooldownSeconds: TimeInterval = 15 * 60
    public static let maxInitialContinueWatchingHydration = 12
    public static let maxContinueWatchingHydrationConcurrency = 4

    public private(set) var profiles: [StoredProfile] = [StoredProfile(meta: .mainDefault())]
    public private(set) var activeProfileId: ProfileId = .main
    public private(set) var lockState: ProfileLockState = .unlocked(lastActivity: Date())

    public var activeProfile: ProfileMeta {
        profiles.first(where: { $0.id == activeProfileId })?.meta
            ?? profiles.first?.meta
            ?? .mainDefault()
    }

    public private(set) var addons: [Addon] = [] {
        didSet {
            discoverCacheDirty = true
            if oldValue != addons { resetDetailCache() }
        }
    }
    public private(set) var library: [MediaMeta] = []
    public private(set) var customLists: [CustomList] = [] {
        didSet {
            dataRevision &+= 1
        }
    }
    public private(set) var listItems: [String: ListMembership] = [:] {
        didSet {
            dataRevision &+= 1
        }
    }
    public private(set) var savedMetas: [String: MediaMeta] = [:] {
        didSet {
            dataRevision &+= 1
        }
    }
    public private(set) var localFiles: [MediaMeta] = []
    public private(set) var libraryMigratedV2: Bool = true
    public private(set) var history: [WatchHistoryEntry] = [] {
        didSet {
            historyIndexDirty = true
            dataRevision &+= 1
        }
    }
    public private(set) var searchHistory: [String] = []
    public private(set) var rememberedSeasons: [String: Int] = [:]
    public private(set) var episodeNotifications: Set<String> = [] {
        didSet {
            dataRevision &+= 1
        }
    }
    public private(set) var notifiedEpisodes: Set<String> = []
    public private(set) var releaseNotifications: Set<String> = [] {
        didSet {
            dataRevision &+= 1
        }
    }
    public private(set) var notifiedReleases: Set<String> = []
    public private(set) var releaseNotificationStates: [String: ReleaseNotificationState] = [:]
    public let downloadManager = DownloadManager()

    public var preferredPlayer: PreferredPlayer = .inApp {
        didSet {
            if hasLoadedProfile, preferredPlayer != oldValue {
                scheduleSave()
            }
        }
    }

    public var seekIntervalSeconds: Int = 10 {
        didSet {
            if hasLoadedProfile, seekIntervalSeconds != oldValue {
                scheduleSave()
            }
        }
    }

    public var hdrMode: HDRMode = .auto {
        didSet {
            if hasLoadedProfile, hdrMode != oldValue {
                scheduleSave()
            }
        }
    }

    public var videoFillMode: VideoFillMode = .fit {
        didSet {
            if hasLoadedProfile, videoFillMode != oldValue {
                scheduleSave()
            }
        }
    }

    public var subtitleAppearance: SubtitleAppearance = SubtitleAppearance() {
        didSet {
            if hasLoadedProfile, subtitleAppearance != oldValue {
                scheduleSave()
            }
        }
    }

    public var themeId: String = "monochrome" {
        didSet {
            AppThemeState.shared.apply(themeId: themeId)
            if hasLoadedProfile, themeId != oldValue {
                scheduleSave()
            }
        }
    }

    public var interfaceLanguage: String = "en" {
        didSet {
            AppLanguageState.shared.apply(languageCode: interfaceLanguage)
            if hasLoadedProfile, interfaceLanguage != oldValue {
                scheduleSave()
            }
        }
    }

    public var spotlightAutoplay: Bool = true {
        didSet {
            if hasLoadedProfile, spotlightAutoplay != oldValue {
                scheduleSave()
            }
        }
    }

    public var showSpotlight: Bool = true {
        didSet {
            if hasLoadedProfile, showSpotlight != oldValue {
                scheduleSave()
            }
        }
    }

    public var blurUnwatched: Bool = false {
        didSet {
            if hasLoadedProfile, blurUnwatched != oldValue {
                scheduleSave()
            }
        }
    }

    public var showPlayerClock: Bool = false {
        didSet {
            if hasLoadedProfile, showPlayerClock != oldValue {
                scheduleSave()
            }
        }
    }

    public var showPlayerStats: Bool = false {
        didSet {
            if hasLoadedProfile, showPlayerStats != oldValue {
                scheduleSave()
            }
        }
    }

    public var skipSegmentsEnabled: Bool = true {
        didSet {
            if hasLoadedProfile, skipSegmentsEnabled != oldValue {
                scheduleSave()
            }
        }
    }

    public var backgroundPlayEnabled: Bool = true {
        didSet {
            if hasLoadedProfile, backgroundPlayEnabled != oldValue {
                scheduleSave()
            }
        }
    }

    public var autoplayNextEpisode: Bool = true {
        didSet {
            if hasLoadedProfile, autoplayNextEpisode != oldValue {
                scheduleSave()
            }
        }
    }

    public var nextVideoCountdownSecs: Int = 10 {
        didSet {
            if hasLoadedProfile, nextVideoCountdownSecs != oldValue {
                scheduleSave()
            }
        }
    }

    public var defaultPlaybackSpeed: Double = 1.0 {
        didSet {
            if hasLoadedProfile, abs(defaultPlaybackSpeed - oldValue) > 0.001 {
                scheduleSave()
            }
        }
    }

    public var primaryAudioLanguage: String = "eng" {
        didSet {
            if hasLoadedProfile, primaryAudioLanguage != oldValue {
                scheduleSave()
            }
        }
    }

    public var secondaryAudioLanguage: String = "" {
        didSet {
            if hasLoadedProfile, secondaryAudioLanguage != oldValue {
                scheduleSave()
            }
        }
    }

    public var primarySubLanguage: String = "eng" {
        didSet {
            if hasLoadedProfile, primarySubLanguage != oldValue {
                scheduleSave()
            }
        }
    }

    public var secondarySubLanguage: String = "" {
        didSet {
            if hasLoadedProfile, secondarySubLanguage != oldValue {
                scheduleSave()
            }
        }
    }

    public var assStyling: Bool = true {
        didSet {
            if hasLoadedProfile, assStyling != oldValue {
                scheduleSave()
            }
        }
    }

    public var audioChannels: AudioChannels = .auto {
        didSet {
            if hasLoadedProfile, audioChannels != oldValue {
                scheduleSave()
            }
        }
    }

    public var subtitleBackgroundColor: SubtitleBackgroundColor = .none {
        didSet {
            if hasLoadedProfile, subtitleBackgroundColor != oldValue {
                scheduleSave()
            }
        }
    }

    public var subtitleOutlineColor: SubtitleOutlineColor = .black {
        didSet {
            if hasLoadedProfile, subtitleOutlineColor != oldValue {
                scheduleSave()
            }
        }
    }

    public var verifyShowTelemetry: Bool = false

    public var syncServerURL: String = AppStore.defaultSyncServerURL {
        didSet {
            if hasLoadedProfile, syncServerURL != oldValue {
                scheduleSave()
            }
        }
    }

    public private(set) var syncEmail: String?
    public var isSyncSignedIn: Bool { syncToken != nil }
    public private(set) var isSyncing: Bool = false
    public private(set) var lastSyncDate: Date?
    public private(set) var lastSyncedAtMs: Int64?
    public var syncStatusMessage: String?
    public var syncErrorMessage: String?

    public private(set) var boardRails: [CatalogRail] = []
    public private(set) var isLoadingBoard: Bool = false
    public var boardError: String?

    public var searchQuery: String = ""
    public var searchKindFilter: String = "all"

    public private(set) var calendarLoading: Bool = false
    public var calendarError: String?
    public private(set) var calendarLastUpdated: Date?

    public var activePlayback: PlaybackSession?

    public private(set) var isInstallingAddon: Bool = false
    public var addonStatusMessage: String?
    public var addonErrorMessage: String?

    private var syncToken: String?
    private var syncAccountId: String?
    public private(set) var ratings: [String: SyncRatingRecord] = [:]
    private var ratingsBackfilled = false
    private var syncCursor: Int64 = 0
    @ObservationIgnored private var syncDirtyInitialized: Bool = false
    @ObservationIgnored private var syncDirty: SyncDirtyState = SyncDirtyState()
    private var calendarEpisodeCache: [String: [VideoEpisode]] = [:] {
        didSet {
            dataRevision &+= 1
        }
    }
    private var seriesVideosCache: [String: [VideoEpisode]] = [:] {
        didSet {
            dataRevision &+= 1
        }
    }

    private struct WatchStatsCacheKey: Hashable {
        let revision: UInt64
        let sort: WatchSort
        let today: CalendarYMD
    }

    private struct MonthCalendarCacheKey: Hashable {
        let revision: UInt64
        let year: Int
        let month: Int
    }

    private struct UpcomingRecentCalendarCacheKey: Hashable {
        let revision: UInt64
        let windowDays: Int
        let today: CalendarYMD
    }

    private struct DetailWatchSnapshotCacheKey: Hashable {
        let revision: UInt64
        let kind: String
        let id: String
        let videoCount: Int
        let today: CalendarYMD
    }

    @ObservationIgnored private var dataRevision: UInt64 = 0
    @ObservationIgnored private var cachedWatchStats: (key: WatchStatsCacheKey, value: WatchStats)?
    @ObservationIgnored private var cachedMonthCalendar: (key: MonthCalendarCacheKey, value: [Int: [CalendarEpisode]])?
    @ObservationIgnored private var cachedUpcomingRecentCalendar: (
        key: UpcomingRecentCalendarCacheKey,
        value: (upcoming: [CalendarEpisode], recent: [CalendarEpisode])
    )?
    @ObservationIgnored private var cachedDetailWatchSnapshot: (
        key: DetailWatchSnapshotCacheKey,
        value: DetailWatchSnapshot
    )?
    @ObservationIgnored internal private(set) var watchStatsBuildCountForTesting: Int = 0
    @ObservationIgnored internal private(set) var detailSnapshotBuildCountForTesting: Int = 0
    @ObservationIgnored internal private(set) var calendarBuildCountForTesting: Int = 0

    private static let detailNetwork: NWPathMonitor = {
        let monitor = NWPathMonitor()
        monitor.start(queue: DispatchQueue(label: "lumenfin.detail-network"))
        return monitor
    }()

    @ObservationIgnored private var previewStarts: [ContinuousClock.Instant] = []
    @ObservationIgnored private var previewing: Set<String> = []
    @ObservationIgnored private var detailPreviews: [String: (meta: MediaMeta, expires: ContinuousClock.Instant)] = [:]
    @ObservationIgnored private var detailService = DetailsEnrichmentService()
    private(set) var detailGeneration = UUID()
    @ObservationIgnored internal private(set) var addonClient: AddonClient
    @ObservationIgnored private let profileURL: URL
    @ObservationIgnored private var hasLoadedProfile: Bool = false
    @ObservationIgnored private var cachedSyncClient: LumenfinSyncClient?
    @ObservationIgnored private var cachedSyncClientURL: String?
    @ObservationIgnored private var syncPollTask: Task<Void, Never>?
    @ObservationIgnored private var pendingSaveTask: Task<Void, Never>?
    @ObservationIgnored private var syncGeneration: UInt64 = 0
    @ObservationIgnored private var syncPending: Bool = false
    @ObservationIgnored private var syncPendingBackgroundPoll: Bool = true
    @ObservationIgnored private var syncPendingPushLocal: Bool = false
    @ObservationIgnored private var lastProgressPushTimes: [String: Date] = [:]
    @ObservationIgnored private var pendingRemovedProgress: [String: SyncProgressRecord] = [:]
    @ObservationIgnored private var libraryUpdatedAtMs: [String: Int64] = [:]
    @ObservationIgnored private var libraryRemovedAtMs: [String: Int64] = [:]
    @ObservationIgnored private var lastActivityDate: Date = Date()
    @ObservationIgnored private var lastReleaseCheckAt: Date?
    @ObservationIgnored private var isCheckingReleaseNotifications: Bool = false
    @ObservationIgnored private var releaseCheckGeneration: UInt64 = 0

    @ObservationIgnored private var historyIndexDirty: Bool = true
    @ObservationIgnored private var cachedHistoryByVideoKey: [String: WatchHistoryEntry] = [:]
    @ObservationIgnored private var cachedLatestHistoryByMediaKey: [String: WatchHistoryEntry] = [:]
    @ObservationIgnored private var cachedWatchedVideoIdsByMediaKey: [String: Set<String>] = [:]
    @ObservationIgnored private var cachedWatchedAnyByMediaKey: Set<String> = []
    @ObservationIgnored private var cachedHistoryByMetaAndVideo: [String: WatchHistoryEntry] = [:]
    @ObservationIgnored private var cachedHistoryByMetaSeasonEpisode: [String: WatchHistoryEntry] = [:]
    @ObservationIgnored private var cachedContinueWatching: [WatchHistoryEntry] = []
    @ObservationIgnored private var discoverCacheDirty: Bool = true
    @ObservationIgnored private var cachedDiscoverTypes: [String] = []
    @ObservationIgnored private var cachedDiscoverCatalogsByKind: [String: [DiscoverCatalogOption]] = [:]
    @ObservationIgnored private var attemptedContinueWatchingHydrationKeys: Set<String> = []
    @ObservationIgnored private var attemptedWatchedHydrationKeys: Set<String> = []
    @ObservationIgnored private var attemptedWatchStatsHydrationKeys: Set<String> = []
    @ObservationIgnored private var metadataHydrationTasks: [UUID: Task<[MediaMeta], Never>] = [:]

    public init() {
        _ = Self.detailNetwork
        self.addonClient = AddonClient()
        self.profileURL = Self.makeProfileURL()
        loadProfile()
        AppThemeState.shared.apply(themeId: themeId)
        AppLanguageState.shared.apply(languageCode: interfaceLanguage)
        self.hasLoadedProfile = true
    }

    internal init(profileURL: URL, addonClient: AddonClient = AddonClient()) {
        self.addonClient = addonClient
        self.profileURL = profileURL
        loadProfile()
        AppThemeState.shared.apply(themeId: themeId)
        AppLanguageState.shared.apply(languageCode: interfaceLanguage)
        self.hasLoadedProfile = true
    }

    @discardableResult
    public func createProfile(
        name: String,
        color: ProfileAvatarColor,
        copyAddons: Bool
    ) throws -> ProfileMeta {
        let validatedName = try ProfileMeta.validateName(name)
        syncActiveProfileIntoStore()

        var newId = ProfileId.generate()
        while profiles.contains(where: { $0.id == newId }) {
            newId = ProfileId.generate()
        }

        let meta = ProfileMeta(
            id: newId,
            name: validatedName,
            avatarColor: color,
            isAdmin: false,
            pinHash: nil,
            lockTimeout: .never
        )
        var data = ProfileData(
            themeId: themeId,
            interfaceLanguage: interfaceLanguage,
            spotlightAutoplay: spotlightAutoplay
        )
        if copyAddons {
            data.addons = addons
        }

        profiles.append(StoredProfile(meta: meta, data: data))
        saveProfile()
        return meta
    }

    public func updateProfile(
        id: ProfileId,
        name: String,
        color: ProfileAvatarColor
    ) throws {
        guard let index = profiles.firstIndex(where: { $0.id == id }) else {
            throw AppStoreProfileError.profileNotFound
        }
        let validatedName = try ProfileMeta.validateName(name)
        profiles[index].meta.name = validatedName
        profiles[index].meta.avatarColor = color
        saveProfile()
    }

    public func switchProfile(to id: ProfileId) {
        guard id != activeProfileId,
              let targetIndex = profiles.firstIndex(where: { $0.id == id })
        else {
            return
        }

        syncActiveProfileIntoStore()
        resetTransientProfileState()

        activeProfileId = id
        let target = profiles[targetIndex]
        applyProfileData(target.data, preserveGlobalTheme: true)
        cachedWatchStats = nil
        cachedMonthCalendar = nil
        cachedUpcomingRecentCalendar = nil
        cachedDetailWatchSnapshot = nil
        lockState = ProfileLockState.initial(for: target.meta)
        saveProfile()

        startSyncPollingIfNeeded()
        if isSyncSignedIn {
            Task { [weak self] in
                await self?.syncNow()
            }
        }
        Task { [weak self] in
            await self?.refreshBoard()
        }
    }

    public func deleteProfile(id: ProfileId, pin: String?) throws {
        guard profiles.count > 1 else {
            throw AppStoreProfileError.cannotDeleteLastProfile
        }
        guard let index = profiles.firstIndex(where: { $0.id == id }) else {
            throw AppStoreProfileError.profileNotFound
        }

        if profiles[index].meta.hasPin {
            guard let pin, !pin.isEmpty else {
                throw AppStoreProfileError.pinRequired
            }
            guard verifyProfilePin(id: id, pin: pin) else {
                throw AppStoreProfileError.invalidPin
            }
        }

        syncActiveProfileIntoStore()
        let deletingActive = (id == activeProfileId)
        profiles.remove(at: index)

        if !profiles.contains(where: { $0.meta.isAdmin }) {
            profiles[0].meta.isAdmin = true
        }

        if deletingActive {
            resetTransientProfileState()
            let fallback = profiles[0]
            activeProfileId = fallback.id
            applyProfileData(fallback.data, preserveGlobalTheme: true)
            lockState = ProfileLockState.initial(for: fallback.meta)
            saveProfile()

            startSyncPollingIfNeeded()
            if isSyncSignedIn {
                Task { [weak self] in
                    await self?.syncNow()
                }
            }
            Task { [weak self] in
                await self?.refreshBoard()
            }
        } else {
            saveProfile()
        }
    }

    public func profileCounts(for id: ProfileId) -> ProfileCounts {
        if id == activeProfileId {
            return ProfileCounts(
                libraryCount: totalSavedTitlesCount,
                historyCount: history.count,
                addonCount: addons.count
            )
        }
        guard let stored = profiles.first(where: { $0.id == id }) else {
            return ProfileCounts(libraryCount: 0, historyCount: 0, addonCount: 0)
        }
        return ProfileCounts(
            libraryCount: Self.countSavedTitles(
                customLists: stored.data.customLists,
                listItems: stored.data.listItems,
                localFiles: stored.data.localFiles
            ),
            historyCount: stored.data.history.count,
            addonCount: stored.data.addons.count
        )
    }

    public func cloneAddons(
        from sourceId: ProfileId,
        to targetId: ProfileId,
        mode: AddonCloneMode
    ) throws {
        syncActiveProfileIntoStore()
        guard let sourceIndex = profiles.firstIndex(where: { $0.id == sourceId }),
              let targetIndex = profiles.firstIndex(where: { $0.id == targetId })
        else {
            throw AppStoreProfileError.profileNotFound
        }
        guard sourceId != targetId else { return }

        let sourceAddons = profiles[sourceIndex].data.addons
        let updatedAddons: [Addon]
        switch mode {
        case .replace:
            updatedAddons = sourceAddons
        case .merge:
            var merged = profiles[targetIndex].data.addons
            var existingURLs = Set(merged.map(\.url))
            for addon in sourceAddons where existingURLs.insert(addon.url).inserted {
                merged.append(addon)
            }
            updatedAddons = merged
        }

        profiles[targetIndex].data.addons = updatedAddons
        if targetId == activeProfileId {
            addons = updatedAddons
            saveProfile()
            Task { [weak self] in
                await self?.refreshBoard()
            }
        } else {
            saveProfile()
        }
    }

    public func setProfilePin(id: ProfileId, newPin: String) throws {
        guard let index = profiles.firstIndex(where: { $0.id == id }) else {
            throw AppStoreProfileError.profileNotFound
        }
        let code = try PinCode.parse(newPin)
        let hash = try PinHash.hash(code)
        profiles[index].meta.pinHash = hash
        saveProfile()
    }

    public func changeProfilePin(
        id: ProfileId,
        currentPin: String,
        newPin: String
    ) throws {
        guard let index = profiles.firstIndex(where: { $0.id == id }) else {
            throw AppStoreProfileError.profileNotFound
        }
        if profiles[index].meta.hasPin {
            guard verifyProfilePin(id: id, pin: currentPin) else {
                throw AppStoreProfileError.invalidPin
            }
        }
        let code = try PinCode.parse(newPin)
        let hash = try PinHash.hash(code)
        profiles[index].meta.pinHash = hash
        saveProfile()
    }

    public func removeProfilePin(id: ProfileId, currentPin: String) throws {
        guard let index = profiles.firstIndex(where: { $0.id == id }) else {
            throw AppStoreProfileError.profileNotFound
        }
        if profiles[index].meta.hasPin {
            guard verifyProfilePin(id: id, pin: currentPin) else {
                throw AppStoreProfileError.invalidPin
            }
        }
        profiles[index].meta.pinHash = nil
        if id == activeProfileId && lockState.isLocked {
            lockState = .unlocked(lastActivity: Date())
        }
        saveProfile()
    }

    public func verifyProfilePin(id: ProfileId, pin: String) -> Bool {
        guard let profile = profiles.first(where: { $0.id == id }),
              let pinHash = profile.meta.pinHash,
              let code = try? PinCode.parse(pin)
        else {
            return false
        }
        return pinHash.verify(code)
    }

    public func setProfileLockTimeout(id: ProfileId, timeout: ProfileLockTimeout) {
        guard let index = profiles.firstIndex(where: { $0.id == id }) else { return }
        guard profiles[index].meta.lockTimeout != timeout else { return }
        profiles[index].meta.lockTimeout = timeout
        saveProfile()
    }

    public func lockActiveProfile() {
        guard activeProfile.hasPin else { return }
        lockState = .locked(profileId: activeProfileId, reason: .manualLock)
    }

    @discardableResult
    public func unlockWithPin(_ pin: String) -> Bool {
        let targetId = lockState.lockedProfileId ?? activeProfileId
        guard verifyProfilePin(id: targetId, pin: pin) else {
            return false
        }
        let now = Date()
        lastActivityDate = now
        lockState = .unlocked(lastActivity: now)
        return true
    }

    public func checkInactivityLock(activelyPlaying: Bool) {
        guard !lockState.isLocked else { return }
        let active = activeProfile
        guard active.hasPin else { return }
        let now = Date()
        if activelyPlaying {
            lastActivityDate = now
            return
        }
        guard let timeout = active.lockTimeout.seconds else { return }
        if max(0, now.timeIntervalSince(lastActivityDate)) >= timeout {
            lockState = .locked(profileId: active.id, reason: .inactivityTimeout)
        }
    }

    public func rememberSearch(_ query: String) {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        searchHistory.removeAll { $0.caseInsensitiveCompare(trimmed) == .orderedSame }
        searchHistory.insert(trimmed, at: 0)
        if searchHistory.count > Self.maxSearchHistoryCount {
            searchHistory = Array(searchHistory.prefix(Self.maxSearchHistoryCount))
        }
        scheduleSave()
    }

    public func clearSearchHistory() {
        guard !searchHistory.isEmpty else { return }
        searchHistory = []
        scheduleSave()
    }

    public func bootstrap() async {
        if addons.isEmpty {
            do {
                let cinemeta = try await addonClient.installAddon(
                    from: AddonClient.defaultCinemetaManifestURL
                )
                addons = [cinemeta]
                saveProfile()
            } catch {
                boardError = error.localizedDescription
            }
        }
        startSyncPollingIfNeeded()
        if isSyncSignedIn {
            Task { [weak self] in
                await self?.syncNow()
            }
        }
        await refreshBoard()
    }

    public func refreshBoard() async {
        isLoadingBoard = true
        boardError = nil
        defer { isLoadingBoard = false }

        var targets: [(index: Int, addon: Addon, catalog: AddonCatalog)] = []
        for addon in addons {
            for catalog in addon.catalogs where catalog.required.isEmpty {
                targets.append((targets.count, addon, catalog))
                if targets.count >= 6 { break }
            }
            if targets.count >= 6 { break }
        }

        guard !targets.isEmpty else {
            boardRails = []
            return
        }

        let client = addonClient
        var fetched: [(index: Int, rail: CatalogRail)] = []
        var firstError: String?

        await withTaskGroup(of: (Int, Result<CatalogRail, any Error>).self) { group in
            for target in targets {
                group.addTask {
                    do {
                        let items = try await client.fetchCatalog(
                            addon: target.addon,
                            catalog: target.catalog
                        )
                        let railTitle: String
                        if target.catalog.name.lowercased() == target.catalog.kind.lowercased() {
                            railTitle = "\(target.addon.name) · \(target.catalog.name.capitalized)"
                        } else {
                            railTitle = "\(target.catalog.name) · \(target.catalog.kind.capitalized)"
                        }
                        let rail = CatalogRail(
                            id: "\(target.addon.id)::\(target.catalog.uniqueKey)",
                            title: railTitle,
                            kind: target.catalog.kind,
                            items: items,
                            addonURL: target.addon.url,
                            catalogId: target.catalog.id
                        )
                        return (target.index, .success(rail))
                    } catch {
                        return (target.index, .failure(error))
                    }
                }
            }

            for await (index, outcome) in group {
                switch outcome {
                case .success(let rail):
                    if !rail.items.isEmpty {
                        fetched.append((index, rail))
                    }
                case .failure(let error):
                    if firstError == nil {
                        firstError = error.localizedDescription
                    }
                }
            }
        }

        fetched.sort { $0.index < $1.index }
        let rails = fetched.map(\.rail)
        boardRails = rails

        if rails.isEmpty, let firstError {
            boardError = firstError
        }
    }

    private func ensureDiscoverCache() {
        // EXTERNAL(Swift Observation): read tracked addons before checking @ObservationIgnored discoverCacheDirty so SwiftUI registers dependency.
        let currentAddons = addons
        guard discoverCacheDirty else { return }
        discoverCacheDirty = false

        var seenKinds = Set<String>()
        var orderedKinds: [String] = []
        var entriesByKind: [String: [(addon: Addon, catalog: AddonCatalog, baseTitle: String)]] = [:]
        var seenOptionIDs = Set<String>()

        for addon in currentAddons {
            for catalog in addon.catalogs where Self.isDiscoverableCatalog(catalog) {
                let kind = catalog.kind.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !kind.isEmpty else { continue }
                if seenKinds.insert(kind).inserted {
                    orderedKinds.append(kind)
                }
                let optionId = "\(addon.url.absoluteString)::\(catalog.kind)::\(catalog.id)"
                guard seenOptionIDs.insert(optionId).inserted else { continue }
                let trimmedName = catalog.name.trimmingCharacters(in: .whitespacesAndNewlines)
                let baseTitle: String
                if trimmedName.isEmpty {
                    baseTitle = catalog.id
                } else if trimmedName.caseInsensitiveCompare(catalog.kind) == .orderedSame {
                    baseTitle = "\(addon.name) · \(trimmedName.capitalized)"
                } else {
                    baseTitle = trimmedName
                }
                entriesByKind[kind, default: []].append((addon: addon, catalog: catalog, baseTitle: baseTitle))
            }
        }

        let priority = ["movie", "series"]
        var resolvedTypes: [String] = []
        for kind in priority where seenKinds.contains(kind) {
            resolvedTypes.append(kind)
        }
        for kind in orderedKinds where !priority.contains(kind) {
            resolvedTypes.append(kind)
        }
        cachedDiscoverTypes = resolvedTypes

        var resolvedCatalogs: [String: [DiscoverCatalogOption]] = [:]
        for (kind, entries) in entriesByKind {
            var titleCounts: [String: Int] = [:]
            for entry in entries {
                titleCounts[entry.baseTitle.lowercased(), default: 0] += 1
            }
            resolvedCatalogs[kind] = entries.map { entry in
                let needsDisambiguation = (titleCounts[entry.baseTitle.lowercased()] ?? 0) > 1
                let displayTitle: String
                if needsDisambiguation,
                   !entry.baseTitle.localizedCaseInsensitiveContains(entry.addon.name)
                {
                    displayTitle = "\(entry.baseTitle) · \(entry.addon.name)"
                } else {
                    displayTitle = entry.baseTitle
                }
                return DiscoverCatalogOption(
                    addon: entry.addon,
                    catalog: entry.catalog,
                    displayTitle: displayTitle
                )
            }
        }
        cachedDiscoverCatalogsByKind = resolvedCatalogs
    }

    public var discoverTypes: [String] {
        ensureDiscoverCache()
        return cachedDiscoverTypes
    }

    public func discoverCatalogs(for kind: String) -> [DiscoverCatalogOption] {
        let targetKind = kind.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !targetKind.isEmpty else { return [] }
        ensureDiscoverCache()
        return cachedDiscoverCatalogsByKind[targetKind] ?? []
    }

    public func fetchDiscoverCatalog(
        option: DiscoverCatalogOption,
        genre: String? = nil,
        skip: Int = 0
    ) async throws -> [MediaMeta] {
        let trimmedGenre = genre?.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveGenre: String?
        if let trimmedGenre, !trimmedGenre.isEmpty {
            effectiveGenre = trimmedGenre
        } else if option.catalog.required.contains(where: { $0.caseInsensitiveCompare("genre") == .orderedSame }) {
            effectiveGenre = option.catalog.genres.first
        } else {
            effectiveGenre = nil
        }

        return try await addonClient.fetchCatalog(
            addon: option.addon,
            catalog: option.catalog,
            genre: effectiveGenre,
            skip: max(0, skip)
        )
    }

    public func catalogOption(for rail: CatalogRail) -> DiscoverCatalogOption? {
        let options = discoverCatalogs(for: rail.kind)
        if let addonURL = rail.addonURL, let catalogId = rail.catalogId {
            return options.first {
                $0.addon.url == addonURL && $0.catalog.id == catalogId
            }
        }
        return options.first { $0.id == rail.id }
    }

    private static func isDiscoverableCatalog(_ catalog: AddonCatalog) -> Bool {
        !catalog.required.contains { $0.caseInsensitiveCompare("search") == .orderedSame }
    }

    func detailSeed(for meta: MediaMeta) -> MediaMeta {
        let key = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        let saved = savedMetas[key].map { meta.mergedPreservingRicher(with: $0) } ?? meta
        guard let preview = detailPreviews[key], preview.expires > .now else { return saved }
        return saved.mergedPreservingRicher(with: preview.meta)
    }

    func rememberDetails(_ meta: MediaMeta) {
        let key = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        if detailPreviews.count >= 24, detailPreviews[key] == nil,
           let oldest = detailPreviews.min(by: { $0.value.expires < $1.value.expires }) {
            detailPreviews[oldest.key] = nil
        }
        detailPreviews[key] = (meta, .now + .seconds(300))
        if savedMetas[key] != nil || localFiles.contains(where: { $0.id == meta.id && $0.kind == meta.kind }) {
            enrichStoredMeta(with: meta)
        }
    }

    var canWarmDetails: Bool {
        let path = Self.detailNetwork.currentPath
        return path.status == .satisfied && !path.isExpensive && !path.isConstrained
            && !path.usesInterfaceType(.cellular) && !ProcessInfo.processInfo.isLowPowerModeEnabled
            && UIApplication.shared.applicationState == .active
    }

    func previewDetails(_ meta: MediaMeta, search: Bool) async {
        let generation = detailGeneration
        guard meta.kind != "local", !meta.id.isEmpty,
              (try? await Task.sleep(for: .milliseconds(450))) != nil,
              generation == detailGeneration, canWarmDetails else { return }
        let key = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        guard detailPreviews[key].map({ $0.expires > .now }) != true,
              let addon = addons.first(where: { $0.supports(resource: "meta", kind: meta.kind, id: meta.id) })
        else { return }
        previewStarts.removeAll { $0 < .now - .seconds(15) }
        guard previewStarts.count < (search ? 4 : 2), previewing.count < 2,
              previewing.insert(key).inserted else { return }
        previewStarts.append(.now)
        defer { if generation == detailGeneration { previewing.remove(key) } }
        guard let remote = try? await addonClient.fetchMeta(addon: addon, kind: meta.kind, id: meta.id),
              !Task.isCancelled, generation == detailGeneration, remote.id == meta.id, remote.kind == meta.kind
        else { return }
        let preview = detailSeed(for: meta).mergedPreservingRicher(with: remote)
        rememberDetails(preview)
        async let artwork: Void = warmArtwork(preview, season: rememberedSeason(for: meta.id) ?? preview.seasons.first)
        var extra = DetailsEnrichment.empty
        if preview.isSeries, let imdb = preview.resolvedImdbId, canWarmDetails {
            extra = await detailService.fetchTVMazeEnrichment(imdbId: imdb) ?? .empty
        }
        if !Task.isCancelled, generation == detailGeneration, canWarmDetails,
           preview.details?.certification == nil, preview.certification == nil,
           let query = CertificationQuery.from(meta: preview) {
            extra.certification = await detailService.fetchCertification(for: query)
        }
        if !Task.isCancelled, generation == detailGeneration, !extra.isEmpty {
            var updated = detailSeed(for: preview)
            updated.details = extra.merged(with: updated.details ?? .empty)
            rememberDetails(updated)
        }
        await artwork
    }

    func warmArtwork(_ meta: MediaMeta, season: Int?) async {
        let generation = detailGeneration
        guard canWarmDetails else { return }
        var requests: [(URL?, Int, Bool)] = [
            (meta.backdropArtworkURLs.first, 1280, false), (meta.logo, 780, false), (meta.logo, 420, false),
            (meta.resolvedTrailers.first?.thumbnailURLs.first, 540, false)
        ]
        if let season {
            requests.append((meta.details?.seasonPosters[season], 280, false))
            for episode in meta.videos.lazy.filter({ $0.season == season }).prefix(4) {
                let blur = blurUnwatched && !isEpisodeWatched(for: meta, episode: episode)
                requests.append((meta.episodeArtworkURLs(for: episode).first, 340, blur))
            }
        }
        for member in (meta.details ?? .empty).mergedCast(for: meta).prefix(4) {
            requests.append((member.photo, 240, false))
        }
        for (url, size, blur) in requests {
            guard !Task.isCancelled, generation == detailGeneration, canWarmDetails else { return }
            if let url {
                _ = await ImagePipeline.shared.image(for: url, maxPixelSize: size, blur: blur)
            }
        }
    }

    public func fetchFullMeta(for meta: MediaMeta) async throws -> MediaMeta {
        let generation = detailGeneration
        let supportingAddons = addons.filter {
            $0.supports(resource: "meta", kind: meta.kind, id: meta.id)
        }
        var primary: MediaMeta?
        for addon in supportingAddons {
            guard generation == detailGeneration, !Task.isCancelled else { throw CancellationError() }
            guard let full = try? await addonClient.fetchMeta(
                addon: addon,
                kind: meta.kind,
                id: meta.id
            ) else {
                continue
            }
            if let existing = primary {
                primary = Self.enrichMissingDetails(existing, from: full)
            } else {
                primary = full
            }
            if let current = primary,
               current.castMembers.contains(where: { $0.photo != nil }),
               current.certification != nil,
               current.originalLanguage != nil
            {
                break
            }
        }
        if let resolved = primary {
            guard generation == detailGeneration, !Task.isCancelled else { throw CancellationError() }
            enrichStoredMeta(with: resolved)
            enrichHistoryMetadata(with: resolved)
            return resolved
        }
        if supportingAddons.isEmpty,
           let resolved = try? await addonClient.fetchMetaFromAddons(
               addons: addons,
               request: metaRequest(for: meta)
           )
        {
            guard generation == detailGeneration, !Task.isCancelled else { throw CancellationError() }
            enrichStoredMeta(with: resolved)
            enrichHistoryMetadata(with: resolved)
            return resolved
        }
        return meta
    }

    private func metaRequest(for meta: MediaMeta) -> MetaRequest {
        let key = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        return Self.metaRequest(for: meta, saved: savedMetas[key])
    }

    private static func metaRequest(for meta: MediaMeta, saved: MediaMeta?) -> MetaRequest {
        var request = MetaRequest(meta: meta)
        if let saved {
            if request.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                request.name = saved.name
            }
            if request.year == nil {
                request.year = saved.year
            }
            if request.imdbId == nil {
                request.imdbId = saved.imdbId
            }
        }
        return request
    }

    private static func enrichMissingDetails(_ primary: MediaMeta, from supplemental: MediaMeta) -> MediaMeta {
        let primaryHasCastPhotos = primary.castMembers.contains(where: { $0.photo != nil })
        let supplementalHasCastPhotos = supplemental.castMembers.contains(where: { $0.photo != nil })
        let resolvedCastMembers = (!primaryHasCastPhotos && supplementalHasCastPhotos)
            ? supplemental.castMembers
            : (primary.castMembers.isEmpty ? supplemental.castMembers : primary.castMembers)
        let resolvedCast = resolvedCastMembers.isEmpty
            ? (primary.cast.isEmpty ? supplemental.cast : primary.cast)
            : resolvedCastMembers.map(\.name)
        let resolvedTrailers = primary.trailers.isEmpty ? supplemental.trailers : primary.trailers

        return MediaMeta(
            id: primary.id,
            kind: primary.kind,
            name: primary.name.isEmpty ? supplemental.name : primary.name,
            imdbId: primary.imdbId ?? supplemental.imdbId,
            poster: primary.poster ?? supplemental.poster,
            background: primary.background ?? supplemental.background,
            logo: primary.logo ?? supplemental.logo,
            description: primary.description ?? supplemental.description,
            year: primary.year ?? supplemental.year,
            rating: primary.rating ?? supplemental.rating,
            genres: primary.genres.isEmpty ? supplemental.genres : primary.genres,
            videos: primary.videos.isEmpty ? supplemental.videos : primary.videos,
            defaultVideo: primary.defaultVideo ?? supplemental.defaultVideo,
            runtime: primary.runtime ?? supplemental.runtime,
            cast: resolvedCast,
            castMembers: resolvedCastMembers,
            directors: primary.directors.isEmpty ? supplemental.directors : primary.directors,
            posterShape: primary.posterShape ?? supplemental.posterShape,
            writers: primary.writers.isEmpty ? supplemental.writers : primary.writers,
            awards: primary.awards ?? supplemental.awards,
            trailer: primary.trailer ?? resolvedTrailers.first?.url ?? supplemental.trailer,
            trailers: resolvedTrailers,
            status: primary.status ?? supplemental.status,
            released: primary.released ?? supplemental.released,
            certification: primary.certification ?? supplemental.certification,
            country: primary.country ?? supplemental.country,
            originalLanguage: primary.originalLanguage ?? supplemental.originalLanguage
        )
    }

    private func seriesKeysWithVideos() -> Set<String> {
        var keys = Set<String>()
        for meta in savedMetas.values where !meta.videos.isEmpty {
            keys.insert(WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id))
        }
        for entry in history where !entry.meta.videos.isEmpty {
            keys.insert(WatchlistConstants.savedMetaKey(kind: entry.meta.kind, id: entry.meta.id))
        }
        for (key, videos) in seriesVideosCache where !videos.isEmpty {
            keys.insert(key)
        }
        for (key, videos) in calendarEpisodeCache where !videos.isEmpty {
            keys.insert(key)
        }
        return keys
    }

    private func recordSeriesVideos(for meta: MediaMeta, preferIncoming: Bool = false) {
        guard !meta.videos.isEmpty, meta.kind != "local", !meta.id.isEmpty else { return }
        let key = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        let existingCount = seriesVideosCache[key]?.count ?? 0
        if preferIncoming || meta.videos.count > existingCount {
            seriesVideosCache[key] = meta.videos
        }
    }

    private func richestVideos(forKind kind: String, id: String, base: [VideoEpisode]) -> [VideoEpisode] {
        var best = base
        let savedKey = WatchlistConstants.savedMetaKey(kind: kind, id: id)
        if let saved = savedMetas[savedKey], saved.videos.count > best.count {
            best = saved.videos
        }
        if let cached = seriesVideosCache[savedKey], cached.count > best.count {
            best = cached
        }
        if let calCached = calendarEpisodeCache[savedKey], calCached.count > best.count {
            best = calCached
        }
        for entry in history where entry.meta.kind == kind && entry.meta.id == id {
            if entry.meta.videos.count > best.count {
                best = entry.meta.videos
            }
        }
        return best
    }

    private struct MetadataHydrationTarget: Sendable {
        let request: MetaRequest
        let key: String
    }

    private func metadataHydrationTargets(
        where isEligible: (WatchHistoryEntry, String) -> Bool
    ) -> [MetadataHydrationTarget] {
        var seen = Set<String>()
        var targets: [MetadataHydrationTarget] = []
        for entry in history {
            let key = WatchlistConstants.savedMetaKey(kind: entry.meta.kind, id: entry.meta.id)
            guard isEligible(entry, key), seen.insert(key).inserted else { continue }
            let request = Self.metaRequest(for: entry.meta, saved: savedMetas[key])
            targets.append(MetadataHydrationTarget(request: request, key: key))
        }
        return targets
    }

    private func watchedMetadataHydrationTargets() -> [MetadataHydrationTarget] {
        let seriesWithVideos = seriesKeysWithVideos()
        return metadataHydrationTargets { entry, key in
            entry.needsWatchedMetadataHydration(hasSeriesVideos: seriesWithVideos.contains(key))
        }
    }

    private func watchStatsMetadataHydrationTargets() -> [MetadataHydrationTarget] {
        let seriesWithVideos = seriesKeysWithVideos()
        return metadataHydrationTargets { entry, key in
            guard Self.countsTowardWatchStats(entry) else { return false }
            return entry.needsWatchedMetadataHydration(hasSeriesVideos: seriesWithVideos.contains(key))
                || (entry.meta.genres.isEmpty && (savedMetas[key]?.genres.isEmpty ?? true))
        }
    }

    private static func countsTowardWatchStats(_ entry: WatchHistoryEntry) -> Bool {
        entry.meta.kind != "local" && (entry.completions > 0 || entry.positionSeconds > 0)
    }

    public var watchedEntriesNeedingMetadataHydration: [String] {
        watchedMetadataHydrationTargets().map(\.key)
    }

    public var watchStatsEntriesNeedingMetadataHydration: [String] {
        watchStatsMetadataHydrationTargets().map(\.key)
    }

    public func hydrateWatchStatsMetadataIfNeeded() async {
        guard !history.isEmpty else { return }

        let initialSeriesWithVideos = seriesKeysWithVideos()
        applyRicherSavedMetadata(includingGenres: true) { entry, _ in
            Self.countsTowardWatchStats(entry)
        }

        let targets = fetchableTargets(
            watchStatsMetadataHydrationTargets(),
            excluding: attemptedWatchStatsHydrationKeys
        )
        guard !targets.isEmpty else { return }
        let statsKeys = Set(targets.map(\.key))
        let watchedKeys = statsKeys
            .subtracting(initialSeriesWithVideos)
            .subtracting(attemptedWatchedHydrationKeys)
        attemptedWatchStatsHydrationKeys.formUnion(statsKeys)
        attemptedWatchedHydrationKeys.formUnion(watchedKeys)

        if await fetchAndApplyMetadata(for: targets) == .cancelled {
            attemptedWatchStatsHydrationKeys.subtract(statsKeys)
            attemptedWatchedHydrationKeys.subtract(watchedKeys)
        }
    }

    public func hydrateWatchedMetadataIfNeeded() async {
        guard !history.isEmpty else { return }

        let initialSeriesWithVideos = seriesKeysWithVideos()
        applyRicherSavedMetadata(includingGenres: false) { entry, key in
            entry.needsWatchedMetadataHydration(hasSeriesVideos: initialSeriesWithVideos.contains(key))
        }

        let targets = fetchableTargets(
            watchedMetadataHydrationTargets(),
            excluding: attemptedWatchedHydrationKeys
        )
        guard !targets.isEmpty else { return }
        let watchedKeys = Set(targets.map(\.key))
        attemptedWatchedHydrationKeys.formUnion(watchedKeys)

        if await fetchAndApplyMetadata(for: targets) == .cancelled {
            attemptedWatchedHydrationKeys.subtract(watchedKeys)
        }
    }

    private func applyRicherSavedMetadata(
        includingGenres: Bool,
        where isEligible: (WatchHistoryEntry, String) -> Bool
    ) {
        var richer: [MediaMeta] = []
        var seen = Set<String>()
        for entry in history {
            let key = WatchlistConstants.savedMetaKey(kind: entry.meta.kind, id: entry.meta.id)
            guard isEligible(entry, key),
                  seen.insert(key).inserted,
                  let saved = savedMetas[key]
            else {
                continue
            }
            let addsName = entry.meta.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                && !saved.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            let addsPoster = entry.meta.poster == nil && saved.poster != nil
            let addsGenres = includingGenres && entry.meta.genres.isEmpty && !saved.genres.isEmpty
            let addsVideos = saved.videos.count > entry.meta.videos.count
            if addsName || addsPoster || addsGenres || addsVideos {
                richer.append(saved)
            }
        }
        for saved in richer {
            recordSeriesVideos(for: saved)
        }
        enrichHistoryMetadata(with: richer)
    }

    private func fetchableTargets(
        _ targets: [MetadataHydrationTarget],
        excluding attemptedKeys: Set<String>
    ) -> [MetadataHydrationTarget] {
        targets.filter { target in
            !attemptedKeys.contains(target.key)
                && AddonClient.canLookupMeta(addons: addons, request: target.request)
        }
    }

    private enum MetadataHydrationOutcome {
        case finished
        case cancelled
        case profileChanged
    }

    private func fetchAndApplyMetadata(
        for targets: [MetadataHydrationTarget]
    ) async -> MetadataHydrationOutcome {
        let addonsSnapshot = addons
        let client = addonClient
        let fetch = Task {
            await targets.concurrentCompactMap(maxConcurrency: 4) { target -> MediaMeta? in
                guard !Task.isCancelled else { return nil }
                return try? await client.fetchMetaFromAddons(
                    addons: addonsSnapshot,
                    request: target.request
                )
            }
        }
        let fetchId = UUID()
        metadataHydrationTasks[fetchId] = fetch
        let fetchedMetas = await withTaskCancellationHandler {
            await fetch.value
        } onCancel: {
            fetch.cancel()
        }
        guard metadataHydrationTasks.removeValue(forKey: fetchId) != nil else {
            return .profileChanged
        }

        for full in fetchedMetas {
            enrichStoredMeta(with: full)
        }
        enrichHistoryMetadata(with: fetchedMetas)
        return fetch.isCancelled ? .cancelled : .finished
    }

    private func resetMetadataHydrationAttempts() {
        attemptedContinueWatchingHydrationKeys.removeAll()
        attemptedWatchedHydrationKeys.removeAll()
        attemptedWatchStatsHydrationKeys.removeAll()
    }

    private func cancelMetadataHydration() {
        for task in metadataHydrationTasks.values {
            task.cancel()
        }
        metadataHydrationTasks.removeAll()
        resetMetadataHydrationAttempts()
    }

    public func hydrateContinueWatchingMetadataIfNeeded() async {
        let entries = continueWatchingEntries
        guard !entries.isEmpty else { return }

        var savedMetasToApply: [MediaMeta] = []
        var seenSavedKeys = Set<String>()
        for entry in entries where entry.needsContinueWatchingMetadataHydration {
            let key = WatchlistConstants.savedMetaKey(kind: entry.meta.kind, id: entry.meta.id)
            if seenSavedKeys.insert(key).inserted,
               let saved = savedMetas[key],
               !saved.videos.isEmpty || saved.background != nil
            {
                savedMetasToApply.append(saved)
            }
        }
        if !savedMetasToApply.isEmpty {
            enrichHistoryMetadata(with: savedMetasToApply)
        }

        let remainingEntries = continueWatchingEntries
        var requestsToFetchByKey: [String: MetaRequest] = [:]
        var orderedTargetKeys: [String] = []
        var newlyAttemptedKeys: [String] = []
        for entry in remainingEntries where entry.needsContinueWatchingMetadataHydration {
            guard !attemptedContinueWatchingHydrationKeys.contains(entry.id) else { continue }
            let mediaKey = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
            if requestsToFetchByKey[mediaKey] == nil {
                guard orderedTargetKeys.count < Self.maxInitialContinueWatchingHydration else {
                    break
                }
                let request = metaRequest(for: entry.meta)
                guard AddonClient.canLookupMeta(addons: addons, request: request) else {
                    continue
                }
                orderedTargetKeys.append(mediaKey)
                requestsToFetchByKey[mediaKey] = request
            }
            newlyAttemptedKeys.append(entry.id)
        }

        guard !orderedTargetKeys.isEmpty else { return }
        for key in newlyAttemptedKeys {
            attemptedContinueWatchingHydrationKeys.insert(key)
        }

        let addonsSnapshot = addons
        let client = addonClient
        let targets = orderedTargetKeys.compactMap { requestsToFetchByKey[$0] }
        let fetchedMetas = await targets.concurrentCompactMap(
            maxConcurrency: Self.maxContinueWatchingHydrationConcurrency
        ) { request -> MediaMeta? in
            try? await client.fetchMetaFromAddons(
                addons: addonsSnapshot,
                request: request
            )
        }

        if !fetchedMetas.isEmpty {
            enrichHistoryMetadata(with: fetchedMetas)
        }
    }

    public func enrichHistoryMetadata(with fullMeta: MediaMeta) {
        enrichHistoryMetadata(with: [fullMeta])
    }

    public func enrichHistoryMetadata(with fullMetas: [MediaMeta]) {
        guard !fullMetas.isEmpty, !history.isEmpty else { return }
        let byKey = Dictionary(
            fullMetas.map { (Self.libraryKey(kind: $0.kind, id: $0.id), $0) },
            uniquingKeysWith: { _, latest in latest }
        )

        var updatedHistory = history
        var didChange = false

        for index in updatedHistory.indices {
            var entry = updatedHistory[index]
            let key = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
            guard let fullMeta = byKey[key] else { continue }

            let mergedMeta = Self.preservingArtwork(fullMeta.slimSummary(), fallback: entry.meta)
            if mergedMeta != entry.meta {
                entry.meta = mergedMeta
                didChange = true
            }

            let parsed = Self.parseSeasonEpisode(from: entry.videoId, metaId: entry.meta.id)
            let targetSeason = entry.season ?? parsed?.season
            let targetEpisode = entry.episode ?? parsed?.episode

            let matchedVideo = fullMeta.videos.first(where: { $0.id == entry.videoId })
                ?? (targetSeason != nil && targetEpisode != nil
                    ? fullMeta.videos.first(where: { $0.season == targetSeason && $0.episode == targetEpisode })
                    : nil)

            if let matchedVideo {
                if let thumb = matchedVideo.thumbnail, entry.episodeThumbnail != thumb {
                    entry.episodeThumbnail = thumb
                    didChange = true
                }
                let trimmedMatchedTitle = matchedVideo.title.trimmingCharacters(in: .whitespacesAndNewlines)
                let currentTitleEmpty = entry.episodeTitle?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true
                if currentTitleEmpty && !trimmedMatchedTitle.isEmpty {
                    entry.episodeTitle = trimmedMatchedTitle
                    didChange = true
                }
                if entry.season == nil && matchedVideo.season > 0 {
                    entry.season = matchedVideo.season
                    didChange = true
                }
                if entry.episode == nil && matchedVideo.episode > 0 {
                    entry.episode = matchedVideo.episode
                    didChange = true
                }
                if entry.episodeRuntime == nil, let runtime = matchedVideo.runtime {
                    entry.episodeRuntime = runtime
                    didChange = true
                }
            }

            updatedHistory[index] = entry
        }

        if didChange {
            history = updatedHistory
            scheduleSave()
        }
    }

    public func fetchStreams(kind: String, videoId: String, refresh: Bool = false) async throws -> [StreamSource] {
        let generation = detailGeneration
        let supportingAddons = addons.enumerated().filter { _, addon in
            addon.supports(resource: "stream", kind: kind, id: videoId)
        }
        guard !supportingAddons.isEmpty else {
            return []
        }

        let client = addonClient
        var batches: [(index: Int, streams: [StreamSource])] = []
        var firstError: (any Error)?

        await withTaskGroup(of: (Int, Result<[StreamSource], any Error>).self) { group in
            for (index, addon) in supportingAddons {
                group.addTask {
                    do {
                        let streams = try await client.fetchStreams(
                            addon: addon,
                            kind: kind,
                            videoId: videoId,
                            bypassCache: refresh
                        )
                        return (index, .success(streams))
                    } catch {
                        return (index, .failure(error))
                    }
                }
            }

            for await (index, outcome) in group {
                switch outcome {
                case .success(let streams):
                    batches.append((index, streams))
                case .failure(let error):
                    if firstError == nil {
                        firstError = error
                    }
                }
            }
        }

        guard generation == detailGeneration, !Task.isCancelled else { throw CancellationError() }
        batches.sort { $0.index < $1.index }
        let combined = batches.flatMap(\.streams)
        if combined.isEmpty, let firstError {
            throw firstError
        }
        return combined
    }

    public func fetchSubtitles(kind: String, videoId: String) async -> [SubtitleTrack] {
        let supportingAddons = addons.enumerated().filter { _, addon in
            addon.supports(resource: "subtitles", kind: kind, id: videoId)
        }
        guard !supportingAddons.isEmpty else { return [] }

        let client = addonClient
        var batches: [(index: Int, subs: [SubtitleTrack])] = []
        await withTaskGroup(of: (Int, [SubtitleTrack]).self) { group in
            for (index, addon) in supportingAddons {
                group.addTask {
                    let subs = (try? await client.fetchSubtitles(addon: addon, kind: kind, videoId: videoId)) ?? []
                    return (index, subs)
                }
            }
            for await (index, subs) in group {
                batches.append((index, subs))
            }
        }
        batches.sort { $0.index < $1.index }
        var seen = Set<String>()
        var result: [SubtitleTrack] = []
        for sub in batches.flatMap(\.subs) {
            if seen.insert(sub.url.absoluteString).inserted {
                result.append(sub)
            }
        }
        return result
    }

    public func isCoreAddon(_ addon: Addon) -> Bool {
        addon.manifestId.caseInsensitiveCompare(Self.coreCinemetaManifestId) == .orderedSame
            || addon.url.absoluteString.caseInsensitiveCompare(AddonClient.defaultCinemetaManifestURL) == .orderedSame
    }

    public func fetchAddonDirectory(official: Bool) async throws -> [AddonListing] {
        try await addonClient.fetchAddonDirectory(official: official)
    }

    public func refreshAddon(id: String) async throws {
        guard let index = addons.firstIndex(where: { $0.id == id || $0.manifestId == id }) else {
            throw AppStoreProfileError.addonNotFound
        }
        let target = addons[index]
        let refreshed = try await addonClient.installAddon(from: target.url.absoluteString)
        if let currentIndex = addons.firstIndex(where: { $0.url == target.url }) {
            addons[currentIndex] = refreshed
        } else {
            addons.append(refreshed)
        }
        addonStatusMessage = "Refreshed \(refreshed.name)."
        addonErrorMessage = nil
        await addonClient.resetAddonState(addonURL: target.url)
        resetMetadataHydrationAttempts()
        saveProfile()
        await refreshBoard()
    }

    public func installAddon(from rawInput: String) async {
        isInstallingAddon = true
        addonStatusMessage = nil
        addonErrorMessage = nil
        defer { isInstallingAddon = false }

        do {
            let addon = try await addonClient.installAddon(from: rawInput)
            if let existingIndex = addons.firstIndex(where: { $0.url == addon.url }) {
                addons[existingIndex] = addon
                addonStatusMessage = "Updated \(addon.name)."
            } else {
                addons.append(addon)
                addonStatusMessage = "Installed \(addon.name)."
            }
            await addonClient.resetAddonState(addonURL: addon.url)
            resetMetadataHydrationAttempts()
            saveProfile()
            await refreshBoard()
        } catch {
            addonErrorMessage = error.localizedDescription
        }
    }

    public func removeAddon(_ addon: Addon) {
        guard !isCoreAddon(addon) else { return }
        addons.removeAll { $0.id == addon.id }
        resetMetadataHydrationAttempts()
        saveProfile()
        let client = addonClient
        let removedURL = addon.url
        Task { [weak self] in
            await client.resetAddonState(addonURL: removedURL)
            await self?.refreshBoard()
        }
    }

    public func refreshCalendar() async {
        guard !calendarLoading else { return }
        calendarLoading = true
        calendarError = nil
        defer { calendarLoading = false }

        let report = await CalendarEngine.fetchLibrarySeriesMetas(
            library: calendarSeries(),
            addons: addons,
            client: addonClient,
            forceRefresh: true
        )

        var didUpdateSaved = false
        for item in report.updated {
            guard !item.videos.isEmpty else { continue }
            let key = WatchlistConstants.savedMetaKey(kind: item.kind, id: item.id)
            calendarEpisodeCache[key] = item.videos
            if let current = savedMetas[key], current.videos != item.videos {
                savedMetas[key] = Self.replacingVideos(on: current, with: item.videos)
                didUpdateSaved = true
            }
        }

        if didUpdateSaved {
            scheduleSave()
        }

        if report.attempted > 0 && report.updated.isEmpty && report.failed == report.attempted {
            calendarError = "Could not refresh episode schedules from installed add-ons."
        }
        calendarLastUpdated = Date()
        await evaluateEpisodeNotifications()
    }

    public func enrichDetails(
        for meta: MediaMeta,
        includeCertification: Bool = true
    ) async -> DetailsEnrichment {
        await detailService.enrich(
            meta: meta,
            includeCertification: includeCertification
        )
    }

    public func episodeNotificationsEnabled(for meta: MediaMeta) -> Bool {
        let key = EpisodeNotificationEngine.libraryKey(kind: meta.kind, id: meta.id)
        return episodeNotifications.contains(key)
    }

    @discardableResult
    public func toggleEpisodeNotifications(for meta: MediaMeta) async -> Bool {
        let key = EpisodeNotificationEngine.libraryKey(kind: meta.kind, id: meta.id)
        if episodeNotifications.contains(key) {
            episodeNotifications.remove(key)
            pruneSavedMetaIfOrphaned(kind: meta.kind, id: meta.id)
            scheduleSave()
            await evaluateEpisodeNotifications()
            return false
        }
        episodeNotifications.insert(key)
        var addedToFollowing = false
        if !isFollowing(kind: meta.kind, id: meta.id) {
            addedToFollowing = addToList(WatchlistConstants.followingId, meta: meta, sync: false)
        } else {
            upsertSavedMeta(meta)
        }
        scheduleSave()
        if addedToFollowing {
            requestListSync()
        }
        #if canImport(UserNotifications)
        _ = await EpisodeNotificationScheduler.shared.requestAuthorizationIfNeeded()
        #endif
        await evaluateEpisodeNotifications()
        return true
    }

    public func evaluateEpisodeNotifications() async {
        let today = CalendarYMD.today()
        var candidates = calendarSeries()
        for key in episodeNotifications {
            let meta: MediaMeta?
            if let parsed = Self.splitNotificationKey(key) {
                meta = savedMeta(kind: parsed.kind, id: parsed.id)
            } else {
                meta = nil
            }
            if let meta,
               !candidates.contains(where: { $0.kind == meta.kind && $0.id == meta.id })
            {
                candidates.append(meta)
            }
        }
        let alerts = EpisodeNotificationEngine.collectNewEpisodeAlerts(
            library: candidates,
            history: history,
            subscribedKeys: episodeNotifications,
            alreadyNotifiedVideoIds: notifiedEpisodes,
            today: today,
            windowDays: 7
        )
        let upcoming = EpisodeNotificationEngine.collectUpcomingEpisodeAlerts(
            library: candidates,
            history: history,
            subscribedKeys: episodeNotifications,
            today: today,
            windowDays: 14
        )
        #if canImport(UserNotifications)
        if !alerts.isEmpty {
            let delivered = await EpisodeNotificationScheduler.shared.deliverNewAlerts(alerts)
            if !delivered.isEmpty {
                for videoId in delivered {
                    notifiedEpisodes.insert(videoId)
                }
                scheduleSave()
            }
        }
        if episodeNotifications.isEmpty {
            await EpisodeNotificationScheduler.shared.removeAllPendingEpisodeNotifications()
        } else {
            await EpisodeNotificationScheduler.shared.syncUpcomingNotifications(for: upcoming)
        }
        #else
        _ = alerts
        _ = upcoming
        #endif
    }

    public func releaseNotificationsEnabled(for meta: MediaMeta) -> Bool {
        let key = DigitalReleaseNotificationEngine.libraryKey(kind: meta.kind, id: meta.id)
        let legacyColonKey = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        return releaseNotifications.contains(key) || releaseNotifications.contains(legacyColonKey)
    }

    public func releaseNotificationDelivered(for meta: MediaMeta) -> Bool {
        let key = DigitalReleaseNotificationEngine.libraryKey(kind: meta.kind, id: meta.id)
        let legacyColonKey = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        return notifiedReleases.contains(key) || notifiedReleases.contains(legacyColonKey)
    }

    public func releaseNotificationMetas() -> [MediaMeta] {
        Self.releaseNotificationMetas(
            releaseNotifications: releaseNotifications,
            savedMetas: savedMetas,
            legacyLibrary: library,
            history: history
        )
    }

    public func pendingReleaseTargets(
        onlyKey: String? = nil
    ) -> [DigitalReleaseNotificationEngine.ReleaseTarget] {
        DigitalReleaseNotificationEngine.collectPendingTargets(
            library: releaseNotificationMetas(),
            history: history,
            subscribedKeys: releaseNotifications,
            alreadyNotifiedKeys: notifiedReleases,
            onlyKey: onlyKey
        )
    }

    @discardableResult
    public func toggleReleaseNotifications(for meta: MediaMeta, nowMs: Int64? = nil) async -> Bool {
        guard !meta.kind.isEmpty, meta.kind != "local", !meta.id.isEmpty else {
            return false
        }
        let key = DigitalReleaseNotificationEngine.libraryKey(kind: meta.kind, id: meta.id)
        let legacyColonKey = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        let ts = Self.resolvedTimestampMs(nowMs)
        let prevUpdated = releaseNotificationStates[key]?.updatedAtMs ?? 0
        let updatedTs = max(ts, prevUpdated &+ 1)

        if releaseNotifications.contains(key) || releaseNotifications.contains(legacyColonKey) {
            releaseNotifications.remove(key)
            releaseNotifications.remove(legacyColonKey)
            notifiedReleases.remove(key)
            notifiedReleases.remove(legacyColonKey)
            releaseNotificationStates[key] = ReleaseNotificationState(
                kind: meta.kind,
                metaId: meta.id,
                updatedAtMs: updatedTs,
                removed: true
            )
            syncDirty.markReleaseNotification(key: key)
            pruneSavedMetaIfOrphaned(kind: meta.kind, id: meta.id)
            scheduleSave()
            requestReleaseNotificationSync(includeLists: false)
            updateReleaseBackgroundRefreshSchedule()
            return false
        }

        releaseNotifications.remove(legacyColonKey)
        releaseNotifications.insert(key)
        notifiedReleases.remove(key)
        notifiedReleases.remove(legacyColonKey)
        releaseNotificationStates[key] = ReleaseNotificationState(
            kind: meta.kind,
            metaId: meta.id,
            updatedAtMs: updatedTs,
            removed: false
        )
        syncDirty.markReleaseNotification(key: key)
        var addedToWatchLater = false
        if !isInWatchLater(kind: meta.kind, id: meta.id) {
            addedToWatchLater = addToList(WatchlistConstants.watchLaterId, meta: meta, nowMs: nowMs, sync: false)
        } else {
            upsertSavedMeta(meta)
        }
        scheduleSave()
        requestReleaseNotificationSync(includeLists: addedToWatchLater)
        #if canImport(UserNotifications)
        _ = await DigitalReleaseNotificationScheduler.shared.requestAuthorizationIfNeeded()
        #endif
        await evaluateReleaseNotifications(onlyKey: key, force: true)
        updateReleaseBackgroundRefreshSchedule()
        return true
    }

    public func evaluateReleaseNotifications(onlyKey: String? = nil, force: Bool = false) async {
        let isFullSweep = onlyKey == nil
        if isFullSweep {
            if isCheckingReleaseNotifications {
                return
            }
            if !force,
               let lastCheck = lastReleaseCheckAt,
               Date().timeIntervalSince(lastCheck) < Self.releaseCheckCooldownSeconds
            {
                return
            }
        }

        let targets = pendingReleaseTargets(onlyKey: onlyKey)
        guard !targets.isEmpty else {
            if isFullSweep {
                lastReleaseCheckAt = Date()
            }
            updateReleaseBackgroundRefreshSchedule()
            return
        }

        let capturedProfileId = activeProfileId
        let capturedGeneration = releaseCheckGeneration
        let addonsSnapshot = addons
        let client = addonClient

        if isFullSweep {
            isCheckingReleaseNotifications = true
        }
        defer {
            if isFullSweep && releaseCheckGeneration == capturedGeneration {
                isCheckingReleaseNotifications = false
            }
        }

        let available = await DigitalReleaseNotificationEngine.probeTargets(
            targets,
            addons: addonsSnapshot,
            client: client
        )

        guard activeProfileId == capturedProfileId,
              releaseCheckGeneration == capturedGeneration
        else {
            return
        }

        if isFullSweep {
            lastReleaseCheckAt = Date()
        }

        let deliverable = available.filter {
            releaseNotifications.contains($0.key) && !notifiedReleases.contains($0.key)
        }

        #if canImport(UserNotifications)
        if !deliverable.isEmpty {
            let deliveredKeys = await DigitalReleaseNotificationScheduler.shared.deliverAlerts(deliverable)
            guard activeProfileId == capturedProfileId,
                  releaseCheckGeneration == capturedGeneration
            else {
                return
            }
            if !deliveredKeys.isEmpty {
                for key in deliveredKeys {
                    notifiedReleases.insert(key)
                }
                scheduleSave()
            }
        }
        #else
        _ = deliverable
        #endif

        updateReleaseBackgroundRefreshSchedule()
    }

    private func updateReleaseBackgroundRefreshSchedule() {
        #if canImport(BackgroundTasks)
        DigitalReleaseBackgroundRefresh.scheduleIfNeeded(
            hasPendingTargets: !pendingReleaseTargets().isEmpty
        )
        #endif
    }

    nonisolated public static func runBackgroundReleaseCheck() async {
        await runBackgroundReleaseCheck(profileURL: nil, client: AddonClient())
    }

    nonisolated internal static func runBackgroundReleaseCheck(
        profileURL: URL?,
        client: AddonClient
    ) async {
        let resolvedURL = profileURL ?? makeProfileURL()
        let initialStore: MultiProfileStoreData? = await withCheckedContinuation { continuation in
            Self.profileWriter.async {
                let data = try? Data(contentsOf: resolvedURL)
                let decoded = data.flatMap { Self.decodeMultiProfileStore(from: $0) }
                continuation.resume(returning: decoded)
            }
        }

        guard let storeData = initialStore,
              let activeProfile = storeData.profiles.first(where: { $0.id == storeData.activeProfileId })
                  ?? storeData.profiles.first
        else {
            #if canImport(BackgroundTasks)
            DigitalReleaseBackgroundRefresh.scheduleIfNeeded(hasPendingTargets: false)
            #endif
            return
        }

        let activeData = activeProfile.data
        let releaseMetas = Self.releaseNotificationMetas(
            releaseNotifications: activeData.releaseNotifications,
            savedMetas: activeData.savedMetas,
            legacyLibrary: activeData.library,
            history: activeData.history
        )
        let targets = DigitalReleaseNotificationEngine.collectPendingTargets(
            library: releaseMetas,
            history: activeData.history,
            subscribedKeys: activeData.releaseNotifications,
            alreadyNotifiedKeys: activeData.notifiedReleases
        )
        guard !targets.isEmpty else {
            #if canImport(BackgroundTasks)
            DigitalReleaseBackgroundRefresh.scheduleIfNeeded(hasPendingTargets: false)
            #endif
            return
        }

        let available = await DigitalReleaseNotificationEngine.probeTargets(
            targets,
            addons: activeData.addons,
            client: client
        )

        var deliveredKeys: [String] = []
        #if canImport(UserNotifications)
        if !available.isEmpty {
            deliveredKeys = await DigitalReleaseNotificationScheduler.shared.deliverAlerts(available)
        }
        #else
        _ = available
        #endif

        let hasRemainingPending: Bool
        if !deliveredKeys.isEmpty {
            let activeProfileId = activeProfile.id
            let deliveredSet = Set(deliveredKeys)
            hasRemainingPending = await withCheckedContinuation { continuation in
                Self.profileWriter.async {
                    let latestData = try? Data(contentsOf: resolvedURL)
                    var updatedStore = latestData.flatMap { Self.decodeMultiProfileStore(from: $0) } ?? storeData
                    if let index = updatedStore.profiles.firstIndex(where: { $0.id == activeProfileId }) {
                        for key in deliveredSet where updatedStore.profiles[index].data.releaseNotifications.contains(key) {
                            updatedStore.profiles[index].data.notifiedReleases.insert(key)
                        }
                        Self.writeProfile(updatedStore, to: resolvedURL)
                        let refreshed = updatedStore.profiles[index].data
                        let refreshedMetas = Self.releaseNotificationMetas(
                            releaseNotifications: refreshed.releaseNotifications,
                            savedMetas: refreshed.savedMetas,
                            legacyLibrary: refreshed.library,
                            history: refreshed.history
                        )
                        let remaining = DigitalReleaseNotificationEngine.collectPendingTargets(
                            library: refreshedMetas,
                            history: refreshed.history,
                            subscribedKeys: refreshed.releaseNotifications,
                            alreadyNotifiedKeys: refreshed.notifiedReleases
                        )
                        continuation.resume(returning: !remaining.isEmpty)
                    } else {
                        continuation.resume(returning: false)
                    }
                }
            }
        } else {
            hasRemainingPending = !targets.isEmpty
        }

        #if canImport(BackgroundTasks)
        DigitalReleaseBackgroundRefresh.scheduleIfNeeded(hasPendingTargets: hasRemainingPending)
        #endif
    }

    @discardableResult
    public func startOfflinePlayback(for item: DownloadItem) -> Bool {
        guard let baseStream = item.localStreamSource(in: downloadManager.downloadsDirectory) else {
            return false
        }
        let localSubs = downloadManager.localSubtitleURLs(metaId: item.metaId, videoId: item.videoId)
            .map { url in
                SubtitleTrack(
                    lang: "local",
                    url: url
                )
            }
        let stream = StreamSource(
            id: baseStream.id,
            addonName: baseStream.addonName,
            bingeGroup: baseStream.bingeGroup,
            name: baseStream.name,
            description: baseStream.description,
            label: baseStream.label,
            url: baseStream.url,
            headers: baseStream.headers,
            subtitles: localSubs
        )
        let meta = savedMeta(kind: item.metaKind, id: item.metaId) ?? item.asMediaMeta()
        let episode = item.asEpisode()
        startPlayback(meta: meta, episode: episode, stream: stream)
        return true
    }

    public func monthCalendarEpisodes(year: Int, month: Int) -> [Int: [CalendarEpisode]] {
        let key = MonthCalendarCacheKey(revision: dataRevision, year: year, month: month)
        if let cached = cachedMonthCalendar, cached.key == key {
            return cached.value
        }
        calendarBuildCountForTesting += 1
        let computed = CalendarEngine.collectMonthEpisodes(
            library: calendarSeries(),
            history: history,
            year: year,
            month: month
        )
        cachedMonthCalendar = (key, computed)
        return computed
    }

    public func upcomingAndRecentCalendarEpisodes(
        windowDays: Int = 14,
        today: CalendarYMD = .today()
    ) -> (upcoming: [CalendarEpisode], recent: [CalendarEpisode]) {
        let key = UpcomingRecentCalendarCacheKey(
            revision: dataRevision,
            windowDays: windowDays,
            today: today
        )
        if let cached = cachedUpcomingRecentCalendar, cached.key == key {
            return cached.value
        }
        calendarBuildCountForTesting += 1
        let computed = CalendarEngine.collectUpcomingAndRecent(
            library: calendarSeries(),
            history: history,
            today: today,
            windowDays: windowDays
        )
        cachedUpcomingRecentCalendar = (key, computed)
        return computed
    }

    public func isActiveListId(_ listId: String) -> Bool {
        Self.isActiveListId(listId, customLists: customLists)
    }

    public func isInList(_ listId: String, kind: String, id: String) -> Bool {
        guard isActiveListId(listId) else { return false }
        let key = WatchlistConstants.listItemKey(listId: listId, kind: kind, id: id)
        return listItems[key]?.removed == false
    }

    public func isInList(_ listId: String, meta: MediaMeta) -> Bool {
        isInList(listId, kind: meta.kind, id: meta.id)
    }

    public func isInWatchLater(kind: String, id: String) -> Bool {
        isInList(WatchlistConstants.watchLaterId, kind: kind, id: id)
    }

    public func isInWatchLater(_ meta: MediaMeta) -> Bool {
        isInWatchLater(kind: meta.kind, id: meta.id)
    }

    public func isFollowing(kind: String, id: String) -> Bool {
        isInList(WatchlistConstants.followingId, kind: kind, id: id)
    }

    public func isFollowing(_ meta: MediaMeta) -> Bool {
        isFollowing(kind: meta.kind, id: meta.id)
    }

    public func isInFavorites(kind: String, id: String) -> Bool {
        isInList(WatchlistConstants.favoritesId, kind: kind, id: id)
    }

    public func isInFavorites(_ meta: MediaMeta) -> Bool {
        isInFavorites(kind: meta.kind, id: meta.id)
    }

    public func listsContaining(kind: String, id: String) -> [String] {
        var result: [String] = []
        for builtin in [WatchlistConstants.watchLaterId, WatchlistConstants.followingId, WatchlistConstants.favoritesId] {
            if isInList(builtin, kind: kind, id: id) {
                result.append(builtin)
            }
        }
        for custom in activeCustomLists where isInList(custom.id, kind: kind, id: id) {
            result.append(custom.id)
        }
        return result
    }

    public func listsContaining(_ meta: MediaMeta) -> [String] {
        listsContaining(kind: meta.kind, id: meta.id)
    }

    public var activeCustomLists: [CustomList] {
        customLists
            .filter { !$0.removed }
            .sorted { lhs, rhs in
                if lhs.position != rhs.position {
                    return lhs.position < rhs.position
                }
                let nameOrder = lhs.name.localizedCaseInsensitiveCompare(rhs.name)
                if nameOrder != .orderedSame {
                    return nameOrder == .orderedAscending
                }
                return lhs.id < rhs.id
            }
    }

    public func customList(byId id: String) -> CustomList? {
        customLists.first { $0.id == id && !$0.removed }
    }

    public func savedMeta(kind: String, id: String) -> MediaMeta? {
        savedMetas[WatchlistConstants.savedMetaKey(kind: kind, id: id)]
    }

    public var allSavedMetas: [MediaMeta] {
        Array(savedMetas.values) + localFiles
    }

    public func upsertSavedMeta(_ meta: MediaMeta) {
        Self.upsertMetaIntoMap(&savedMetas, meta: meta)
    }

    public func enrichStoredMeta(with fresh: MediaMeta) {
        recordSeriesVideos(for: fresh, preferIncoming: true)
        let key = WatchlistConstants.savedMetaKey(kind: fresh.kind, id: fresh.id)
        var didChange = false
        if let existing = savedMetas[key] {
            let merged = existing.mergedPreservingRicher(with: fresh)
            if merged != existing {
                savedMetas[key] = merged
                didChange = true
            }
        }
        for index in localFiles.indices where localFiles[index].kind == fresh.kind && localFiles[index].id == fresh.id {
            let merged = localFiles[index].mergedPreservingRicher(with: fresh)
            if merged != localFiles[index] {
                localFiles[index] = merged
                didChange = true
            }
        }
        if didChange {
            scheduleSave()
        }
    }

    public func rating(for meta: MediaMeta) -> StarRating? {
        ratings[WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)]?.stars
    }

    public func shouldPromptRating(for meta: MediaMeta, videoId: String, completed: Bool) -> Bool {
        guard completed, meta.canRate, rating(for: meta) == nil else { return false }
        return meta.isCalendarSeries ? meta.videos.last?.id == videoId : meta.kind == "movie"
    }

    public func setRating(_ stars: StarRating?, for meta: MediaMeta) {
        guard meta.canRate, stars != nil || rating(for: meta) != nil else { return }
        let key = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        let previous = ratings[key]?.updatedAtMs ?? 0
        let record = SyncRatingRecord(
            kind: meta.kind, metaId: meta.id,
            title: stars == nil ? "" : meta.name,
            poster: stars == nil ? nil : meta.poster?.absoluteString,
            stars: stars,
            updatedAtMs: max(Self.epochMilliseconds(Date()), previous == .max ? previous : previous + 1)
        )
        ratings[key] = record
        if stars != nil {
            upsertSavedMeta(meta)
        } else {
            pruneSavedMetaIfOrphaned(kind: meta.kind, id: meta.id)
        }
        syncDirty.markRating(key: key)
        scheduleSave()
        pullFirstIfNeeded {
            pushBatchInBackground(ratings: dirtyRatings, ack: SyncPushAck(ratings: ratingAck))
        }
    }

    private var dirtyRatings: [SyncRatingRecord] {
        syncDirty.ratings.keys.compactMap { ratings[$0] }
    }

    private var ratingAck: [(key: String, seq: UInt64)] {
        syncDirty.ratings.map { (key: $0.key, seq: $0.value) }
    }

    public func pruneSavedMetaIfOrphaned(kind: String, id: String) {
        let stillInList = listItems.values.contains { item in
            !item.removed
                && item.kind == kind
                && item.metaId == id
                && isActiveListId(item.listId)
        }
        if stillInList {
            return
        }
        let colonKey = WatchlistConstants.savedMetaKey(kind: kind, id: id)
        let doubleColonKey = Self.libraryKey(kind: kind, id: id)
        if ratings[colonKey]?.stars != nil
            || episodeNotifications.contains(doubleColonKey)
            || episodeNotifications.contains(colonKey)
            || releaseNotifications.contains(doubleColonKey)
            || releaseNotifications.contains(colonKey)
        {
            return
        }
        savedMetas.removeValue(forKey: colonKey)
    }

    public func listMetas(for listId: String) -> [(meta: MediaMeta, addedAtMs: Int64)] {
        guard isActiveListId(listId) else { return [] }
        var items: [(meta: MediaMeta, addedAtMs: Int64)] = []
        for item in listItems.values where !item.removed && item.listId == listId {
            let resolvedMeta: MediaMeta
            if let saved = savedMeta(kind: item.kind, id: item.metaId) {
                resolvedMeta = saved
            } else if let hist = history.first(where: { $0.meta.kind == item.kind && $0.meta.id == item.metaId }) {
                resolvedMeta = hist.meta
            } else {
                resolvedMeta = MediaMeta(id: item.metaId, kind: item.kind, name: item.metaId)
            }
            items.append((meta: resolvedMeta, addedAtMs: item.addedAtMs))
        }
        items.sort { lhs, rhs in
            if lhs.addedAtMs != rhs.addedAtMs {
                return lhs.addedAtMs > rhs.addedAtMs
            }
            if lhs.meta.id != rhs.meta.id {
                return lhs.meta.id < rhs.meta.id
            }
            return lhs.meta.kind < rhs.meta.kind
        }
        return items
    }

    public func listItemCount(for listId: String) -> Int {
        guard isActiveListId(listId) else { return 0 }
        return listItems.values.reduce(into: 0) { count, item in
            if !item.removed && item.listId == listId {
                count += 1
            }
        }
    }

    public var totalSavedTitlesCount: Int {
        Self.countSavedTitles(customLists: customLists, listItems: listItems, localFiles: localFiles)
    }

    public func resolveWatchlistView(_ view: WatchlistViewSelection) -> WatchlistViewSelection {
        switch view {
        case .custom(let id):
            return customList(byId: id) == nil ? .watchLater : view
        case .localFiles:
            return localFiles.isEmpty ? .watchLater : view
        default:
            return view
        }
    }

    @discardableResult
    public func addToList(
        _ listId: String,
        meta: MediaMeta,
        nowMs: Int64? = nil,
        sync: Bool = true
    ) -> Bool {
        guard isActiveListId(listId) else { return false }
        guard !meta.kind.isEmpty, meta.kind != "local", !meta.id.isEmpty else { return false }

        let ts = Self.resolvedTimestampMs(nowMs)
        upsertSavedMeta(meta)
        let key = WatchlistConstants.listItemKey(listId: listId, kind: meta.kind, id: meta.id)
        let prevUpdated: Int64
        if let existing = listItems[key] {
            if !existing.removed {
                return false
            }
            prevUpdated = existing.updatedAtMs
        } else {
            prevUpdated = 0
        }
        let updatedTs = max(ts, prevUpdated &+ 1)
        listItems[key] = ListMembership(
            listId: listId,
            kind: meta.kind,
            metaId: meta.id,
            addedAtMs: ts,
            updatedAtMs: updatedTs,
            removed: false
        )
        syncDirty.markListItem(key: key)
        if listId == WatchlistConstants.followingId {
            calendarLastUpdated = nil
        }
        saveProfile()
        if sync {
            requestListSync()
        }
        return true
    }

    @discardableResult
    public func removeFromList(
        _ listId: String,
        kind: String,
        id: String,
        nowMs: Int64? = nil,
        sync: Bool = true
    ) -> Bool {
        let key = WatchlistConstants.listItemKey(listId: listId, kind: kind, id: id)
        guard var existing = listItems[key], !existing.removed else { return false }
        let ts = Self.resolvedTimestampMs(nowMs)
        existing.removed = true
        existing.updatedAtMs = max(ts, existing.updatedAtMs &+ 1)
        listItems[key] = existing
        syncDirty.markListItem(key: key)
        pruneSavedMetaIfOrphaned(kind: kind, id: id)
        if listId == WatchlistConstants.followingId {
            calendarLastUpdated = nil
        }
        saveProfile()
        if sync {
            requestListSync()
        }
        return true
    }

    @discardableResult
    public func toggleListItem(
        _ listId: String,
        meta: MediaMeta,
        nowMs: Int64? = nil
    ) -> Bool {
        if isInList(listId, kind: meta.kind, id: meta.id) {
            removeFromList(listId, kind: meta.kind, id: meta.id, nowMs: nowMs)
            return false
        }
        return addToList(listId, meta: meta, nowMs: nowMs)
    }

    @discardableResult
    public func toggleWatchLater(_ meta: MediaMeta, nowMs: Int64? = nil) -> Bool {
        toggleListItem(WatchlistConstants.watchLaterId, meta: meta, nowMs: nowMs)
    }

    @discardableResult
    public func toggleFollowing(_ meta: MediaMeta, nowMs: Int64? = nil) -> Bool {
        toggleListItem(WatchlistConstants.followingId, meta: meta, nowMs: nowMs)
    }

    @discardableResult
    public func toggleFavorites(_ meta: MediaMeta, nowMs: Int64? = nil) -> Bool {
        toggleListItem(WatchlistConstants.favoritesId, meta: meta, nowMs: nowMs)
    }

    @discardableResult
    public func createCustomList(
        name: String,
        attachMeta: MediaMeta? = nil,
        nowMs: Int64? = nil
    ) throws -> CustomList {
        let cleanName = try Self.validateCustomListName(name, customLists: customLists, excludeId: nil)
        let ts = Self.resolvedTimestampMs(nowMs)
        var newId = ProfileId.generateRandomHexId(prefix: "list")
        while WatchlistConstants.isBuiltinListId(newId) || customLists.contains(where: { $0.id == newId }) {
            newId = ProfileId.generateRandomHexId(prefix: "list")
        }
        let nextPosition = (customLists.filter { !$0.removed }.map(\.position).max().map { $0 &+ 1 }) ?? 0
        let list = CustomList(
            id: newId,
            name: cleanName,
            position: nextPosition,
            updatedAtMs: ts,
            removed: false
        )
        customLists.append(list)
        syncDirty.markList(id: list.id)
        if let attachMeta {
            _ = addToList(list.id, meta: attachMeta, nowMs: ts, sync: false)
        }
        saveProfile()
        requestListSync()
        return list
    }

    public func renameCustomList(
        id: String,
        newName: String,
        nowMs: Int64? = nil
    ) throws {
        guard !WatchlistConstants.isBuiltinListId(id) else {
            throw CustomListError.builtinCannotBeRenamed
        }
        let cleanName = try Self.validateCustomListName(newName, customLists: customLists, excludeId: id)
        guard let index = customLists.firstIndex(where: { $0.id == id && !$0.removed }) else {
            throw CustomListError.listNotFound
        }
        let ts = Self.resolvedTimestampMs(nowMs)
        customLists[index].name = cleanName
        customLists[index].updatedAtMs = max(ts, customLists[index].updatedAtMs &+ 1)
        syncDirty.markList(id: id)
        saveProfile()
        requestListSync()
    }

    @discardableResult
    public func deleteCustomList(
        id: String,
        nowMs: Int64? = nil
    ) -> Bool {
        guard !WatchlistConstants.isBuiltinListId(id) else { return false }
        guard let index = customLists.firstIndex(where: { $0.id == id && !$0.removed }) else {
            return false
        }
        let ts = Self.resolvedTimestampMs(nowMs)
        customLists[index].removed = true
        customLists[index].updatedAtMs = max(ts, customLists[index].updatedAtMs &+ 1)
        syncDirty.markList(id: id)

        var affected: [(kind: String, id: String)] = []
        for (key, var item) in listItems where item.listId == id && !item.removed {
            item.removed = true
            item.updatedAtMs = max(ts, item.updatedAtMs &+ 1)
            listItems[key] = item
            syncDirty.markListItem(key: key)
            affected.append((kind: item.kind, id: item.metaId))
        }
        for pair in affected {
            pruneSavedMetaIfOrphaned(kind: pair.kind, id: pair.id)
        }
        saveProfile()
        requestListSync()
        return true
    }

    @discardableResult
    public func removeLocalFile(kind: String, id: String) -> Bool {
        let before = localFiles.count
        localFiles.removeAll { $0.kind == kind && $0.id == id }
        let removed = localFiles.count < before
        if removed {
            saveProfile()
        }
        return removed
    }

    @discardableResult
    public func applyWatchLaterAutoTransition(
        meta: MediaMeta,
        startedOrWatched: Bool,
        watched: Bool,
        nowMs: Int64? = nil
    ) -> WatchLaterTransition {
        guard isInWatchLater(kind: meta.kind, id: meta.id) else {
            return .none
        }
        let ts = Self.resolvedTimestampMs(nowMs)
        if meta.isCalendarSeries && startedOrWatched {
            _ = addToList(WatchlistConstants.followingId, meta: meta, nowMs: ts, sync: false)
            _ = removeFromList(WatchlistConstants.watchLaterId, kind: meta.kind, id: meta.id, nowMs: ts, sync: false)
            calendarLastUpdated = nil
            return .movedSeriesToFollowing
        }
        if !meta.isCalendarSeries && watched {
            _ = removeFromList(WatchlistConstants.watchLaterId, kind: meta.kind, id: meta.id, nowMs: ts, sync: false)
            return .removedCompletedMovie
        }
        return .none
    }

    public func calendarSeries() -> [MediaMeta] {
        var order: [String] = []
        var best: [String: (meta: MediaMeta, fromSaved: Bool)] = [:]

        func consider(_ rawMeta: MediaMeta, fromSaved: Bool) {
            guard rawMeta.isCalendarSeries else { return }
            let key = WatchlistConstants.savedMetaKey(kind: rawMeta.kind, id: rawMeta.id)
            var candidate = rawMeta
            if candidate.videos.isEmpty, let cachedVideos = calendarEpisodeCache[key], !cachedVideos.isEmpty {
                candidate = Self.replacingVideos(on: candidate, with: cachedVideos)
            }
            if let existing = best[key] {
                let isBetter = candidate.videos.count > existing.meta.videos.count
                    || (candidate.videos.count == existing.meta.videos.count && fromSaved && !existing.fromSaved)
                if isBetter {
                    best[key] = (meta: candidate, fromSaved: fromSaved)
                }
            } else {
                order.append(key)
                best[key] = (meta: candidate, fromSaved: fromSaved)
            }
        }

        for (meta, _) in listMetas(for: WatchlistConstants.followingId) {
            consider(meta, fromSaved: true)
        }
        for entry in history where !entry.watched && entry.meta.isCalendarSeries {
            consider(entry.meta, fromSaved: false)
            if let saved = savedMeta(kind: entry.meta.kind, id: entry.meta.id) {
                consider(saved, fromSaved: true)
            }
        }

        return order.compactMap { best[$0]?.meta }
    }

    @discardableResult
    public func migrateLegacyLibraryToLists(nowMs: Int64 = 0) -> Bool {
        var snapshot = currentProfileData()
        let migrated = Self.migrateLegacyLibraryFields(&snapshot, nowMs: nowMs)
        if migrated {
            library = snapshot.library
            libraryUpdatedAtMs = snapshot.libraryUpdatedAtMs
            libraryRemovedAtMs = snapshot.libraryRemovedAtMs
            customLists = snapshot.customLists
            listItems = snapshot.listItems
            savedMetas = snapshot.savedMetas
            localFiles = snapshot.localFiles
            libraryMigratedV2 = snapshot.libraryMigratedV2
            saveProfile()
        }
        return migrated
    }

    public func watchedMetas(on today: CalendarYMD = .today()) -> [MediaMeta] {
        ensureHistoryIndex()

        struct Candidate {
            var bestMeta: MediaMeta
            var fallbackName: String?
            var fallbackPoster: URL?
            var fallbackBackground: URL?
            var hasWatched: Bool
            var hasInProgress: Bool
            var lastWatchedAtMs: Int64
            var firstWatchedIdx: Int
        }

        func nonBlank(_ raw: String?) -> String? {
            guard let raw, !raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                return nil
            }
            return raw
        }

        func nonBlankURL(_ url: URL?) -> URL? {
            guard let url, !url.absoluteString.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                return nil
            }
            return url
        }

        var byTitle: [String: Candidate] = [:]
        for (idx, entry) in history.enumerated() {
            let key = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
            var cand: Candidate
            if let existing = byTitle[key] {
                cand = existing
            } else {
                let saved = savedMeta(kind: entry.meta.kind, id: entry.meta.id)
                let initialMeta = saved ?? entry.meta
                cand = Candidate(
                    bestMeta: initialMeta,
                    fallbackName: nonBlank(saved?.name) ?? nonBlank(entry.meta.name),
                    fallbackPoster: nonBlankURL(saved?.poster) ?? nonBlankURL(entry.meta.poster),
                    fallbackBackground: nonBlankURL(saved?.background) ?? nonBlankURL(entry.meta.background),
                    hasWatched: false,
                    hasInProgress: false,
                    lastWatchedAtMs: Int64.min,
                    firstWatchedIdx: Int.max
                )
            }

            if entry.meta.videos.count > cand.bestMeta.videos.count {
                cand.bestMeta = entry.meta
            }
            if cand.fallbackName == nil {
                cand.fallbackName = nonBlank(entry.meta.name)
            }
            if cand.fallbackPoster == nil {
                cand.fallbackPoster = nonBlankURL(entry.meta.poster)
            }
            if cand.fallbackBackground == nil {
                cand.fallbackBackground = nonBlankURL(entry.meta.background)
            }
            if !entry.watched && (entry.positionSeconds > 0 || entry.durationSeconds > 0) {
                cand.hasInProgress = true
            }
            if entry.watched {
                cand.hasWatched = true
                let tsMs = Self.epochMilliseconds(entry.updatedAt)
                if tsMs > cand.lastWatchedAtMs {
                    cand.lastWatchedAtMs = tsMs
                }
                if idx < cand.firstWatchedIdx {
                    cand.firstWatchedIdx = idx
                }
            }
            byTitle[key] = cand
        }

        var watched: [(lastWatchedAtMs: Int64, firstWatchedIdx: Int, meta: MediaMeta)] = []
        watched.reserveCapacity(byTitle.count)

        for cand in byTitle.values {
            guard cand.hasWatched, !cand.hasInProgress else { continue }
            let richest = richestVideos(
                forKind: cand.bestMeta.kind,
                id: cand.bestMeta.id,
                base: cand.bestMeta.videos
            )
            let metaWithVideos = richest.count > cand.bestMeta.videos.count
                ? Self.replacingVideos(on: cand.bestMeta, with: richest)
                : cand.bestMeta
            guard isMediaWatched(metaWithVideos, on: today) else { continue }

            let resolvedName = nonBlank(metaWithVideos.name) ?? cand.fallbackName ?? metaWithVideos.name
            let resolvedPoster = nonBlankURL(metaWithVideos.poster) ?? cand.fallbackPoster
            let resolvedBackground = nonBlankURL(metaWithVideos.background) ?? cand.fallbackBackground

            let finalMeta: MediaMeta
            if resolvedName != metaWithVideos.name
                || resolvedPoster != metaWithVideos.poster
                || resolvedBackground != metaWithVideos.background
            {
                finalMeta = Self.replacingDisplayMetadata(
                    on: metaWithVideos,
                    name: resolvedName,
                    poster: resolvedPoster,
                    background: resolvedBackground
                )
            } else {
                finalMeta = metaWithVideos
            }

            watched.append((cand.lastWatchedAtMs, cand.firstWatchedIdx, finalMeta))
        }

        watched.sort { lhs, rhs in
            if lhs.lastWatchedAtMs != rhs.lastWatchedAtMs {
                return lhs.lastWatchedAtMs > rhs.lastWatchedAtMs
            }
            if lhs.firstWatchedIdx != rhs.firstWatchedIdx {
                return lhs.firstWatchedIdx < rhs.firstWatchedIdx
            }
            if lhs.meta.kind != rhs.meta.kind {
                return lhs.meta.kind < rhs.meta.kind
            }
            return lhs.meta.id < rhs.meta.id
        }
        return watched.map(\.meta)
    }

    public func sortedListMetas(
        for view: WatchlistViewSelection,
        kindFilter: String?,
        sort: LibrarySort
    ) -> [MediaMeta] {
        let resolvedView = resolveWatchlistView(view)
        let baseEntries: [(meta: MediaMeta, addedAtMs: Int64)]
        switch resolvedView {
        case .watchLater:
            baseEntries = listMetas(for: WatchlistConstants.watchLaterId)
        case .following:
            baseEntries = listMetas(for: WatchlistConstants.followingId)
        case .favorites:
            baseEntries = listMetas(for: WatchlistConstants.favoritesId)
        case .rated:
            baseEntries = ratings.values.compactMap { record in
                guard record.stars != nil else { return nil }
                let meta = savedMetas[record.key] ?? MediaMeta(
                    id: record.metaId, kind: record.kind, name: record.title,
                    poster: record.poster.flatMap(URL.init(string:))
                )
                return (meta, record.updatedAtMs)
            }
        case .watched:
            let watched = watchedMetas()
            baseEntries = watched.enumerated().map { idx, meta in
                (meta: meta, addedAtMs: Int64(watched.count - idx))
            }
        case .custom(let listId):
            baseEntries = listMetas(for: listId)
        case .localFiles:
            baseEntries = localFiles.enumerated().map { idx, meta in
                (meta: meta, addedAtMs: Int64(localFiles.count - idx))
            }
        }

        let effectiveSort = sort.resolved(for: resolvedView)

        let trimmedFilter = kindFilter?.trimmingCharacters(in: .whitespacesAndNewlines)
        var filtered: [(meta: MediaMeta, addedAtMs: Int64)]
        if let trimmedFilter, !trimmedFilter.isEmpty, trimmedFilter.lowercased() != "all" {
            filtered = baseEntries.filter { $0.meta.kind == trimmedFilter }
        } else {
            filtered = baseEntries
        }

        if effectiveSort == .watched {
            filtered = filtered.filter { isMediaWatched($0.meta) }
        } else if effectiveSort == .notWatched {
            filtered = filtered.filter { !isMediaWatched($0.meta) }
        }

        guard filtered.count > 1 else { return filtered.map(\.meta) }

        switch effectiveSort {
        case .highestRated, .lastRated, .lastAdded, .notWatched:
            return filtered.sorted { lhs, rhs in
                if effectiveSort == .highestRated {
                    let left = rating(for: lhs.meta)?.rawValue ?? 0
                    let right = rating(for: rhs.meta)?.rawValue ?? 0
                    if left != right { return left > right }
                }
                if resolvedView == .rated && lhs.addedAtMs == rhs.addedAtMs {
                    return (lhs.meta.id, lhs.meta.kind) < (rhs.meta.id, rhs.meta.kind)
                }
                if lhs.addedAtMs != rhs.addedAtMs {
                    return lhs.addedAtMs > rhs.addedAtMs
                }
                return lhs.meta.name.localizedCaseInsensitiveCompare(rhs.meta.name) == .orderedAscending
            }.map(\.meta)

        case .name, .nameReverse:
            let order: ComparisonResult = effectiveSort == .name ? .orderedAscending : .orderedDescending
            return filtered.map(\.meta).sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == order }

        case .lastWatched, .watched:
            if resolvedView == .watched && effectiveSort == .lastWatched {
                return filtered.map(\.meta)
            }
            var latest: [String: Date] = [:]
            for entry in history {
                let key = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
                latest[key] = max(latest[key] ?? entry.updatedAt, entry.updatedAt)
            }

            return filtered.map { item in
                let key = Self.libraryKey(kind: item.meta.kind, id: item.meta.id)
                return (meta: item.meta, date: latest[key] ?? .distantPast, addedAtMs: item.addedAtMs)
            }.sorted { lhs, rhs in
                if lhs.date != rhs.date { return lhs.date > rhs.date }
                if lhs.addedAtMs != rhs.addedAtMs { return lhs.addedAtMs > rhs.addedAtMs }
                return lhs.meta.name.localizedCaseInsensitiveCompare(rhs.meta.name) == .orderedAscending
            }.map(\.meta)
        }
    }

    private func ensureHistoryIndex() {
        let currentHistory = history
        guard historyIndexDirty else { return }
        historyIndexDirty = false

        var byVideoKey: [String: WatchHistoryEntry] = [:]
        var latestByMediaKey: [String: WatchHistoryEntry] = [:]
        var watchedVideoIdsByMedia: [String: Set<String>] = [:]
        var watchedAnyByMedia = Set<String>()
        var byMetaAndVideo: [String: WatchHistoryEntry] = [:]
        var byMetaSeasonEpisode: [String: WatchHistoryEntry] = [:]
        var latestUnwatchedByMedia: [String: WatchHistoryEntry] = [:]

        byVideoKey.reserveCapacity(currentHistory.count)
        byMetaAndVideo.reserveCapacity(currentHistory.count)
        byMetaSeasonEpisode.reserveCapacity(currentHistory.count)

        for entry in currentHistory {
            let mediaKey = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
            let fullKey = "\(mediaKey)::\(entry.videoId)"
            let metaVideoKey = "\(entry.meta.id)::\(entry.videoId)"

            if let existing = byVideoKey[fullKey] {
                if (entry.watched && !existing.watched) || entry.updatedAt > existing.updatedAt {
                    byVideoKey[fullKey] = entry
                }
            } else {
                byVideoKey[fullKey] = entry
            }
            if let existing = byMetaAndVideo[metaVideoKey] {
                if (entry.watched && !existing.watched) || entry.updatedAt > existing.updatedAt {
                    byMetaAndVideo[metaVideoKey] = entry
                }
            } else {
                byMetaAndVideo[metaVideoKey] = entry
            }

            let parsedSE = Self.parseSeasonEpisode(from: entry.videoId, metaId: entry.meta.id)
            let resolvedSeason = entry.season ?? parsedSE?.season
            let resolvedEpisode = entry.episode ?? parsedSE?.episode
            if let resolvedSeason, let resolvedEpisode, resolvedSeason > 0 || resolvedEpisode > 0 {
                let seKey = "\(entry.meta.id)::\(resolvedSeason)::\(resolvedEpisode)"
                if let existing = byMetaSeasonEpisode[seKey] {
                    if (entry.watched && !existing.watched) || entry.updatedAt > existing.updatedAt {
                        byMetaSeasonEpisode[seKey] = entry
                    }
                } else {
                    byMetaSeasonEpisode[seKey] = entry
                }
            }

            if let existing = latestByMediaKey[mediaKey] {
                if entry.updatedAt > existing.updatedAt {
                    latestByMediaKey[mediaKey] = entry
                }
            } else {
                latestByMediaKey[mediaKey] = entry
            }

            if entry.watched {
                watchedAnyByMedia.insert(mediaKey)
                watchedVideoIdsByMedia[mediaKey, default: []].insert(entry.videoId)
            } else {
                if let existing = latestUnwatchedByMedia[mediaKey] {
                    if entry.updatedAt > existing.updatedAt {
                        latestUnwatchedByMedia[mediaKey] = entry
                    }
                } else {
                    latestUnwatchedByMedia[mediaKey] = entry
                }
            }
        }

        cachedHistoryByVideoKey = byVideoKey
        cachedLatestHistoryByMediaKey = latestByMediaKey
        cachedWatchedVideoIdsByMediaKey = watchedVideoIdsByMedia
        cachedWatchedAnyByMediaKey = watchedAnyByMedia
        cachedHistoryByMetaAndVideo = byMetaAndVideo
        cachedHistoryByMetaSeasonEpisode = byMetaSeasonEpisode
        cachedContinueWatching = latestUnwatchedByMedia.values.sorted { $0.updatedAt > $1.updatedAt }
    }

    public var continueWatchingEntries: [WatchHistoryEntry] {
        ensureHistoryIndex()
        return cachedContinueWatching
    }

    public func historyEntry(for meta: MediaMeta) -> WatchHistoryEntry? {
        ensureHistoryIndex()
        return cachedLatestHistoryByMediaKey[Self.libraryKey(kind: meta.kind, id: meta.id)]
    }

    public func historyEntry(for meta: MediaMeta, videoId: String) -> WatchHistoryEntry? {
        ensureHistoryIndex()
        let fullKey = "\(Self.libraryKey(kind: meta.kind, id: meta.id))::\(videoId)"
        if let exact = cachedHistoryByVideoKey[fullKey] {
            return exact
        }
        return cachedHistoryByMetaAndVideo["\(meta.id)::\(videoId)"]
    }

    public func historyEntry(for meta: MediaMeta, episode: VideoEpisode) -> WatchHistoryEntry? {
        ensureHistoryIndex()
        let fullKey = "\(Self.libraryKey(kind: meta.kind, id: meta.id))::\(episode.id)"
        if let exact = cachedHistoryByVideoKey[fullKey] {
            return exact
        }
        if let byVideo = cachedHistoryByMetaAndVideo["\(meta.id)::\(episode.id)"] {
            return byVideo
        }
        if episode.season > 0 || episode.episode > 0 {
            let seKey = "\(meta.id)::\(episode.season)::\(episode.episode)"
            return cachedHistoryByMetaSeasonEpisode[seKey]
        }
        return nil
    }

    public func isEpisodeWatched(for meta: MediaMeta, episode: VideoEpisode) -> Bool {
        if let entry = historyEntry(for: meta, episode: episode) {
            return entry.watched
        }
        return isEpisodeWatched(kind: meta.kind, metaId: meta.id, videoId: episode.id)
    }

    public func isEpisodeWatched(kind: String, metaId: String, videoId: String) -> Bool {
        ensureHistoryIndex()
        let mediaKey = Self.libraryKey(kind: kind, id: metaId)
        return cachedWatchedVideoIdsByMediaKey[mediaKey]?.contains(videoId) == true
    }

    public func isMediaWatched(_ meta: MediaMeta, on today: CalendarYMD = .today()) -> Bool {
        ensureHistoryIndex()
        let resolvedVideos = richestVideos(forKind: meta.kind, id: meta.id, base: meta.videos)
        if !resolvedVideos.isEmpty {
            let effectiveMeta = resolvedVideos.count == meta.videos.count
                ? meta
                : Self.replacingVideos(on: meta, with: resolvedVideos)
            let hasInProgressEpisode = effectiveMeta.videos.contains { video in
                if let entry = historyEntry(for: effectiveMeta, episode: video),
                   !entry.watched && entry.positionSeconds > 0
                {
                    return true
                }
                return false
            }
            if hasInProgressEpisode {
                return false
            }
            let released = Self.releasedEpisodes(for: effectiveMeta, on: today)
            return !released.isEmpty
                && released.allSatisfy { isEpisodeWatched(for: effectiveMeta, episode: $0) }
        }
        if meta.kind == "series" {
            return false
        }
        return isEpisodeWatched(kind: meta.kind, metaId: meta.id, videoId: meta.primaryVideoId)
    }

    public func detailWatchSnapshot(
        for meta: MediaMeta,
        on today: CalendarYMD = .today()
    ) -> DetailWatchSnapshot {
        let cacheKey = DetailWatchSnapshotCacheKey(
            revision: dataRevision,
            kind: meta.kind,
            id: meta.id,
            videoCount: meta.videos.count,
            today: today
        )
        if let cached = cachedDetailWatchSnapshot, cached.key == cacheKey {
            return cached.value
        }
        detailSnapshotBuildCountForTesting += 1
        ensureHistoryIndex()

        let mediaKey = Self.libraryKey(kind: meta.kind, id: meta.id)
        let watchedByKey = cachedWatchedVideoIdsByMediaKey[mediaKey]

        var watchedVideoIds = Set<String>()
        watchedVideoIds.reserveCapacity(meta.videos.count)
        var historyByVideoId: [String: WatchHistoryEntry] = [:]
        historyByVideoId.reserveCapacity(meta.videos.count)

        struct SeasonAccumulator {
            var watched: Int = 0
            var total: Int = 0
            var releasedTotal: Int = 0
            var releasedWatched: Int = 0
        }
        var accumulators: [Int: SeasonAccumulator] = [:]
        var minUnwatchedRegularSE: (season: Int, episode: Int)?
        var minUnwatchedSpecialEpisode: Int?

        for episode in meta.videos {
            let entry = historyEntry(for: meta, episode: episode)
            if let entry {
                historyByVideoId[episode.id] = entry
            }
            let watched: Bool
            if let entry {
                watched = entry.watched
            } else {
                watched = watchedByKey?.contains(episode.id) == true
            }
            if watched {
                watchedVideoIds.insert(episode.id)
            }

            let isReleased: Bool
            if let raw = episode.released, let date = CalendarYMD.parse(raw) {
                isReleased = date <= today
            } else {
                isReleased = true
            }

            var acc = accumulators[episode.season] ?? SeasonAccumulator()
            acc.total += 1
            if watched {
                acc.watched += 1
            }
            if isReleased {
                acc.releasedTotal += 1
                if watched {
                    acc.releasedWatched += 1
                }
            }
            accumulators[episode.season] = acc

            if isReleased && !watched {
                if episode.season > 0 {
                    if let current = minUnwatchedRegularSE {
                        if episode.season < current.season
                            || (episode.season == current.season && episode.episode < current.episode)
                        {
                            minUnwatchedRegularSE = (episode.season, episode.episode)
                        }
                    } else {
                        minUnwatchedRegularSE = (episode.season, episode.episode)
                    }
                } else {
                    if let current = minUnwatchedSpecialEpisode {
                        if episode.episode < current {
                            minUnwatchedSpecialEpisode = episode.episode
                        }
                    } else {
                        minUnwatchedSpecialEpisode = episode.episode
                    }
                }
            }
        }

        var seasonStats: [Int: SeasonWatchSummary] = [:]
        seasonStats.reserveCapacity(accumulators.count)
        for (season, acc) in accumulators {
            let allReleasedWatched: Bool
            if acc.releasedTotal > 0 {
                allReleasedWatched = acc.releasedWatched == acc.releasedTotal
            } else {
                allReleasedWatched = acc.total > 0 && acc.watched == acc.total
            }
            seasonStats[season] = SeasonWatchSummary(
                watched: acc.watched,
                total: acc.total,
                allReleasedWatched: allReleasedWatched
            )
        }

        let snapshot = DetailWatchSnapshot(
            seasonStats: seasonStats,
            watchedVideoIds: watchedVideoIds,
            historyByVideoId: historyByVideoId,
            minUnwatchedRegularSE: minUnwatchedRegularSE,
            minUnwatchedSpecialEpisode: minUnwatchedSpecialEpisode
        )
        cachedDetailWatchSnapshot = (cacheKey, snapshot)
        return snapshot
    }

    public func seasonWatchStats(for meta: MediaMeta, season: Int) -> (watched: Int, total: Int, allReleasedWatched: Bool) {
        let summary = detailWatchSnapshot(for: meta).seasonStats(for: season)
        return (watched: summary.watched, total: summary.total, allReleasedWatched: summary.allReleasedWatched)
    }

    public func hasUnwatchedEpisodesBefore(meta: MediaMeta, episode: VideoEpisode) -> Bool {
        detailWatchSnapshot(for: meta).hasUnwatchedEpisodesBefore(episode)
    }

    public func watchStats(
        sort: WatchSort = .mostRewatched,
        now: Date? = nil,
        calendar: Calendar = .current
    ) -> WatchStats {
        let resolvedNow = now ?? Date()
        let useCache = now == nil && calendar == .current
        let today = CalendarYMD.today(calendar: calendar)
        if useCache {
            let key = WatchStatsCacheKey(revision: dataRevision, sort: sort, today: today)
            if let cached = cachedWatchStats, cached.key == key {
                return cached.value
            }
        }

        watchStatsBuildCountForTesting += 1
        var mergedVideos = seriesVideosCache
        for (key, videos) in calendarEpisodeCache {
            if videos.count > (mergedVideos[key]?.count ?? 0) {
                mergedVideos[key] = videos
            }
        }
        let built = WatchStats.build(
            history: history,
            savedMetas: savedMetas,
            cachedVideos: mergedVideos,
            now: resolvedNow,
            calendar: calendar,
            sort: sort
        )
        if useCache {
            let key = WatchStatsCacheKey(revision: dataRevision, sort: sort, today: today)
            cachedWatchStats = (key, built)
        }
        return built
    }

    public func titleStats(
        for meta: MediaMeta,
        today: CalendarYMD = .today()
    ) -> TitleStats? {
        let resolvedVideos = richestVideos(forKind: meta.kind, id: meta.id, base: meta.videos)
        let effectiveMeta = resolvedVideos.count > meta.videos.count
            ? Self.replacingVideos(on: meta, with: resolvedVideos)
            : meta
        return WatchStats.titleStats(for: effectiveMeta, history: history, today: today)
    }

    public func recordProgress(
        meta: MediaMeta,
        episode: VideoEpisode?,
        stream: StreamSource,
        positionSeconds: Double,
        durationSeconds: Double,
        watched: Bool? = nil,
        incrementCompletion: Bool = false,
        immediateSync: Bool = false,
        lastStream: SavedStream? = nil,
        updatedAt: Date = Date(),
        calendar: Calendar = .current
    ) {
        let videoId = episode?.id ?? meta.primaryVideoId
        recordSeriesVideos(for: meta)
        let existing = historyEntry(for: meta, videoId: videoId)

        let prevWatched = existing?.watched ?? false
        let prevTimes = existing?.completions ?? 0

        let resolvedWatched: Bool
        let resolvedTimesWatched: Int
        if let watched {
            resolvedWatched = watched
            if watched {
                if !prevWatched || incrementCompletion {
                    resolvedTimesWatched = max(prevTimes + 1, 1)
                } else {
                    resolvedTimesWatched = max(prevTimes, 1)
                }
            } else {
                resolvedTimesWatched = prevTimes
            }
        } else {
            resolvedWatched = prevWatched
            resolvedTimesWatched = prevTimes
        }

        let sanitizedPosition = positionSeconds.isFinite ? max(0, positionSeconds) : 0
        let sanitizedDuration = durationSeconds.isFinite && durationSeconds > 0
            ? durationSeconds
            : (existing?.durationSeconds ?? 0)
        let resolvedSavedStream = lastStream ?? SavedStream(from: stream)
        let matchedMetaVideo = meta.videos.first(where: { $0.id == videoId })
        let resolvedEpisodeThumbnail = episode?.thumbnail
            ?? matchedMetaVideo?.thumbnail
            ?? existing?.resolvedEpisodeThumbnail
        let resolvedEpisodeRuntime = episode?.runtime
            ?? matchedMetaVideo?.runtime
            ?? existing?.episodeRuntime

        var entry = WatchHistoryEntry(
            meta: Self.preservingArtwork(meta.slimSummary(), fallback: existing?.meta),
            videoId: videoId,
            episodeTitle: episode?.title ?? matchedMetaVideo?.title ?? existing?.episodeTitle,
            episodeThumbnail: resolvedEpisodeThumbnail,
            season: episode?.season ?? matchedMetaVideo?.season ?? existing?.season,
            episode: episode?.episode ?? matchedMetaVideo?.episode ?? existing?.episode,
            positionSeconds: sanitizedPosition,
            durationSeconds: sanitizedDuration,
            watched: resolvedWatched,
            timesWatched: resolvedTimesWatched,
            watchPeriods: nil,
            episodeRuntime: resolvedEpisodeRuntime,
            updatedAt: updatedAt,
            bingeGroup: stream.bingeGroup ?? existing?.bingeGroup,
            lastStream: resolvedSavedStream
        )
        entry.watchPeriods = entry.updatedWatchPeriods(
            previous: existing,
            calendar: calendar,
            resolvedMeta: meta
        )

        var updatedHistory = history
        updatedHistory.removeAll {
            $0.meta.kind == meta.kind && $0.meta.id == meta.id && $0.videoId == videoId
        }
        updatedHistory.insert(entry, at: 0)
        history = updatedHistory
        pendingRemovedProgress.removeValue(
            forKey: SyncProgressRecord.progressKey(kind: entry.meta.kind, videoId: entry.videoId)
        )
        if !entry.meta.kind.isEmpty && entry.meta.kind != "local" && !entry.meta.id.isEmpty && !entry.videoId.isEmpty {
            syncDirty.markProgress(kind: entry.meta.kind, videoId: entry.videoId)
        }

        let startedOrWatched = resolvedWatched || sanitizedPosition > 0
        let transition = applyWatchLaterAutoTransition(
            meta: meta,
            startedOrWatched: startedOrWatched,
            watched: resolvedWatched
        )
        if immediateSync || transition != .none {
            saveProfile()
        } else {
            scheduleSave()
        }

        if transition != .none {
            requestListSync()
            pushProgressIfNeeded(for: entry, immediate: immediateSync)
        } else {
            pushProgressIfNeeded(for: entry, immediate: immediateSync)
        }
    }

    public func markWatched(
        meta: MediaMeta,
        episode: VideoEpisode?,
        watched: Bool,
        updatedAt: Date = Date(),
        calendar: Calendar = .current
    ) {
        recordSeriesVideos(for: meta)
        let videoId = episode?.id ?? meta.primaryVideoId
        let existing = episode.flatMap { historyEntry(for: meta, episode: $0) }
            ?? historyEntry(for: meta, videoId: videoId)

        let matchedMetaVideo = meta.videos.first(where: { $0.id == videoId })
        var updatedHistory = history
        updatedHistory.removeAll { item in
            if item.meta.kind == meta.kind && item.meta.id == meta.id && item.videoId == videoId {
                return true
            }
            if let existing, item.id == existing.id {
                return true
            }
            return false
        }

        if !watched && existing?.lastStream == nil {
            history = updatedHistory
            pendingRemovedProgress.removeValue(
                forKey: SyncProgressRecord.progressKey(kind: meta.kind, videoId: videoId)
            )
            var clearRecord: SyncProgressRecord?
            if !meta.kind.isEmpty && meta.kind != "local" && !meta.id.isEmpty && !videoId.isEmpty {
                let record = SyncProgressRecord(
                    kind: meta.kind,
                    metaId: meta.id,
                    videoId: videoId,
                    title: meta.name,
                    poster: meta.poster?.absoluteString,
                    positionMs: 0,
                    durationMs: 0,
                    watched: false,
                    timesWatched: 0,
                    watchPeriods: nil,
                    updatedAtMs: Self.epochMilliseconds(updatedAt),
                    removed: false
                )
                syncDirty.markProgressOverride(record)
                clearRecord = record
            }
            scheduleSave()
            if isSyncSignedIn, let clearRecord {
                pushProgressRecordInBackground(clearRecord)
            }
            return
        }

        let prevWatched = existing?.watched ?? false
        let prevTimes = existing?.completions ?? 0
        let timesWatched: Int
        if watched {
            timesWatched = prevWatched ? max(prevTimes, 1) : prevTimes + 1
        } else {
            timesWatched = prevTimes
        }

        let resolvedPositionSeconds = watched ? (existing?.positionSeconds ?? 0) : 0
        let resolvedEpisodeRuntime = episode?.runtime
            ?? matchedMetaVideo?.runtime
            ?? existing?.episodeRuntime

        var entry = WatchHistoryEntry(
            meta: Self.preservingArtwork(meta.slimSummary(), fallback: existing?.meta),
            videoId: videoId,
            episodeTitle: episode?.title ?? matchedMetaVideo?.title ?? existing?.episodeTitle,
            episodeThumbnail: episode?.thumbnail ?? matchedMetaVideo?.thumbnail ?? existing?.resolvedEpisodeThumbnail,
            season: episode?.season ?? matchedMetaVideo?.season ?? existing?.season,
            episode: episode?.episode ?? matchedMetaVideo?.episode ?? existing?.episode,
            positionSeconds: resolvedPositionSeconds,
            durationSeconds: existing?.durationSeconds ?? 0,
            watched: watched,
            timesWatched: timesWatched,
            watchPeriods: nil,
            episodeRuntime: resolvedEpisodeRuntime,
            updatedAt: updatedAt,
            bingeGroup: existing?.bingeGroup,
            lastStream: existing?.lastStream
        )
        if watched {
            entry.watchPeriods = entry.updatedWatchPeriods(
                previous: existing,
                calendar: calendar,
                resolvedMeta: meta
            )
        } else if let existing {
            entry.watchPeriods = existing.periodsAt(
                now: updatedAt,
                calendar: calendar,
                resolvedMeta: meta
            )
        }

        updatedHistory.insert(entry, at: 0)
        history = updatedHistory
        pendingRemovedProgress.removeValue(
            forKey: SyncProgressRecord.progressKey(kind: entry.meta.kind, videoId: entry.videoId)
        )
        if !entry.meta.kind.isEmpty && entry.meta.kind != "local" && !entry.meta.id.isEmpty && !entry.videoId.isEmpty {
            syncDirty.markProgress(kind: entry.meta.kind, videoId: entry.videoId)
        }

        let transition: WatchLaterTransition = watched
            ? applyWatchLaterAutoTransition(meta: meta, startedOrWatched: true, watched: true)
            : .none
        if transition != .none {
            saveProfile()
            requestListSync()
            pushProgressIfNeeded(for: entry, immediate: true)
        } else {
            scheduleSave()
            pushProgressIfNeeded(for: entry, immediate: true)
        }
    }

    public func markSeriesWatched(meta: MediaMeta, watched: Bool) {
        let episodes = watched ? Self.releasedEpisodes(for: meta) : meta.videos
        guard !episodes.isEmpty else {
            markWatched(meta: meta, episode: nil, watched: watched)
            return
        }

        markEpisodesBatch(meta: meta, episodes: episodes, watched: watched)
    }

    public func markSeasonWatched(meta: MediaMeta, season: Int, watched: Bool) {
        let seasonEpisodes = meta.episodes(in: season)
        let episodes: [VideoEpisode]
        if watched {
            let released = Self.releasedEpisodes(in: seasonEpisodes)
            episodes = released.isEmpty ? seasonEpisodes : released
        } else {
            episodes = seasonEpisodes
        }
        guard !episodes.isEmpty else { return }
        markEpisodesBatch(meta: meta, episodes: episodes, watched: watched)
    }

    public func markEpisodesWatchedUpTo(meta: MediaMeta, episode: VideoEpisode) {
        var targets = Self.episodesBefore(episode, in: meta)
        targets.append(episode)
        let unwatchedTargets = targets.filter { !isEpisodeWatched(for: meta, episode: $0) }
        guard !unwatchedTargets.isEmpty else { return }
        markEpisodesBatch(meta: meta, episodes: unwatchedTargets, watched: true)
    }

    private func markEpisodesBatch(
        meta: MediaMeta,
        episodes: [VideoEpisode],
        watched: Bool,
        updatedAt: Date = Date(),
        calendar: Calendar = .current
    ) {
        recordSeriesVideos(for: meta)
        let slimMeta = meta.slimSummary()
        let now = updatedAt
        var syncRecords: [SyncProgressRecord] = []
        syncRecords.reserveCapacity(episodes.count)
        let episodeIds = Set(episodes.map(\.id))
        var existingEntryIdsToRemove = Set<String>()

        var newEntries: [WatchHistoryEntry] = []
        newEntries.reserveCapacity(episodes.count)

        for episode in episodes {
            let existing = historyEntry(for: meta, episode: episode)
            if let existing {
                existingEntryIdsToRemove.insert(existing.id)
            }

            if !watched && existing?.lastStream == nil {
                pendingRemovedProgress.removeValue(
                    forKey: SyncProgressRecord.progressKey(kind: meta.kind, videoId: episode.id)
                )
                if !meta.kind.isEmpty && meta.kind != "local" && !meta.id.isEmpty && !episode.id.isEmpty {
                    let record = SyncProgressRecord(
                        kind: meta.kind,
                        metaId: meta.id,
                        videoId: episode.id,
                        title: meta.name,
                        poster: meta.poster?.absoluteString,
                        positionMs: 0,
                        durationMs: 0,
                        watched: false,
                        timesWatched: 0,
                        watchPeriods: nil,
                        updatedAtMs: Self.epochMilliseconds(now),
                        removed: false
                    )
                    syncDirty.markProgressOverride(record)
                    syncRecords.append(record)
                }
                continue
            }

            let prevWatched = existing?.watched ?? false
            let prevTimes = existing?.completions ?? 0
            let timesWatched: Int
            if watched {
                timesWatched = prevWatched ? max(prevTimes, 1) : prevTimes + 1
            } else {
                timesWatched = prevTimes
            }

            let resolvedPositionSeconds = watched ? (existing?.positionSeconds ?? 0) : 0
            var entry = WatchHistoryEntry(
                meta: Self.preservingArtwork(slimMeta, fallback: existing?.meta),
                videoId: episode.id,
                episodeTitle: episode.title,
                episodeThumbnail: episode.thumbnail ?? existing?.resolvedEpisodeThumbnail,
                season: episode.season,
                episode: episode.episode,
                positionSeconds: resolvedPositionSeconds,
                durationSeconds: existing?.durationSeconds ?? 0,
                watched: watched,
                timesWatched: timesWatched,
                watchPeriods: nil,
                episodeRuntime: episode.runtime ?? existing?.episodeRuntime,
                updatedAt: now,
                bingeGroup: existing?.bingeGroup,
                lastStream: existing?.lastStream
            )
            if watched {
                entry.watchPeriods = entry.updatedWatchPeriods(
                    previous: existing,
                    calendar: calendar,
                    resolvedMeta: meta
                )
            } else if let existing {
                entry.watchPeriods = existing.periodsAt(
                    now: now,
                    calendar: calendar,
                    resolvedMeta: meta
                )
            }

            pendingRemovedProgress.removeValue(
                forKey: SyncProgressRecord.progressKey(kind: entry.meta.kind, videoId: entry.videoId)
            )
            if !entry.meta.kind.isEmpty && entry.meta.kind != "local" && !entry.meta.id.isEmpty && !entry.videoId.isEmpty {
                syncDirty.markProgress(kind: entry.meta.kind, videoId: entry.videoId)
            }
            newEntries.append(entry)
            syncRecords.append(makeSyncProgressRecord(from: entry, removed: false))
        }

        var updatedHistory = history.filter { item in
            if existingEntryIdsToRemove.contains(item.id) {
                return false
            }
            return !(item.meta.kind == meta.kind && item.meta.id == meta.id && episodeIds.contains(item.videoId))
        }
        updatedHistory.insert(contentsOf: newEntries, at: 0)
        updatedHistory.sort { $0.updatedAt > $1.updatedAt }
        history = updatedHistory

        let transition: WatchLaterTransition = watched
            ? applyWatchLaterAutoTransition(meta: meta, startedOrWatched: true, watched: true)
            : .none
        if transition != .none {
            saveProfile()
            requestListSync()
            if isSyncSignedIn && !syncRecords.isEmpty {
                let ack = ackForProgressRecords(syncRecords)
                pushBatchInBackground(progress: syncRecords, ack: ack)
            }
        } else {
            scheduleSave()
            if isSyncSignedIn && !syncRecords.isEmpty {
                let ack = ackForProgressRecords(syncRecords)
                pushBatchInBackground(progress: syncRecords, ack: ack)
            }
        }
    }

    public func dismissContinueWatching(entry: WatchHistoryEntry) {
        removeHistoryEntry(entry)
    }

    public func removeHistoryEntry(_ entry: WatchHistoryEntry) {
        history.removeAll { $0.id == entry.id }

        let tombstone = SyncProgressRecord(
            kind: entry.meta.kind,
            metaId: entry.meta.id,
            videoId: entry.videoId,
            title: entry.meta.name,
            poster: entry.meta.poster?.absoluteString,
            positionMs: Self.secondsToMilliseconds(entry.positionSeconds),
            durationMs: Self.secondsToMilliseconds(entry.durationSeconds),
            watched: entry.watched,
            timesWatched: entry.timesWatched,
            watchPeriods: nil,
            updatedAtMs: max(Self.epochMilliseconds(Date()), Self.epochMilliseconds(entry.updatedAt) + 1),
            removed: true
        )
        pendingRemovedProgress[tombstone.progressKey] = tombstone
        if !tombstone.kind.isEmpty && tombstone.kind != "local" && !tombstone.metaId.isEmpty && !tombstone.videoId.isEmpty {
            syncDirty.markProgressOverride(tombstone)
        }
        saveProfile()

        guard isSyncSignedIn else { return }
        pushProgressRecordInBackground(tombstone)
    }

    public func clearHistory() {
        let removedEntries = history
        history = []
        seriesVideosCache.removeAll()
        resetMetadataHydrationAttempts()

        guard !removedEntries.isEmpty else {
            saveProfile()
            return
        }
        let nowMs = Self.epochMilliseconds(Date())
        let tombstones = removedEntries.map { entry in
            SyncProgressRecord(
                kind: entry.meta.kind,
                metaId: entry.meta.id,
                videoId: entry.videoId,
                title: entry.meta.name,
                poster: entry.meta.poster?.absoluteString,
                positionMs: Self.secondsToMilliseconds(entry.positionSeconds),
                durationMs: Self.secondsToMilliseconds(entry.durationSeconds),
                watched: entry.watched,
                timesWatched: entry.timesWatched,
                watchPeriods: nil,
                updatedAtMs: max(nowMs, Self.epochMilliseconds(entry.updatedAt) + 1),
                removed: true
            )
        }
        for tombstone in tombstones {
            pendingRemovedProgress[tombstone.progressKey] = tombstone
            if !tombstone.kind.isEmpty && tombstone.kind != "local" && !tombstone.metaId.isEmpty && !tombstone.videoId.isEmpty {
                syncDirty.markProgressOverride(tombstone)
            }
        }
        saveProfile()

        guard isSyncSignedIn else { return }
        let ack = ackForProgressRecords(tombstones)
        pushBatchInBackground(progress: tombstones, ack: ack)
    }

    @discardableResult
    public func resumeContinueWatching(_ entry: WatchHistoryEntry) -> Bool {
        guard let stream = entry.lastStream?.asStreamSource() else {
            return false
        }
        startPlayback(meta: entry.meta, episode: entry.resolvedEpisode, stream: stream)
        return true
    }

    public func startPlayback(meta: MediaMeta, episode: VideoEpisode?, stream: StreamSource) {
        let videoId = episode?.id ?? meta.primaryVideoId
        let existing = episode.flatMap { historyEntry(for: meta, episode: $0) }
            ?? historyEntry(for: meta, videoId: videoId)
        let resumeSeconds: Double
        if let existing, !existing.watched, existing.positionSeconds > 1 {
            resumeSeconds = existing.positionSeconds
        } else {
            resumeSeconds = 0
        }

        if stream.external {
            openExternalURL(stream.url)
            return
        }

        if preferredPlayer != .inApp, let externalURL = preferredPlayer.externalURL(for: stream.url) {
            recordProgress(
                meta: meta,
                episode: episode,
                stream: stream,
                positionSeconds: resumeSeconds,
                durationSeconds: existing?.durationSeconds ?? 0,
                immediateSync: true,
                lastStream: SavedStream(from: stream)
            )
            openExternalURL(externalURL)
            return
        }

        activePlayback = PlaybackSession(
            meta: meta,
            episode: episode,
            stream: stream,
            resumeSeconds: resumeSeconds
        )
    }

    public func nextEpisode(for meta: MediaMeta, after episode: VideoEpisode?) -> VideoEpisode? {
        let ordered = meta.seasons.flatMap { meta.episodes(in: $0) }
        guard !ordered.isEmpty else { return nil }
        guard let episode else { return ordered.first }
        guard let currentIndex = ordered.firstIndex(where: { $0.id == episode.id }) else {
            return nil
        }
        let nextIndex = ordered.index(after: currentIndex)
        guard nextIndex < ordered.endIndex else { return nil }
        return ordered[nextIndex]
    }

    public func nextUnwatchedEpisode(for meta: MediaMeta, after episode: VideoEpisode?) -> VideoEpisode? {
        let ordered = meta.seasons.flatMap { meta.episodes(in: $0) }
        guard !ordered.isEmpty else { return nil }
        let released = Self.releasedEpisodes(in: ordered)
        let candidates = released.isEmpty ? ordered : released

        if let episode,
           let currentIndex = candidates.firstIndex(where: { $0.id == episode.id })
        {
            let tail = candidates[candidates.index(after: currentIndex)...]
            if let nextUnwatched = tail.first(where: { !isEpisodeWatched(for: meta, episode: $0) }) {
                return nextUnwatched
            }
        }

        if let firstUnwatched = candidates.first(where: { !isEpisodeWatched(for: meta, episode: $0) }) {
            return firstUnwatched
        }

        return nextEpisode(for: meta, after: episode) ?? candidates.first
    }

    public func rememberedSeason(for metaId: String) -> Int? {
        let key = metaId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty else { return nil }
        return rememberedSeasons[key]
    }

    public func setRememberedSeason(_ season: Int, for metaId: String) {
        let key = metaId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !key.isEmpty, season >= 0 else { return }
        guard rememberedSeasons[key] != season else { return }
        rememberedSeasons[key] = season
        saveProfile()
    }

    public func registerLumenfinSync(
        serverURL: String,
        email: String,
        password: String,
        confirmPassword: String
    ) async throws {
        syncStatusMessage = nil
        syncErrorMessage = nil

        do {
            let parsed = try Self.parseSyncBaseURL(serverURL)
            let client = LumenfinSyncClient(baseURL: parsed.url)
            let session = try await client.register(
                email: email,
                password: password,
                confirmPassword: confirmPassword
            )

            applyAuthenticatedSyncSession(
                session: session,
                serverURL: parsed.normalized,
                client: client
            )
            await syncNow()
            startSyncPollingIfNeeded()
            if syncErrorMessage == nil {
                syncStatusMessage = "Account created and synced."
            }
        } catch {
            syncErrorMessage = error.localizedDescription
            throw error
        }
    }

    public func loginLumenfinSync(
        serverURL: String,
        email: String,
        password: String
    ) async throws {
        syncStatusMessage = nil
        syncErrorMessage = nil

        do {
            let parsed = try Self.parseSyncBaseURL(serverURL)
            let client = LumenfinSyncClient(baseURL: parsed.url)
            let session = try await client.login(
                email: email,
                password: password
            )

            applyAuthenticatedSyncSession(
                session: session,
                serverURL: parsed.normalized,
                client: client
            )
            await syncNow()
            startSyncPollingIfNeeded()
            if syncErrorMessage == nil {
                syncStatusMessage = "Signed in and synced."
            }
        } catch {
            syncErrorMessage = error.localizedDescription
            throw error
        }
    }

    public struct SyncPushPayload: Equatable, Sendable {
        public let progress: [SyncProgressRecord]
        public let library: [SyncLibraryRecord]
        public let lists: [SyncListRecord]
        public let listItems: [SyncListItemRecord]
        public let releaseNotifications: [SyncReleaseNotificationRecord]
        public let ratings: [SyncRatingRecord]

        public var isEmpty: Bool {
            progress.isEmpty
                && library.isEmpty
                && lists.isEmpty
                && listItems.isEmpty
                && releaseNotifications.isEmpty
                && ratings.isEmpty
        }
    }

    public struct SyncMergeSummary: Equatable, Sendable {
        public var progressUpdated: Int = 0
        public var progressRemoved: Int = 0
        public var listsUpdated: Int = 0
        public var listItemsAdded: Int = 0
        public var listItemsRemoved: Int = 0
        public var releaseNotificationsAdded: Int = 0
        public var releaseNotificationsRearmed: Int = 0
        public var releaseNotificationsRemoved: Int = 0
    }

    public func syncNow(backgroundPoll: Bool = false, pushLocal: Bool = true) async {
        guard isSyncSignedIn, let token = syncToken else { return }
        if isSyncing {
            syncPending = true
            if !backgroundPoll {
                syncPendingBackgroundPoll = false
            }
            if pushLocal {
                syncPendingPushLocal = true
            }
            return
        }

        let generation = syncGeneration
        isSyncing = true
        syncPending = false
        syncPendingBackgroundPoll = true
        syncPendingPushLocal = false
        if !backgroundPoll {
            syncErrorMessage = nil
        }

        var needsFollowupPush = false
        var shouldDrainFollowup = false

        do {
            let client = try resolvedSyncClient(for: syncServerURL)
            await client.setAuthToken(token)

            let initialCursor = syncCursor
            let (payload, ack) = buildSyncPushPayload()
            var didPush = false
            var resolvedDelta: SyncPullResponse
            var effectiveAck = SyncPushAck()
            var followupFullPush = false

            if initialCursor == 0 {
                let initialPull = try await client.pull(since: 0)
                guard syncGeneration == generation else { return }

                if initialPull.cursor == 0 && !payload.isEmpty {
                    _ = try await client.pushBatch(
                        progress: payload.progress,
                        library: payload.library,
                        lists: payload.lists,
                        listItems: payload.listItems,
                        releaseNotifications: payload.releaseNotifications,
                        ratings: payload.ratings
                    )
                    guard syncGeneration == generation else { return }
                    didPush = true
                    effectiveAck = ack
                    resolvedDelta = try await client.pull(since: 0)
                    guard syncGeneration == generation else { return }
                } else {
                    resolvedDelta = initialPull
                    let legacyMigrated = initialPull.lists.isEmpty
                        && initialPull.listItems.isEmpty
                        && !initialPull.library.isEmpty
                    needsFollowupPush = !payload.isEmpty || legacyMigrated
                    followupFullPush = legacyMigrated || !payload.isEmpty
                    if !needsFollowupPush {
                        effectiveAck = ack
                    }
                }
            } else {
                if pushLocal && !payload.isEmpty {
                    _ = try await client.pushBatch(
                        progress: payload.progress,
                        library: payload.library,
                        lists: payload.lists,
                        listItems: payload.listItems,
                        releaseNotifications: payload.releaseNotifications,
                        ratings: payload.ratings
                    )
                    guard syncGeneration == generation else { return }
                    didPush = true
                    effectiveAck = ack
                } else if pushLocal && ack.markInitialized {
                    effectiveAck = ack
                }
                resolvedDelta = try await client.pull(since: ratingsBackfilled ? initialCursor : 0)
                guard syncGeneration == generation else { return }
            }

            let hadChanges = !resolvedDelta.progress.isEmpty
                || !resolvedDelta.library.isEmpty
                || !resolvedDelta.lists.isEmpty
                || !resolvedDelta.listItems.isEmpty
                || !resolvedDelta.releaseNotifications.isEmpty
                || !resolvedDelta.ratings.isEmpty
                || !ratingsBackfilled
            let cursorAdvanced = resolvedDelta.cursor > syncCursor
            let summary = applySyncPull(resolvedDelta)
            ratingsBackfilled = true
            let dirtyChanged = applySyncPushAck(effectiveAck, followupFullPush: followupFullPush)
            let listsChanged = summary.listsUpdated > 0
                || summary.listItemsAdded > 0
                || summary.listItemsRemoved > 0
            if listsChanged {
                calendarLastUpdated = nil
            }
            if summary.releaseNotificationsAdded > 0
                || summary.releaseNotificationsRearmed > 0
                || summary.releaseNotificationsRemoved > 0
            {
                updateReleaseBackgroundRefreshSchedule()
            }
            if (summary.releaseNotificationsAdded > 0 || summary.releaseNotificationsRearmed > 0)
                && !addons.isEmpty
            {
                Task { @MainActor [weak self] in
                    await self?.evaluateReleaseNotifications(force: true)
                }
            }

            if syncGeneration == generation {
                isSyncing = false
                shouldDrainFollowup = true
            }

            if !(backgroundPoll && !hadChanges && !cursorAdvanced && !didPush && !dirtyChanged) {
                let now = Date()
                lastSyncDate = now
                lastSyncedAtMs = Self.epochMilliseconds(now)
                syncErrorMessage = nil
                if hadChanges || cursorAdvanced || didPush || dirtyChanged {
                    scheduleSave()
                }
                if !backgroundPoll {
                    syncStatusMessage = "Synced."
                }
            }
        } catch is CancellationError {
            if syncGeneration == generation {
                isSyncing = false
            }
            return
        } catch {
            guard syncGeneration == generation else { return }
            isSyncing = false
            syncErrorMessage = error.localizedDescription
            shouldDrainFollowup = syncPending
        }

        if shouldDrainFollowup && syncGeneration == generation && (syncPending || needsFollowupPush) {
            let nextBackground = syncPending ? syncPendingBackgroundPoll : true
            let nextPush = syncPending ? (syncPendingPushLocal || needsFollowupPush) : true
            syncPending = false
            syncPendingBackgroundPoll = true
            syncPendingPushLocal = false
            Task { @MainActor [weak self] in
                await self?.syncNow(backgroundPoll: nextBackground, pushLocal: nextPush)
            }
        }
    }

    private func requestListSync() {
        pullFirstIfNeeded {
            let (lists, listItems, ack) = buildDirtyListRecords()
            pushBatchInBackground(lists: lists, listItems: listItems, ack: ack)
        }
    }

    private func requestReleaseNotificationSync(includeLists: Bool) {
        pullFirstIfNeeded {
            let (lists, listItems, listAck) = includeLists
                ? buildDirtyListRecords()
                : ([], [], SyncPushAck())
            let (releaseRecords, releaseAck) = buildDirtyReleaseNotificationRecords()
            var combinedAck = listAck
            combinedAck.releaseNotifications.append(contentsOf: releaseAck.releaseNotifications)
            pushBatchInBackground(
                lists: lists,
                listItems: listItems,
                releaseNotifications: releaseRecords,
                ack: combinedAck
            )
        }
    }

    private func pullFirstIfNeeded(push: () -> Void) {
        guard isSyncSignedIn else { return }
        guard syncCursor == 0 else {
            push()
            return
        }
        Task { @MainActor [weak self] in
            await self?.syncNow(backgroundPoll: true, pushLocal: true)
        }
    }

    private func pushBatchInBackground(
        progress: [SyncProgressRecord] = [],
        lists: [SyncListRecord] = [],
        listItems: [SyncListItemRecord] = [],
        releaseNotifications: [SyncReleaseNotificationRecord] = [],
        ratings: [SyncRatingRecord] = [],
        ack: SyncPushAck = SyncPushAck()
    ) {
        guard !progress.isEmpty || !lists.isEmpty || !listItems.isEmpty || !releaseNotifications.isEmpty || !ratings.isEmpty else {
            return
        }
        pushInBackground { client in
            try await client.pushBatch(
                progress: progress,
                library: [],
                lists: lists,
                listItems: listItems,
                releaseNotifications: releaseNotifications,
                ratings: ratings
            )
        } onResponse: { store, _ in
            store.applySyncPushAck(ack, followupFullPush: false)
        }
    }

    private func pushInBackground<Response: Sendable>(
        _ send: @escaping @Sendable (LumenfinSyncClient) async throws -> Response,
        onResponse: @escaping @MainActor (AppStore, Response) -> Void = { _, _ in }
    ) {
        guard isSyncSignedIn, let token = syncToken else { return }
        let generation = syncGeneration
        let serverURL = syncServerURL

        Task { [weak self] in
            guard let self else { return }
            do {
                let client = try self.resolvedSyncClient(for: serverURL)
                await client.setAuthToken(token)
                let response = try await send(client)
                guard self.syncGeneration == generation else { return }
                onResponse(self, response)
                let now = Date()
                self.lastSyncDate = now
                self.lastSyncedAtMs = Self.epochMilliseconds(now)
                self.syncErrorMessage = nil
                self.scheduleSave()
            } catch is CancellationError {
                return
            } catch {
                guard self.syncGeneration == generation else { return }
                self.syncErrorMessage = error.localizedDescription
            }
        }
    }

    public func logoutLumenfinSync() async {
        let oldToken = syncToken
        let oldServerURL = syncServerURL

        clearLocalSyncSession()

        if let oldToken, let parsed = try? Self.parseSyncBaseURL(oldServerURL) {
            let client = LumenfinSyncClient(baseURL: parsed.url, authToken: oldToken)
            try? await client.logout()
        }
    }

    public func changeSyncPassword(
        currentPassword: String,
        newPassword: String,
        confirmPassword: String,
        revokeOtherSessions: Bool = true
    ) async throws -> ChangePasswordResponse {
        guard isSyncSignedIn, let token = syncToken else {
            throw SyncError.missingAuthToken
        }
        let client = try resolvedSyncClient(for: syncServerURL)
        await client.setAuthToken(token)
        return try await client.changePassword(
            currentPassword: currentPassword,
            newPassword: newPassword,
            confirmPassword: confirmPassword,
            revokeOtherSessions: revokeOtherSessions
        )
    }

    public func listSyncSessions() async throws -> [SessionInfo] {
        guard isSyncSignedIn, let token = syncToken else {
            throw SyncError.missingAuthToken
        }
        let client = try resolvedSyncClient(for: syncServerURL)
        await client.setAuthToken(token)
        return try await client.listSessions().sessions
    }

    public func revokeSyncSession(id: String) async throws -> RevokeSessionResponse {
        guard isSyncSignedIn, let token = syncToken else {
            throw SyncError.missingAuthToken
        }
        let client = try resolvedSyncClient(for: syncServerURL)
        await client.setAuthToken(token)
        let response = try await client.revokeSession(sessionId: id)
        if response.revokedCurrent {
            clearLocalSyncSession()
        }
        return response
    }

    public func revokeOtherSyncSessions() async throws -> RevokeSessionsResponse {
        guard isSyncSignedIn, let token = syncToken else {
            throw SyncError.missingAuthToken
        }
        let client = try resolvedSyncClient(for: syncServerURL)
        await client.setAuthToken(token)
        return try await client.revokeOtherSessions()
    }

    public func clearCloudHistory() async throws -> ClearHistoryResponse {
        guard isSyncSignedIn, let token = syncToken else {
            throw SyncError.missingAuthToken
        }
        syncGeneration &+= 1
        let generation = syncGeneration
        isSyncing = true
        syncPending = false
        syncPendingBackgroundPoll = true
        syncPendingPushLocal = false
        defer {
            if syncGeneration == generation {
                isSyncing = false
            }
        }
        let client = try resolvedSyncClient(for: syncServerURL)
        await client.setAuthToken(token)
        let response = try await client.clearCloudHistory()
        guard syncGeneration == generation else { return response }
        history = []
        pendingRemovedProgress = [:]
        lastProgressPushTimes = [:]
        syncDirty.clearProgress()
        let now = Date()
        lastSyncDate = now
        lastSyncedAtMs = Self.epochMilliseconds(now)
        saveProfile()
        return response
    }

    public func exportAccountDataJSON() async throws -> Data {
        syncActiveProfileIntoStore()

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601

        let profileSummaries: [ExportProfileSummary] = profiles.map { stored in
            let syncSummary: ExportSyncSummary?
            if let accountId = stored.data.syncAccountId,
               let email = stored.data.syncEmail,
               stored.data.syncToken != nil
            {
                syncSummary = ExportSyncSummary(
                    serverURL: stored.data.syncServerURL,
                    accountId: accountId,
                    email: email,
                    cursor: stored.data.syncCursor,
                    lastSyncedAtMs: stored.data.lastSyncedAtMs ?? 0
                )
            } else {
                syncSummary = nil
            }
            let exportedSavedMetas = Array(stored.data.savedMetas.values) + stored.data.localFiles
            return ExportProfileSummary(
                id: stored.meta.id,
                name: stored.meta.name,
                avatarColor: stored.meta.avatarColor,
                isAdmin: stored.meta.isAdmin,
                pinLocked: stored.meta.hasPin,
                lockTimeout: stored.meta.lockTimeout,
                syncAccount: syncSummary,
                addons: stored.data.addons,
                library: exportedSavedMetas.isEmpty ? stored.data.library : exportedSavedMetas,
                customLists: stored.data.customLists.filter { !$0.removed },
                listItems: stored.data.listItems.values.filter { !$0.removed },
                ratings: stored.data.ratings,
                history: stored.data.history,
                searchHistory: stored.data.searchHistory
            )
        }

        let activeSyncSummary: ExportSyncSummary?
        if isSyncSignedIn, let accountId = syncAccountId, let email = syncEmail {
            activeSyncSummary = ExportSyncSummary(
                serverURL: syncServerURL,
                accountId: accountId,
                email: email,
                cursor: syncCursor,
                lastSyncedAtMs: lastSyncedAtMs ?? 0
            )
        } else {
            activeSyncSummary = nil
        }

        var cloudExportJSON: String?
        if isSyncSignedIn, let token = syncToken {
            if let client = try? resolvedSyncClient(for: syncServerURL) {
                await client.setAuthToken(token)
                if let cloudExport = try? await client.exportCloudAccount(),
                   let cloudData = try? encoder.encode(cloudExport)
                {
                    cloudExportJSON = String(data: cloudData, encoding: .utf8)
                }
            }
        }

        let exportPayload = AccountExport(
            schemaVersion: AccountExport.currentSchemaVersion,
            exportedAtMs: Self.epochMilliseconds(Date()),
            profiles: profileSummaries,
            activeProfileId: activeProfileId.rawValue,
            sync: activeSyncSummary,
            cloudExportJSON: cloudExportJSON
        )

        return try await Task.detached(priority: .userInitiated) {
            let backgroundEncoder = JSONEncoder()
            backgroundEncoder.outputFormatting = [.prettyPrinted, .sortedKeys]
            backgroundEncoder.dateEncodingStrategy = .iso8601
            return try backgroundEncoder.encode(exportPayload)
        }.value
    }

    public func deleteSyncAccount(password: String) async throws {
        guard isSyncSignedIn, let token = syncToken else {
            throw SyncError.missingAuthToken
        }
        let client = try resolvedSyncClient(for: syncServerURL)
        await client.setAuthToken(token)
        try await client.deleteAccount(password: password)
        clearLocalSyncSession()
    }

    public func startSyncPollingIfNeeded() {
        guard isSyncSignedIn else {
            syncPollTask?.cancel()
            syncPollTask = nil
            return
        }
        if let existing = syncPollTask, !existing.isCancelled {
            return
        }
        syncPollTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(15))
                guard !Task.isCancelled, let self, self.isSyncSignedIn else {
                    break
                }
                if self.activePlayback != nil {
                    continue
                }
                await self.syncNow(backgroundPoll: true, pushLocal: false)
            }
        }
    }

    public func pauseSyncPolling() {
        syncPollTask?.cancel()
        syncPollTask = nil
    }

    private func clearLocalSyncSession() {
        syncGeneration &+= 1
        syncPollTask?.cancel()
        syncPollTask = nil
        syncToken = nil
        syncEmail = nil
        syncAccountId = nil
        syncCursor = 0
        ratingsBackfilled = false
        syncDirtyInitialized = false
        syncDirty = SyncDirtyState()
        isSyncing = false
        syncPending = false
        syncPendingBackgroundPoll = true
        syncPendingPushLocal = false
        lastSyncDate = nil
        lastSyncedAtMs = nil
        syncStatusMessage = nil
        syncErrorMessage = nil
        lastProgressPushTimes = [:]
        pendingRemovedProgress = [:]
        cachedSyncClient = nil
        cachedSyncClientURL = nil
        saveProfile()
    }

    private func applyAuthenticatedSyncSession(
        session: SyncAccountSession,
        serverURL: String,
        client: LumenfinSyncClient
    ) {
        syncGeneration &+= 1
        syncPollTask?.cancel()
        syncPollTask = nil
        syncServerURL = serverURL
        syncToken = Self.normalizedOptionalString(session.token)
        syncEmail = Self.normalizedOptionalString(session.account.email)
        syncAccountId = Self.normalizedOptionalString(session.account.id)
        syncCursor = 0
        ratingsBackfilled = false
        syncDirtyInitialized = false
        syncDirty = SyncDirtyState()
        syncPending = false
        syncPendingBackgroundPoll = true
        syncPendingPushLocal = false
        lastProgressPushTimes = [:]
        cachedSyncClient = client
        cachedSyncClientURL = serverURL
        resetMetadataHydrationAttempts()
        saveProfile()
    }

    private func resolvedSyncClient(for rawURL: String) throws -> LumenfinSyncClient {
        let parsed = try Self.parseSyncBaseURL(rawURL)
        if let cachedSyncClient, cachedSyncClientURL == parsed.normalized {
            return cachedSyncClient
        }
        let client = LumenfinSyncClient(baseURL: parsed.url, authToken: syncToken)
        cachedSyncClient = client
        cachedSyncClientURL = parsed.normalized
        return client
    }

    public func buildPushPayload() -> SyncPushPayload {
        SyncPushPayload(
            progress: localProgressRecords(),
            library: localLibraryRecords(),
            lists: localListRecords(),
            listItems: localListItemRecords(),
            releaseNotifications: localReleaseNotificationRecords(),
            ratings: Array(ratings.values)
        )
    }

    @discardableResult
    private func applySyncPushAck(_ ack: SyncPushAck, followupFullPush: Bool) -> Bool {
        var changed = syncDirty.ack(ack)
        if ack.markInitialized && !syncDirtyInitialized {
            syncDirtyInitialized = true
            changed = true
        }
        if followupFullPush && !syncDirty.fullPush {
            syncDirty.markFullPush()
            changed = true
        }
        return changed
    }

    private func ackForProgressRecords(_ records: [SyncProgressRecord]) -> SyncPushAck {
        var ack = SyncPushAck()
        for record in records {
            let key = record.progressKey
            if let seq = syncDirty.progress[key] {
                ack.progress.append((key: key, seq: seq))
            }
            if let pending = syncDirty.progressOverrides[key] {
                ack.progressOverrides.append((key: key, seq: pending.seq))
            }
        }
        return ack
    }

    private func buildFullSyncPushPayload() -> (SyncPushPayload, SyncPushAck) {
        let base = buildPushPayload()
        var progress = base.progress
        var existingProgressKeys = Set(progress.map(\.progressKey))
        var ack = SyncPushAck(
            fullPushSeq: syncDirty.fullPush ? syncDirty.fullPushSeq : nil,
            progress: syncDirty.progress.map { (key: $0.key, seq: $0.value) },
            progressOverrides: syncDirty.progressOverrides.map { (key: $0.key, seq: $0.value.seq) },
            lists: syncDirty.lists.map { (key: $0.key, seq: $0.value) },
            listItems: syncDirty.listItems.map { (key: $0.key, seq: $0.value) },
            releaseNotifications: syncDirty.releaseNotifications.map { (key: $0.key, seq: $0.value) },
            ratings: ratingAck,
            markInitialized: true
        )
        for (key, pending) in syncDirty.progressOverrides where !existingProgressKeys.contains(key) {
            existingProgressKeys.insert(key)
            progress.append(pending.record)
        }
        if !syncDirty.fullPush {
            ack.fullPushSeq = nil
        }
        let payload = SyncPushPayload(
            progress: progress,
            library: base.library,
            lists: base.lists,
            listItems: base.listItems,
            releaseNotifications: base.releaseNotifications,
            ratings: base.ratings
        )
        return (payload, ack)
    }

    public func buildSyncPushPayload() -> (SyncPushPayload, SyncPushAck) {
        if syncCursor == 0 || syncDirty.fullPush {
            return buildFullSyncPushPayload()
        }

        if !syncDirtyInitialized {
            let cutoff = lastSyncedAtMs ?? 0
            let allProgress = localProgressRecords()
            var progressByKey: [String: SyncProgressRecord] = [:]
            progressByKey.reserveCapacity(allProgress.count + syncDirty.progressOverrides.count)
            for rec in allProgress {
                let key = rec.progressKey
                if rec.updatedAtMs > cutoff || syncDirty.progress[key] != nil {
                    progressByKey[key] = rec
                }
            }
            for (key, pending) in syncDirty.progressOverrides {
                progressByKey[key] = pending.record
            }

            let lists = localListRecords().filter {
                $0.updatedAtMs > cutoff || syncDirty.lists[$0.id] != nil
            }
            let listItems = localListItemRecords().filter {
                $0.updatedAtMs > cutoff || syncDirty.listItems[$0.listItemKey] != nil
            }
            let releaseNotifications = localReleaseNotificationRecords().filter {
                $0.updatedAtMs > cutoff || syncDirty.releaseNotifications[$0.releaseNotificationKey] != nil
            }

            let payload = SyncPushPayload(
                progress: Array(progressByKey.values),
                library: [],
                lists: lists,
                listItems: listItems,
                releaseNotifications: releaseNotifications,
                ratings: dirtyRatings
            )
            let ack = SyncPushAck(
                fullPushSeq: nil,
                progress: syncDirty.progress.map { (key: $0.key, seq: $0.value) },
                progressOverrides: syncDirty.progressOverrides.map { (key: $0.key, seq: $0.value.seq) },
                lists: syncDirty.lists.map { (key: $0.key, seq: $0.value) },
                listItems: syncDirty.listItems.map { (key: $0.key, seq: $0.value) },
                releaseNotifications: syncDirty.releaseNotifications.map { (key: $0.key, seq: $0.value) },
                ratings: ratingAck,
                markInitialized: true
            )
            return (payload, ack)
        }

        if syncDirty.isEmpty {
            return (
                SyncPushPayload(
                    progress: [],
                    library: [],
                    lists: [],
                    listItems: [],
                    releaseNotifications: [],
                    ratings: []
                ),
                SyncPushAck()
            )
        }

        var ack = SyncPushAck()
        var progressByKey: [String: SyncProgressRecord] = [:]
        if !syncDirty.progress.isEmpty {
            for entry in history {
                guard !entry.meta.kind.isEmpty,
                      entry.meta.kind != "local",
                      !entry.meta.id.isEmpty,
                      !entry.videoId.isEmpty
                else {
                    continue
                }
                let key = SyncProgressRecord.progressKey(kind: entry.meta.kind, videoId: entry.videoId)
                guard syncDirty.progress[key] != nil else { continue }
                if progressByKey[key] == nil {
                    progressByKey[key] = makeSyncProgressRecord(from: entry, removed: false)
                }
            }
            for (key, seq) in syncDirty.progress {
                if progressByKey[key] == nil, let tombstone = pendingRemovedProgress[key] {
                    progressByKey[key] = tombstone
                }
                ack.progress.append((key: key, seq: seq))
            }
        }
        for (key, pending) in syncDirty.progressOverrides {
            progressByKey[key] = pending.record
            ack.progressOverrides.append((key: key, seq: pending.seq))
        }

        let (lists, listItemRecords, listAck) = buildDirtyListRecords()
        ack.lists = listAck.lists
        ack.listItems = listAck.listItems

        let (releaseRecords, releaseAck) = buildDirtyReleaseNotificationRecords()
        ack.releaseNotifications = releaseAck.releaseNotifications
        ack.ratings = ratingAck

        let payload = SyncPushPayload(
            progress: Array(progressByKey.values),
            library: [],
            lists: lists,
            listItems: listItemRecords,
            releaseNotifications: releaseRecords,
            ratings: dirtyRatings
        )
        return (payload, ack)
    }

    private func buildDirtyListRecords() -> ([SyncListRecord], [SyncListItemRecord], SyncPushAck) {
        var ack = SyncPushAck()
        var lists: [SyncListRecord] = []
        if !syncDirty.lists.isEmpty {
            var listsById: [String: CustomList] = [:]
            listsById.reserveCapacity(customLists.count)
            for list in customLists where !list.id.isEmpty && !WatchlistConstants.isBuiltinListId(list.id) {
                listsById[list.id] = list
            }
            for (id, seq) in syncDirty.lists {
                ack.lists.append((key: id, seq: seq))
                if let list = listsById[id] {
                    lists.append(
                        SyncListRecord(
                            id: list.id,
                            name: list.name,
                            position: list.position,
                            removed: list.removed,
                            updatedAtMs: list.updatedAtMs
                        )
                    )
                }
            }
        }

        var items: [SyncListItemRecord] = []
        if !syncDirty.listItems.isEmpty {
            for (key, seq) in syncDirty.listItems {
                ack.listItems.append((key: key, seq: seq))
                guard let item = listItems[key],
                      !item.listId.isEmpty,
                      !item.kind.isEmpty,
                      item.kind != "local",
                      !item.metaId.isEmpty
                else {
                    continue
                }
                let title: String
                let poster: String?
                if item.removed {
                    title = ""
                    poster = nil
                } else if let meta = savedMeta(kind: item.kind, id: item.metaId) {
                    title = meta.name
                    poster = meta.poster?.absoluteString
                } else if let entry = history.first(where: { $0.meta.kind == item.kind && $0.meta.id == item.metaId }) {
                    title = entry.meta.name
                    poster = entry.meta.poster?.absoluteString
                } else {
                    title = ""
                    poster = nil
                }
                items.append(
                    SyncListItemRecord(
                        listId: item.listId,
                        kind: item.kind,
                        metaId: item.metaId,
                        title: title,
                        poster: poster,
                        removed: item.removed,
                        updatedAtMs: item.updatedAtMs
                    )
                )
            }
        }

        return (lists, items, ack)
    }

    private func buildDirtyReleaseNotificationRecords() -> ([SyncReleaseNotificationRecord], SyncPushAck) {
        var ack = SyncPushAck()
        var records: [SyncReleaseNotificationRecord] = []
        guard !syncDirty.releaseNotifications.isEmpty else {
            return (records, ack)
        }

        for (key, seq) in syncDirty.releaseNotifications {
            ack.releaseNotifications.append((key: key, seq: seq))
            if let state = releaseNotificationStates[key],
               !state.kind.isEmpty,
               state.kind != "local",
               !state.metaId.isEmpty
            {
                let title: String
                let poster: String?
                if state.removed {
                    title = ""
                    poster = nil
                } else if let meta = savedMeta(kind: state.kind, id: state.metaId) {
                    title = meta.name
                    poster = meta.poster?.absoluteString
                } else if let entry = history.first(where: { $0.meta.kind == state.kind && $0.meta.id == state.metaId }) {
                    title = entry.meta.name
                    poster = entry.meta.poster?.absoluteString
                } else {
                    title = ""
                    poster = nil
                }
                records.append(
                    SyncReleaseNotificationRecord(
                        kind: state.kind,
                        metaId: state.metaId,
                        title: title,
                        poster: poster,
                        removed: state.removed,
                        updatedAtMs: state.updatedAtMs
                    )
                )
            }
        }

        return (records, ack)
    }

    private func localProgressRecords() -> [SyncProgressRecord] {
        var records: [SyncProgressRecord] = []
        var liveKeys = Set<String>()

        for entry in history {
            guard !entry.meta.kind.isEmpty,
                  entry.meta.kind != "local",
                  !entry.meta.id.isEmpty,
                  !entry.videoId.isEmpty
            else {
                continue
            }
            let record = makeSyncProgressRecord(from: entry, removed: false)
            liveKeys.insert(record.progressKey)
            records.append(record)
        }

        for (key, tombstone) in pendingRemovedProgress where !liveKeys.contains(key) {
            records.append(tombstone)
        }

        return records
    }

    private func localLibraryRecords() -> [SyncLibraryRecord] {
        guard !libraryMigratedV2 else { return [] }
        var records: [SyncLibraryRecord] = []
        var liveKeys = Set<String>()

        for meta in library {
            guard !meta.kind.isEmpty, meta.kind != "local", !meta.id.isEmpty else {
                continue
            }
            let key = Self.libraryKey(kind: meta.kind, id: meta.id)
            liveKeys.insert(key)
            records.append(
                SyncLibraryRecord(
                    kind: meta.kind,
                    metaId: meta.id,
                    title: meta.name,
                    poster: meta.poster?.absoluteString,
                    removed: false,
                    updatedAtMs: libraryUpdatedAtMs[key] ?? 0
                )
            )
        }

        for (key, removedAtMs) in libraryRemovedAtMs {
            if liveKeys.contains(key), (libraryUpdatedAtMs[key] ?? 0) >= removedAtMs {
                continue
            }
            guard let parsed = Self.splitLibraryKey(key),
                  !parsed.kind.isEmpty,
                  parsed.kind != "local",
                  !parsed.id.isEmpty
            else {
                continue
            }
            records.append(
                SyncLibraryRecord(
                    kind: parsed.kind,
                    metaId: parsed.id,
                    title: "",
                    poster: nil,
                    removed: true,
                    updatedAtMs: removedAtMs
                )
            )
        }

        return records
    }

    private func localListRecords() -> [SyncListRecord] {
        customLists
            .filter { !$0.id.isEmpty && !WatchlistConstants.isBuiltinListId($0.id) }
            .map { list in
                SyncListRecord(
                    id: list.id,
                    name: list.name,
                    position: list.position,
                    removed: list.removed,
                    updatedAtMs: list.updatedAtMs
                )
            }
    }

    private func localListItemRecords() -> [SyncListItemRecord] {
        listItems.values
            .filter { item in
                !item.listId.isEmpty
                    && !item.kind.isEmpty
                    && item.kind != "local"
                    && !item.metaId.isEmpty
            }
            .map { item in
                let title: String
                let poster: String?
                if item.removed {
                    title = ""
                    poster = nil
                } else if let meta = savedMeta(kind: item.kind, id: item.metaId) {
                    title = meta.name
                    poster = meta.poster?.absoluteString
                } else if let entry = history.first(where: { $0.meta.kind == item.kind && $0.meta.id == item.metaId }) {
                    title = entry.meta.name
                    poster = entry.meta.poster?.absoluteString
                } else {
                    title = ""
                    poster = nil
                }
                return SyncListItemRecord(
                    listId: item.listId,
                    kind: item.kind,
                    metaId: item.metaId,
                    title: title,
                    poster: poster,
                    removed: item.removed,
                    updatedAtMs: item.updatedAtMs
                )
            }
    }

    private func localReleaseNotificationRecords() -> [SyncReleaseNotificationRecord] {
        func resolveTitleAndPoster(kind: String, metaId: String) -> (title: String, poster: String?) {
            if let meta = savedMeta(kind: kind, id: metaId) {
                return (meta.name, meta.poster?.absoluteString)
            }
            if let meta = library.first(where: { $0.kind == kind && $0.id == metaId }) {
                return (meta.name, meta.poster?.absoluteString)
            }
            if let entry = history.first(where: { $0.meta.kind == kind && $0.meta.id == metaId }) {
                return (entry.meta.name, entry.meta.poster?.absoluteString)
            }
            return ("", nil)
        }

        var records: [SyncReleaseNotificationRecord] = []
        var coveredKeys = Set<String>()

        for state in releaseNotificationStates.values {
            guard !state.kind.isEmpty,
                  state.kind != "local",
                  !state.metaId.isEmpty
            else {
                continue
            }
            let canonicalKey = DigitalReleaseNotificationEngine.libraryKey(kind: state.kind, id: state.metaId)
            coveredKeys.insert(canonicalKey)
            let resolved: (title: String, poster: String?)
            if state.removed {
                resolved = ("", nil)
            } else {
                resolved = resolveTitleAndPoster(kind: state.kind, metaId: state.metaId)
            }
            records.append(
                SyncReleaseNotificationRecord(
                    kind: state.kind,
                    metaId: state.metaId,
                    title: resolved.title,
                    poster: resolved.poster,
                    removed: state.removed,
                    updatedAtMs: state.updatedAtMs
                )
            )
        }

        for rawKey in releaseNotifications {
            guard let parsed = Self.splitNotificationKey(rawKey),
                  !parsed.kind.isEmpty,
                  parsed.kind != "local",
                  !parsed.id.isEmpty
            else {
                continue
            }
            let canonicalKey = DigitalReleaseNotificationEngine.libraryKey(kind: parsed.kind, id: parsed.id)
            guard coveredKeys.insert(canonicalKey).inserted else { continue }
            let resolved = resolveTitleAndPoster(kind: parsed.kind, metaId: parsed.id)
            records.append(
                SyncReleaseNotificationRecord(
                    kind: parsed.kind,
                    metaId: parsed.id,
                    title: resolved.title,
                    poster: resolved.poster,
                    removed: false,
                    updatedAtMs: 0
                )
            )
        }

        return records
    }

    @discardableResult
    public func applySyncPull(_ delta: SyncPullResponse) -> SyncMergeSummary {
        var summary = SyncMergeSummary()
        let hadRemoteListsOrItems = !delta.lists.isEmpty || !delta.listItems.isEmpty
        var orphanCandidates = Set<String>()

        var customListIndexById: [String: Int] = [:]
        customListIndexById.reserveCapacity(customLists.count + delta.lists.count)
        for (idx, list) in customLists.enumerated() {
            customListIndexById[list.id] = idx
        }

        var listItemKeysByListId: [String: [String]]?

        for rec in delta.lists {
            guard !rec.id.isEmpty, !WatchlistConstants.isBuiltinListId(rec.id) else {
                continue
            }
            if let index = customListIndexById[rec.id] {
                if rec.updatedAtMs > customLists[index].updatedAtMs {
                    customLists[index].name = rec.name
                    customLists[index].position = rec.position
                    customLists[index].removed = rec.removed
                    customLists[index].updatedAtMs = rec.updatedAtMs
                    summary.listsUpdated += 1
                    if rec.removed {
                        if listItemKeysByListId == nil {
                            var grouped: [String: [String]] = [:]
                            grouped.reserveCapacity(customLists.count + 3)
                            for (key, item) in listItems where !item.removed {
                                grouped[item.listId, default: []].append(key)
                            }
                            listItemKeysByListId = grouped
                        }
                        if let keys = listItemKeysByListId?[rec.id] {
                            for key in keys {
                                guard var item = listItems[key],
                                      !item.removed,
                                      item.updatedAtMs <= rec.updatedAtMs
                                else {
                                    continue
                                }
                                item.removed = true
                                item.updatedAtMs = rec.updatedAtMs
                                listItems[key] = item
                                orphanCandidates.insert(WatchlistConstants.savedMetaKey(kind: item.kind, id: item.metaId))
                            }
                        }
                    }
                }
            } else {
                customListIndexById[rec.id] = customLists.count
                customLists.append(
                    CustomList(
                        id: rec.id,
                        name: rec.name,
                        position: rec.position,
                        updatedAtMs: rec.updatedAtMs,
                        removed: rec.removed
                    )
                )
                if !rec.removed {
                    summary.listsUpdated += 1
                }
            }
        }

        for rec in delta.listItems {
            guard !rec.listId.isEmpty,
                  !rec.kind.isEmpty,
                  rec.kind != "local",
                  !rec.metaId.isEmpty
            else {
                continue
            }
            let key = WatchlistConstants.listItemKey(listId: rec.listId, kind: rec.kind, id: rec.metaId)
            let existing = listItems[key]
            if let local = existing, rec.updatedAtMs <= local.updatedAtMs {
                continue
            }
            let wasActive = existing?.removed == false

            if rec.removed {
                let addedAt = existing?.addedAtMs ?? rec.updatedAtMs
                listItems[key] = ListMembership(
                    listId: rec.listId,
                    kind: rec.kind,
                    metaId: rec.metaId,
                    addedAtMs: addedAt,
                    updatedAtMs: rec.updatedAtMs,
                    removed: true
                )
                orphanCandidates.insert(WatchlistConstants.savedMetaKey(kind: rec.kind, id: rec.metaId))
                if wasActive {
                    summary.listItemsRemoved += 1
                }
            } else {
                ensureRemoteSavedMeta(kind: rec.kind, metaId: rec.metaId, title: rec.title, poster: rec.poster)
                let addedAt: Int64
                if let local = existing, !local.removed, local.addedAtMs > 0 {
                    addedAt = local.addedAtMs
                } else {
                    addedAt = rec.updatedAtMs
                }
                listItems[key] = ListMembership(
                    listId: rec.listId,
                    kind: rec.kind,
                    metaId: rec.metaId,
                    addedAtMs: addedAt,
                    updatedAtMs: rec.updatedAtMs,
                    removed: false
                )
                if !wasActive {
                    summary.listItemsAdded += 1
                }
            }
        }

        if !delta.progress.isEmpty {
            let progressResult = applyRemoteProgress(delta.progress)
            summary.progressUpdated = progressResult.updated
            summary.progressRemoved = progressResult.removed
        }

        if !hadRemoteListsOrItems && !delta.library.isEmpty {
            var existingListItemMediaKeys = Set<String>()
            existingListItemMediaKeys.reserveCapacity(listItems.count)
            for item in listItems.values {
                existingListItemMediaKeys.insert(WatchlistConstants.savedMetaKey(kind: item.kind, id: item.metaId))
            }

            var historyMediaKeys = Set<String>()
            var watchedMovieKeys = Set<String>()
            historyMediaKeys.reserveCapacity(history.count)
            for entry in history {
                let mediaKey = WatchlistConstants.savedMetaKey(kind: entry.meta.kind, id: entry.meta.id)
                historyMediaKeys.insert(mediaKey)
                if entry.watched {
                    watchedMovieKeys.insert(mediaKey)
                    watchedMovieKeys.insert(WatchlistConstants.savedMetaKey(kind: entry.meta.kind, id: entry.videoId))
                }
            }

            for rec in delta.library {
                guard !rec.removed,
                      !rec.kind.isEmpty,
                      rec.kind != "local",
                      !rec.metaId.isEmpty
                else {
                    continue
                }
                let colonKey = WatchlistConstants.savedMetaKey(kind: rec.kind, id: rec.metaId)
                if existingListItemMediaKeys.contains(colonKey) {
                    continue
                }
                let isSeries = rec.kind == "series" || rec.kind == "anime"
                let doubleColonKey = Self.libraryKey(kind: rec.kind, id: rec.metaId)
                let targetList: String
                if isSeries
                    && (historyMediaKeys.contains(colonKey)
                        || episodeNotifications.contains(doubleColonKey)
                        || episodeNotifications.contains(colonKey))
                {
                    targetList = WatchlistConstants.followingId
                } else if !isSeries && watchedMovieKeys.contains(colonKey) {
                    targetList = WatchlistConstants.favoritesId
                } else {
                    targetList = WatchlistConstants.watchLaterId
                }
                ensureRemoteSavedMeta(kind: rec.kind, metaId: rec.metaId, title: rec.title, poster: rec.poster)
                let key = WatchlistConstants.listItemKey(listId: targetList, kind: rec.kind, id: rec.metaId)
                listItems[key] = ListMembership(
                    listId: targetList,
                    kind: rec.kind,
                    metaId: rec.metaId,
                    addedAtMs: rec.updatedAtMs,
                    updatedAtMs: rec.updatedAtMs,
                    removed: false
                )
                existingListItemMediaKeys.insert(colonKey)
                summary.listItemsAdded += 1
            }
        }

        for rec in delta.releaseNotifications {
            guard !rec.kind.isEmpty,
                  rec.kind != "local",
                  !rec.metaId.isEmpty
            else {
                continue
            }
            let key = DigitalReleaseNotificationEngine.libraryKey(kind: rec.kind, id: rec.metaId)
            let legacyColonKey = WatchlistConstants.savedMetaKey(kind: rec.kind, id: rec.metaId)
            if let local = releaseNotificationStates[key], rec.updatedAtMs <= local.updatedAtMs {
                continue
            }
            let hasLegacyActiveWithoutState = releaseNotificationStates[key] == nil
                && (releaseNotifications.contains(key) || releaseNotifications.contains(legacyColonKey))
            if hasLegacyActiveWithoutState && rec.updatedAtMs == 0 && !rec.removed {
                releaseNotifications.remove(legacyColonKey)
                releaseNotifications.insert(key)
                if notifiedReleases.remove(legacyColonKey) != nil {
                    notifiedReleases.insert(key)
                }
                releaseNotificationStates[key] = ReleaseNotificationState(
                    kind: rec.kind,
                    metaId: rec.metaId,
                    updatedAtMs: 0,
                    removed: false
                )
                ensureRemoteSavedMeta(kind: rec.kind, metaId: rec.metaId, title: rec.title, poster: rec.poster)
                continue
            }

            if rec.removed {
                let removedCanonical = releaseNotifications.remove(key) != nil
                let removedLegacy = releaseNotifications.remove(legacyColonKey) != nil
                let wasActive = removedCanonical || removedLegacy
                notifiedReleases.remove(key)
                notifiedReleases.remove(legacyColonKey)
                releaseNotificationStates[key] = ReleaseNotificationState(
                    kind: rec.kind,
                    metaId: rec.metaId,
                    updatedAtMs: rec.updatedAtMs,
                    removed: true
                )
                orphanCandidates.insert(legacyColonKey)
                if wasActive {
                    summary.releaseNotificationsRemoved += 1
                }
            } else {
                ensureRemoteSavedMeta(kind: rec.kind, metaId: rec.metaId, title: rec.title, poster: rec.poster)
                let wasActive = releaseNotifications.contains(key) || releaseNotifications.contains(legacyColonKey)
                releaseNotifications.remove(legacyColonKey)
                releaseNotifications.insert(key)
                let removedNotifiedCanonical = notifiedReleases.remove(key) != nil
                let removedNotifiedLegacy = notifiedReleases.remove(legacyColonKey) != nil
                let wasNotified = removedNotifiedCanonical || removedNotifiedLegacy
                releaseNotificationStates[key] = ReleaseNotificationState(
                    kind: rec.kind,
                    metaId: rec.metaId,
                    updatedAtMs: rec.updatedAtMs,
                    removed: false
                )
                if !wasActive {
                    summary.releaseNotificationsAdded += 1
                } else if wasNotified {
                    summary.releaseNotificationsRearmed += 1
                }
            }
        }

        for record in delta.ratings {
            guard !record.kind.isEmpty, record.kind != "local", !record.metaId.isEmpty,
                  record.updatedAtMs > (ratings[record.key]?.updatedAtMs ?? -1) else { continue }
            ratings[record.key] = record
            if record.stars != nil {
                ensureRemoteSavedMeta(kind: record.kind, metaId: record.metaId, title: record.title, poster: record.poster)
            } else {
                orphanCandidates.insert(record.key)
            }
        }

        if !orphanCandidates.isEmpty {
            pruneSavedMetasIfOrphaned(candidates: orphanCandidates)
        }

        if delta.cursor > syncCursor {
            syncCursor = delta.cursor
        }

        if summary.progressUpdated > 0 || summary.listItemsAdded > 0 || summary.listItemsRemoved > 0 {
            resetMetadataHydrationAttempts()
        }

        return summary
    }

    private func pruneSavedMetasIfOrphaned(candidates: Set<String>) {
        guard !candidates.isEmpty else { return }
        var activeCustomListIds = Set<String>()
        for list in customLists where !list.removed {
            activeCustomListIds.insert(list.id)
        }
        var liveKeys = Set<String>()
        liveKeys.reserveCapacity(listItems.count)
        for item in listItems.values where !item.removed {
            if WatchlistConstants.isBuiltinListId(item.listId) || activeCustomListIds.contains(item.listId) {
                liveKeys.insert(WatchlistConstants.savedMetaKey(kind: item.kind, id: item.metaId))
            }
        }
        for colonKey in candidates {
            if liveKeys.contains(colonKey) || ratings[colonKey]?.stars != nil {
                continue
            }
            let doubleColonKey = colonKey.replacingOccurrences(of: ":", with: "::", options: [], range: colonKey.range(of: ":"))
            if episodeNotifications.contains(doubleColonKey)
                || episodeNotifications.contains(colonKey)
                || releaseNotifications.contains(doubleColonKey)
                || releaseNotifications.contains(colonKey)
            {
                continue
            }
            savedMetas.removeValue(forKey: colonKey)
        }
    }

    private func ensureRemoteSavedMeta(kind: String, metaId: String, title: String, poster: String?) {
        let key = WatchlistConstants.savedMetaKey(kind: kind, id: metaId)
        if let existing = savedMetas[key] {
            let merged = Self.mergeMeta(existing: existing, title: title, poster: poster)
            if merged != existing {
                savedMetas[key] = merged
            }
        } else {
            upsertSavedMeta(
                MediaMeta(
                    id: metaId,
                    kind: kind,
                    name: title.isEmpty ? metaId : title,
                    poster: Self.sanitizedPosterURL(poster)
                )
            )
        }
    }

    internal var currentSyncCursorForTesting: Int64 {
        syncCursor
    }

    internal var currentSyncDirtyStateForTesting: SyncDirtyState {
        syncDirty
    }

    internal var currentSyncDirtyInitializedForTesting: Bool {
        syncDirtyInitialized
    }

    internal func configureSyncSessionForTesting(
        serverURL: String,
        token: String,
        email: String = "test@example.com",
        accountId: String = "acc_test",
        cursor: Int64 = 0,
        lastSyncedAtMs: Int64? = nil,
        dirtyInitialized: Bool = false,
        dirty: SyncDirtyState = SyncDirtyState(),
        client: LumenfinSyncClient? = nil
    ) {
        syncServerURL = serverURL
        syncToken = token
        syncEmail = email
        syncAccountId = accountId
        syncCursor = cursor
        self.lastSyncedAtMs = lastSyncedAtMs
        syncDirtyInitialized = dirtyInitialized
        syncDirty = dirty
        cachedSyncClient = client
        cachedSyncClientURL = (try? Self.parseSyncBaseURL(serverURL).normalized) ?? serverURL
    }

    internal func setAddonsForTesting(_ newAddons: [Addon]) {
        addons = newAddons
    }

    private func makeSyncProgressRecord(
        from entry: WatchHistoryEntry,
        removed: Bool
    ) -> SyncProgressRecord {
        let saved = savedMeta(kind: entry.meta.kind, id: entry.meta.id)
        let durationMs: Int64
        if entry.watched && entry.durationSeconds <= 0 {
            durationMs = entry.runtimeMs(resolvedMeta: saved)
        } else {
            durationMs = Self.secondsToMilliseconds(entry.durationSeconds)
        }
        return SyncProgressRecord(
            kind: entry.meta.kind,
            metaId: entry.meta.id,
            videoId: entry.videoId,
            title: entry.meta.name,
            poster: entry.meta.poster?.absoluteString,
            positionMs: Self.secondsToMilliseconds(entry.positionSeconds),
            durationMs: durationMs,
            watched: entry.watched,
            timesWatched: entry.timesWatched,
            watchPeriods: removed ? nil : entry.watchPeriods,
            updatedAtMs: Self.epochMilliseconds(entry.updatedAt),
            removed: removed
        )
    }

    @discardableResult
    private func applyRemoteProgress(_ remote: [SyncProgressRecord]) -> (updated: Int, removed: Int) {
        guard !remote.isEmpty else { return (0, 0) }

        var remoteByKey: [String: SyncProgressRecord] = [:]
        remoteByKey.reserveCapacity(remote.count)
        for record in remote {
            let key = record.progressKey
            if let existing = remoteByKey[key] {
                if record.updatedAtMs >= existing.updatedAtMs {
                    remoteByKey[key] = record
                }
            } else {
                remoteByKey[key] = record
            }
        }

        var existingIndexByKey: [String: Int] = [:]
        existingIndexByKey.reserveCapacity(history.count)
        var richMetaByKey: [String: MediaMeta] = [:]
        richMetaByKey.reserveCapacity(savedMetas.count + history.count)

        for meta in savedMetas.values {
            richMetaByKey[Self.libraryKey(kind: meta.kind, id: meta.id)] = meta
        }
        for (index, entry) in history.enumerated() {
            let progressKey = SyncProgressRecord.progressKey(kind: entry.meta.kind, videoId: entry.videoId)
            if let prevIndex = existingIndexByKey[progressKey] {
                if entry.updatedAt >= history[prevIndex].updatedAt {
                    existingIndexByKey[progressKey] = index
                }
            } else {
                existingIndexByKey[progressKey] = index
            }
            let metaKey = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
            if let current = richMetaByKey[metaKey] {
                if entry.meta.videos.count > current.videos.count || (current.background == nil && entry.meta.background != nil) {
                    richMetaByKey[metaKey] = entry.meta
                }
            } else {
                richMetaByKey[metaKey] = entry.meta
            }
        }

        var updatedHistory = history
        var indicesToRemove = Set<Int>()
        var updatedCount = 0
        var removedCount = 0
        var didMutateHistory = false

        for (key, record) in remoteByKey {
            if let existingIndex = existingIndexByKey[key] {
                var existing = updatedHistory[existingIndex]
                let localUpdatedMs = Self.epochMilliseconds(existing.updatedAt)
                if record.updatedAtMs < localUpdatedMs {
                    continue
                }
                if record.removed {
                    pendingRemovedProgress[key] = record
                    indicesToRemove.insert(existingIndex)
                    removedCount += 1
                    didMutateHistory = true
                    continue
                }
                pendingRemovedProgress.removeValue(forKey: key)

                guard !record.kind.isEmpty,
                      record.kind != "local",
                      !record.metaId.isEmpty,
                      !record.videoId.isEmpty
                else {
                    continue
                }

                let unchanged = localUpdatedMs == record.updatedAtMs
                    && Self.secondsToMilliseconds(existing.positionSeconds) == record.positionMs
                    && Self.secondsToMilliseconds(existing.durationSeconds) == record.durationMs
                    && existing.watched == record.watched
                    && existing.timesWatched == record.timesWatched
                    && existing.watchPeriods == record.watchPeriods

                if unchanged {
                    continue
                }

                let positionSeconds = Double(record.positionMs) / 1000.0
                let durationSeconds = Double(record.durationMs) / 1000.0
                let updatedAt = Date(timeIntervalSince1970: Double(record.updatedAtMs) / 1000.0)
                let upgradedMeta = Self.mergeMeta(
                    existing: existing.meta,
                    title: record.title,
                    poster: record.poster
                )
                let parsedEpisode = Self.parseSeasonEpisode(from: record.videoId, metaId: record.metaId)
                let matchedVideo = upgradedMeta.videos.first(where: { $0.id == record.videoId })

                existing.meta = upgradedMeta
                existing.positionSeconds = positionSeconds
                existing.durationSeconds = durationSeconds
                existing.watched = record.watched
                existing.timesWatched = record.timesWatched
                existing.watchPeriods = record.watchPeriods
                existing.updatedAt = updatedAt
                existing.episodeTitle = existing.episodeTitle ?? matchedVideo?.title
                existing.episodeThumbnail = existing.resolvedEpisodeThumbnail ?? matchedVideo?.thumbnail
                existing.season = existing.season ?? matchedVideo?.season ?? parsedEpisode?.season
                existing.episode = existing.episode ?? matchedVideo?.episode ?? parsedEpisode?.episode
                existing.episodeRuntime = existing.episodeRuntime ?? matchedVideo?.runtime
                updatedHistory[existingIndex] = existing
                updatedCount += 1
                didMutateHistory = true
            } else {
                if let localTombstone = pendingRemovedProgress[key], record.updatedAtMs < localTombstone.updatedAtMs {
                    continue
                }
                if record.removed {
                    pendingRemovedProgress[key] = record
                    continue
                }
                pendingRemovedProgress.removeValue(forKey: key)

                guard !record.kind.isEmpty,
                      record.kind != "local",
                      !record.metaId.isEmpty,
                      !record.videoId.isEmpty
                else {
                    continue
                }

                let positionSeconds = Double(record.positionMs) / 1000.0
                let durationSeconds = Double(record.durationMs) / 1000.0
                let updatedAt = Date(timeIntervalSince1970: Double(record.updatedAtMs) / 1000.0)
                let metaKey = Self.libraryKey(kind: record.kind, id: record.metaId)
                let meta: MediaMeta
                if let existingMeta = richMetaByKey[metaKey] {
                    meta = Self.mergeMeta(
                        existing: existingMeta,
                        title: record.title,
                        poster: record.poster
                    )
                } else {
                    meta = MediaMeta(
                        id: record.metaId,
                        kind: record.kind,
                        name: record.title.isEmpty ? record.metaId : record.title,
                        poster: Self.sanitizedPosterURL(record.poster)
                    )
                }

                let matchedVideo = meta.videos.first(where: { $0.id == record.videoId })
                let parsedEpisode = Self.parseSeasonEpisode(from: record.videoId, metaId: record.metaId)

                updatedHistory.append(
                    WatchHistoryEntry(
                        meta: meta,
                        videoId: record.videoId,
                        episodeTitle: matchedVideo?.title,
                        episodeThumbnail: matchedVideo?.thumbnail,
                        season: matchedVideo?.season ?? parsedEpisode?.season,
                        episode: matchedVideo?.episode ?? parsedEpisode?.episode,
                        positionSeconds: positionSeconds,
                        durationSeconds: durationSeconds,
                        watched: record.watched,
                        timesWatched: record.timesWatched,
                        watchPeriods: record.watchPeriods,
                        episodeRuntime: matchedVideo?.runtime,
                        updatedAt: updatedAt,
                        bingeGroup: nil
                    )
                )
                updatedCount += 1
                didMutateHistory = true
            }
        }

        if didMutateHistory {
            if !indicesToRemove.isEmpty {
                updatedHistory = updatedHistory.enumerated().compactMap { index, entry in
                    indicesToRemove.contains(index) ? nil : entry
                }
            }
            updatedHistory.sort { $0.updatedAt > $1.updatedAt }
            history = updatedHistory
        }
        return (updatedCount, removedCount)
    }

    private func pushProgressIfNeeded(for entry: WatchHistoryEntry, immediate: Bool) {
        guard isSyncSignedIn else { return }
        let now = Date()
        if !immediate,
           let lastPush = lastProgressPushTimes[entry.id],
           now.timeIntervalSince(lastPush) < 30.0
        {
            return
        }
        lastProgressPushTimes[entry.id] = now
        let record = makeSyncProgressRecord(from: entry, removed: false)
        pushProgressRecordInBackground(record)
    }

    private func pushProgressRecordInBackground(_ record: SyncProgressRecord) {
        let ack = ackForProgressRecords([record])
        pushInBackground { client in
            try await client.pushProgress(record)
        } onResponse: { store, response in
            store.applySyncPushAck(ack, followupFullPush: false)
            if !response.applied, let remoteRecord = response.record {
                store.applyRemoteProgress([remoteRecord])
            }
        }
    }

    private static func isActiveListId(_ listId: String, customLists: [CustomList]) -> Bool {
        WatchlistConstants.isBuiltinListId(listId)
            || customLists.contains { $0.id == listId && !$0.removed }
    }

    nonisolated private static func upsertMetaIntoMap(_ savedMetas: inout [String: MediaMeta], meta: MediaMeta) {
        guard !meta.kind.isEmpty, meta.kind != "local", !meta.id.isEmpty else { return }
        let key = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
        if let existing = savedMetas[key] {
            savedMetas[key] = existing.mergedPreservingRicher(with: meta)
        } else {
            savedMetas[key] = meta
        }
    }

    private static func countSavedTitles(
        customLists: [CustomList],
        listItems: [String: ListMembership],
        localFiles: [MediaMeta]
    ) -> Int {
        var distinct = Set<String>()
        for item in listItems.values where !item.removed && isActiveListId(item.listId, customLists: customLists) {
            distinct.insert(WatchlistConstants.savedMetaKey(kind: item.kind, id: item.metaId))
        }
        return distinct.count + localFiles.count
    }

    public static func validateCustomListName(
        _ raw: String,
        customLists: [CustomList],
        excludeId: String?
    ) throws -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw CustomListError.emptyName
        }
        if trimmed.count > WatchlistConstants.customListNameMaxChars {
            throw CustomListError.nameTooLong(WatchlistConstants.customListNameMaxChars)
        }
        if trimmed.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) }) {
            throw CustomListError.controlCharacters
        }
        let lower = trimmed.lowercased()
        if WatchlistConstants.reservedListNames.contains(lower) {
            throw CustomListError.reservedName
        }
        let hasDuplicate = customLists.contains { list in
            !list.removed
                && (excludeId == nil || list.id != excludeId)
                && list.name.lowercased() == lower
        }
        if hasDuplicate {
            throw CustomListError.duplicateName
        }
        return trimmed
    }

    @discardableResult
    nonisolated public static func migrateLegacyLibraryFields(
        _ data: inout ProfileData,
        nowMs: Int64 = 0
    ) -> Bool {
        if data.libraryMigratedV2 && data.library.isEmpty {
            return false
        }
        let fallbackTs = nowMs > 0 ? nowMs : max(1, epochMilliseconds(Date()))
        let legacyItems = data.library
        data.library = []

        for meta in legacyItems {
            if meta.kind == "local" {
                if !data.localFiles.contains(where: { $0.kind == meta.kind && $0.id == meta.id }) {
                    data.localFiles.append(meta)
                }
                continue
            }
            guard !meta.kind.isEmpty, !meta.id.isEmpty else { continue }
            let doubleColonKey = libraryKey(kind: meta.kind, id: meta.id)
            let colonKey = WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id)
            let storedTs = data.libraryUpdatedAtMs[doubleColonKey] ?? data.libraryUpdatedAtMs[colonKey] ?? 0
            let ts = storedTs > 0 ? storedTs : fallbackTs

            let isSeries = meta.isCalendarSeries
            let targetList: String
            if isSeries
                && (data.history.contains { $0.meta.kind == meta.kind && $0.meta.id == meta.id }
                    || data.episodeNotifications.contains(doubleColonKey)
                    || data.episodeNotifications.contains(colonKey))
            {
                targetList = WatchlistConstants.followingId
            } else if !isSeries
                && data.history.contains(where: {
                    $0.watched
                        && $0.meta.kind == meta.kind
                        && ($0.videoId == meta.primaryVideoId || $0.meta.id == meta.id)
                })
            {
                targetList = WatchlistConstants.favoritesId
            } else {
                targetList = WatchlistConstants.watchLaterId
            }

            upsertMetaIntoMap(&data.savedMetas, meta: meta)
            let itemKey = WatchlistConstants.listItemKey(listId: targetList, kind: meta.kind, id: meta.id)
            if let existing = data.listItems[itemKey], existing.updatedAtMs >= ts {
                continue
            }
            data.listItems[itemKey] = ListMembership(
                listId: targetList,
                kind: meta.kind,
                metaId: meta.id,
                addedAtMs: ts,
                updatedAtMs: ts,
                removed: false
            )
        }

        data.libraryUpdatedAtMs = [:]
        data.libraryRemovedAtMs = [:]
        data.libraryMigratedV2 = true
        return true
    }

    private static func resolvedTimestampMs(_ nowMs: Int64?) -> Int64 {
        if let nowMs, nowMs > 0 {
            return nowMs
        }
        return max(1, epochMilliseconds(Date()))
    }

    nonisolated private static func splitNotificationKey(_ key: String) -> (kind: String, id: String)? {
        if let range = key.range(of: "::") {
            return (String(key[..<range.lowerBound]), String(key[range.upperBound...]))
        }
        if let idx = key.firstIndex(of: ":") {
            return (String(key[..<idx]), String(key[key.index(after: idx)...]))
        }
        return nil
    }

    nonisolated private static func releaseNotificationMetas(
        releaseNotifications: Set<String>,
        savedMetas: [String: MediaMeta],
        legacyLibrary: [MediaMeta],
        history: [WatchHistoryEntry]
    ) -> [MediaMeta] {
        var metas: [MediaMeta] = []
        var seen = Set<String>()
        for key in releaseNotifications {
            guard let parsed = splitNotificationKey(key) else { continue }
            let colonKey = WatchlistConstants.savedMetaKey(kind: parsed.kind, id: parsed.id)
            guard seen.insert(colonKey).inserted else { continue }
            if let saved = savedMetas[colonKey] {
                metas.append(saved)
            } else if let legacy = legacyLibrary.first(where: { $0.kind == parsed.kind && $0.id == parsed.id }) {
                metas.append(legacy)
            } else if let entry = history.first(where: { $0.meta.kind == parsed.kind && $0.meta.id == parsed.id }) {
                metas.append(entry.meta)
            }
        }
        return metas
    }

    private static func releasedEpisodes(for meta: MediaMeta, on today: CalendarYMD = .today()) -> [VideoEpisode] {
        let regular = meta.videos.filter { $0.season > 0 }
        let candidates = regular.isEmpty ? meta.videos : regular
        return releasedEpisodes(in: candidates, on: today)
    }

    private static func releasedEpisodes(in episodes: [VideoEpisode], on today: CalendarYMD = .today()) -> [VideoEpisode] {
        return episodes.filter { episode in
            guard let raw = episode.released, let date = CalendarYMD.parse(raw) else {
                return true
            }
            return date <= today
        }
    }

    private static func episodesBefore(_ target: VideoEpisode, in meta: MediaMeta) -> [VideoEpisode] {
        let candidates: [VideoEpisode]
        if target.season > 0 {
            candidates = meta.videos
                .filter { ep in
                    ep.season > 0
                        && (ep.season < target.season || (ep.season == target.season && ep.episode < target.episode))
                }
                .sorted { lhs, rhs in
                    if lhs.season != rhs.season { return lhs.season < rhs.season }
                    return lhs.episode < rhs.episode
                }
        } else {
            candidates = meta.videos
                .filter { ep in
                    ep.season == 0 && ep.episode < target.episode
                }
                .sorted { $0.episode < $1.episode }
        }
        return releasedEpisodes(in: candidates)
    }

    private static func replacingVideos(on meta: MediaMeta, with videos: [VideoEpisode]) -> MediaMeta {
        MediaMeta(
            id: meta.id,
            kind: meta.kind,
            name: meta.name,
            imdbId: meta.imdbId,
            poster: meta.poster,
            background: meta.background,
            logo: meta.logo,
            description: meta.description,
            year: meta.year,
            rating: meta.rating,
            genres: meta.genres,
            videos: videos,
            defaultVideo: meta.defaultVideo,
            runtime: meta.runtime,
            cast: meta.cast,
            castMembers: meta.castMembers,
            directors: meta.directors,
            posterShape: meta.posterShape,
            writers: meta.writers,
            awards: meta.awards,
            trailer: meta.trailer,
            trailers: meta.trailers,
            status: meta.status,
            released: meta.released,
            certification: meta.certification,
            country: meta.country,
            originalLanguage: meta.originalLanguage,
            details: meta.details
        )
    }

    private static func replacingDisplayMetadata(
        on meta: MediaMeta,
        name: String,
        poster: URL?,
        background: URL?
    ) -> MediaMeta {
        MediaMeta(
            id: meta.id,
            kind: meta.kind,
            name: name,
            imdbId: meta.imdbId,
            poster: poster,
            background: background,
            logo: meta.logo,
            description: meta.description,
            year: meta.year,
            rating: meta.rating,
            genres: meta.genres,
            videos: meta.videos,
            defaultVideo: meta.defaultVideo,
            runtime: meta.runtime,
            cast: meta.cast,
            castMembers: meta.castMembers,
            directors: meta.directors,
            posterShape: meta.posterShape,
            writers: meta.writers,
            awards: meta.awards,
            trailer: meta.trailer,
            trailers: meta.trailers,
            status: meta.status,
            released: meta.released,
            certification: meta.certification,
            country: meta.country,
            originalLanguage: meta.originalLanguage,
            details: meta.details
        )
    }

    nonisolated private static func libraryKey(kind: String, id: String) -> String {
        "\(kind)::\(id)"
    }

    private static func splitLibraryKey(_ key: String) -> (kind: String, id: String)? {
        guard let range = key.range(of: "::") else { return nil }
        return (String(key[..<range.lowerBound]), String(key[range.upperBound...]))
    }

    private static func parseSyncBaseURL(_ raw: String) throws -> (url: URL, normalized: String) {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let candidate = trimmed.isEmpty ? defaultSyncServerURL : trimmed
        let url = try LumenfinSyncClient.normalizeServerURL(candidate)
        return (url, url.absoluteString)
    }

    private static func sanitizedPosterURL(_ raw: String?) -> URL? {
        guard let trimmed = normalizedOptionalString(raw),
              let url = URL(string: trimmed),
              let scheme = url.scheme?.lowercased(),
              scheme == "https" || scheme == "http"
        else {
            return nil
        }
        return url
    }

    private static func preservingArtwork(_ primary: MediaMeta, fallback: MediaMeta?) -> MediaMeta {
        guard let fallback else { return primary }
        let resolvedName = primary.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? fallback.name
            : primary.name
        let resolvedPoster = primary.poster ?? fallback.poster
        let resolvedBackground = primary.background ?? fallback.background
        let resolvedLogo = primary.logo ?? fallback.logo
        let resolvedYear = primary.year ?? fallback.year
        let resolvedRating = primary.rating ?? fallback.rating
        let resolvedGenres = primary.genres.isEmpty ? fallback.genres : primary.genres
        let resolvedRuntime = primary.runtime ?? fallback.runtime
        let resolvedPosterShape = primary.posterShape ?? fallback.posterShape
        let resolvedDefaultVideo = primary.defaultVideo ?? fallback.defaultVideo
        let resolvedImdbId = primary.imdbId ?? fallback.imdbId

        if resolvedName == primary.name,
           resolvedImdbId == primary.imdbId,
           resolvedPoster == primary.poster,
           resolvedBackground == primary.background,
           resolvedLogo == primary.logo,
           resolvedYear == primary.year,
           resolvedRating == primary.rating,
           resolvedGenres == primary.genres,
           resolvedRuntime == primary.runtime,
           resolvedPosterShape == primary.posterShape,
           resolvedDefaultVideo == primary.defaultVideo
        {
            return primary
        }

        return MediaMeta(
            id: primary.id,
            kind: primary.kind,
            name: resolvedName,
            imdbId: resolvedImdbId,
            poster: resolvedPoster,
            background: resolvedBackground,
            logo: resolvedLogo,
            description: primary.description,
            year: resolvedYear,
            rating: resolvedRating,
            genres: resolvedGenres,
            videos: primary.videos,
            defaultVideo: resolvedDefaultVideo,
            runtime: resolvedRuntime,
            cast: primary.cast,
            castMembers: primary.castMembers,
            directors: primary.directors,
            posterShape: resolvedPosterShape,
            writers: primary.writers,
            awards: primary.awards,
            trailer: primary.trailer,
            trailers: primary.trailers,
            status: primary.status,
            released: primary.released,
            certification: primary.certification,
            country: primary.country,
            originalLanguage: primary.originalLanguage,
            details: primary.details
        )
    }

    private static func mergeMeta(existing: MediaMeta, title: String, poster: String?) -> MediaMeta {
        let resolvedName = existing.name.isEmpty && !title.isEmpty ? title : existing.name
        let resolvedPoster = existing.poster ?? sanitizedPosterURL(poster)
        if resolvedName == existing.name && resolvedPoster == existing.poster {
            return existing
        }
        return MediaMeta(
            id: existing.id,
            kind: existing.kind,
            name: resolvedName,
            imdbId: existing.imdbId,
            poster: resolvedPoster,
            background: existing.background,
            logo: existing.logo,
            description: existing.description,
            year: existing.year,
            rating: existing.rating,
            genres: existing.genres,
            videos: existing.videos,
            defaultVideo: existing.defaultVideo,
            runtime: existing.runtime,
            cast: existing.cast,
            castMembers: existing.castMembers,
            directors: existing.directors,
            posterShape: existing.posterShape,
            writers: existing.writers,
            awards: existing.awards,
            trailer: existing.trailer,
            trailers: existing.trailers,
            status: existing.status,
            released: existing.released,
            certification: existing.certification,
            country: existing.country,
            originalLanguage: existing.originalLanguage,
            details: existing.details
        )
    }

    private static func parseSeasonEpisode(from videoId: String, metaId: String) -> (season: Int, episode: Int)? {
        WatchHistoryEntry.parseSeasonEpisode(from: videoId, metaId: metaId)
    }

    private static func normalizedOptionalString(_ raw: String?) -> String? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty
        else {
            return nil
        }
        return trimmed
    }

    private static func secondsToMilliseconds(_ seconds: Double) -> Int64 {
        guard seconds.isFinite, seconds > 0 else { return 0 }
        let ms = (seconds * 1000.0).rounded()
        if ms >= Double(Int64.max) {
            return Int64.max
        }
        return Int64(ms)
    }

    nonisolated private static func epochMilliseconds(_ date: Date) -> Int64 {
        let ms = (date.timeIntervalSince1970 * 1000.0).rounded()
        guard ms.isFinite, ms > 0 else { return 0 }
        return Int64(min(ms, Double(Int64.max)))
    }

    nonisolated private static func sanitizeHistory(_ entries: [WatchHistoryEntry]) -> [WatchHistoryEntry] {
        var sanitized = entries
        for index in entries.indices {
            if !entries[index].positionSeconds.isFinite || entries[index].positionSeconds < 0 {
                sanitized[index].positionSeconds = 0
            }
            if !entries[index].durationSeconds.isFinite || entries[index].durationSeconds < 0 {
                sanitized[index].durationSeconds = 0
            }
            if entries[index].timesWatched < 0 {
                sanitized[index].timesWatched = 0
            }
            let slim = entries[index].meta.slimSummary()
            if slim != entries[index].meta {
                sanitized[index].meta = slim
            }
        }
        return sanitized
    }

    private func openExternalURL(_ url: URL) {
        #if canImport(UIKit)
        UIApplication.shared.open(url)
        #endif
    }

    nonisolated private static func makeProfileURL() -> URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return base
            .appendingPathComponent("Lumenfin", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
    }

    nonisolated private static func decodeMultiProfileStore(from data: Data) -> MultiProfileStoreData? {
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        if let multi = try? decoder.decode(MultiProfileStoreData.self, from: data) {
            return multi
        }
        if let legacy = try? decoder.decode(ProfileData.self, from: data) {
            return MultiProfileStoreData(
                activeProfileId: .main,
                profiles: [StoredProfile(meta: .mainDefault(), data: legacy)]
            )
        }
        return nil
    }

    private func resetDetailCache() {
        detailGeneration = UUID()
        previewStarts.removeAll()
        previewing.removeAll()
        detailPreviews.removeAll()
        detailService = DetailsEnrichmentService()
    }

    private func resetTransientProfileState() {
        resetDetailCache()
        addonClient = addonClient.isolatedClient()
        syncGeneration &+= 1
        releaseCheckGeneration &+= 1
        lastReleaseCheckAt = nil
        isCheckingReleaseNotifications = false
        syncPollTask?.cancel()
        syncPollTask = nil
        isSyncing = false
        syncPending = false
        syncPendingBackgroundPoll = true
        syncPendingPushLocal = false
        syncStatusMessage = nil
        syncErrorMessage = nil
        lastProgressPushTimes = [:]
        pendingRemovedProgress = [:]
        cachedSyncClient = nil
        cachedSyncClientURL = nil
        activePlayback = nil
        searchQuery = ""
        calendarLoading = false
        calendarError = nil
        calendarLastUpdated = nil
        calendarEpisodeCache = [:]
        seriesVideosCache = [:]
        cancelMetadataHydration()
    }

    private func scheduleSave() {
        pendingSaveTask?.cancel()
        pendingSaveTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(400))
            guard !Task.isCancelled, let self else { return }
            self.pendingSaveTask = nil
            self.saveProfile()
        }
    }

    public func flushPendingSave() {
        let hadPending = pendingSaveTask != nil
        pendingSaveTask?.cancel()
        pendingSaveTask = nil
        if hadPending {
            saveProfile()
        }
    }

    private func currentProfileData() -> ProfileData {
        let normalizedServer = (try? Self.parseSyncBaseURL(syncServerURL).normalized)
            ?? (syncServerURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? Self.defaultSyncServerURL
                : syncServerURL.trimmingCharacters(in: .whitespacesAndNewlines))
        return ProfileData(
            addons: addons,
            library: library,
            history: Self.sanitizeHistory(history),
            preferredPlayer: preferredPlayer,
            seekIntervalSeconds: seekIntervalSeconds,
            hdrMode: hdrMode,
            videoFillMode: videoFillMode,
            syncServerURL: normalizedServer,
            syncToken: syncToken,
            syncEmail: syncEmail,
            syncAccountId: syncAccountId,
            ratings: ratings,
            ratingsBackfilled: ratingsBackfilled,
            syncCursor: syncCursor,
            subtitleAppearance: subtitleAppearance,
            rememberedSeasons: rememberedSeasons,
            themeId: themeId,
            interfaceLanguage: interfaceLanguage,
            spotlightAutoplay: spotlightAutoplay,
            showSpotlight: showSpotlight,
            blurUnwatched: blurUnwatched,
            showPlayerClock: showPlayerClock,
            showPlayerStats: showPlayerStats,
            skipSegmentsEnabled: skipSegmentsEnabled,
            backgroundPlayEnabled: backgroundPlayEnabled,
            autoplayNextEpisode: autoplayNextEpisode,
            nextVideoCountdownSecs: nextVideoCountdownSecs,
            defaultPlaybackSpeed: defaultPlaybackSpeed,
            primaryAudioLanguage: primaryAudioLanguage,
            secondaryAudioLanguage: secondaryAudioLanguage,
            primarySubLanguage: primarySubLanguage,
            secondarySubLanguage: secondarySubLanguage,
            assStyling: assStyling,
            audioChannels: audioChannels,
            subtitleBackgroundColor: subtitleBackgroundColor,
            subtitleOutlineColor: subtitleOutlineColor,
            searchHistory: Array(searchHistory.prefix(Self.maxSearchHistoryCount)),
            episodeNotifications: episodeNotifications,
            notifiedEpisodes: notifiedEpisodes,
            releaseNotifications: releaseNotifications,
            notifiedReleases: notifiedReleases,
            releaseNotificationStates: releaseNotificationStates,
            libraryUpdatedAtMs: libraryUpdatedAtMs,
            libraryRemovedAtMs: libraryRemovedAtMs,
            customLists: customLists,
            listItems: listItems,
            savedMetas: savedMetas,
            localFiles: localFiles,
            libraryMigratedV2: libraryMigratedV2,
            lastSyncedAtMs: lastSyncedAtMs,
            syncDirtyInitialized: syncDirtyInitialized,
            syncDirty: syncDirty
        )
    }

    private func syncActiveProfileIntoStore() {
        let snapshot = currentProfileData()
        if let index = profiles.firstIndex(where: { $0.id == activeProfileId }) {
            profiles[index].data = snapshot
        } else {
            let fallbackMeta = ProfileMeta.mainDefault()
            activeProfileId = fallbackMeta.id
            profiles.insert(StoredProfile(meta: fallbackMeta, data: snapshot), at: 0)
        }
    }

    private func applyProfileData(_ profile: ProfileData, preserveGlobalTheme: Bool = false) {
        let previousLoaded = hasLoadedProfile
        hasLoadedProfile = false
        defer { hasLoadedProfile = previousLoaded }

        addons = profile.addons
        library = profile.library
        customLists = profile.customLists
        listItems = profile.listItems
        savedMetas = profile.savedMetas
        localFiles = profile.localFiles
        libraryMigratedV2 = profile.libraryMigratedV2
        seriesVideosCache = [:]
        for entry in profile.history where !entry.meta.videos.isEmpty {
            recordSeriesVideos(for: entry.meta)
        }
        var sanitizedHistory = Self.sanitizeHistory(profile.history).sorted { $0.updatedAt > $1.updatedAt }
        for index in sanitizedHistory.indices {
            let entry = sanitizedHistory[index]
            if !entry.watched,
               WatchCompletionPolicy.shouldMarkWatched(
                   positionSeconds: entry.positionSeconds,
                   durationSeconds: entry.durationSeconds,
                   isSeriesEpisode: entry.isSeriesEpisode,
                   ended: false
               )
            {
                sanitizedHistory[index].watched = true
                sanitizedHistory[index].timesWatched = max(entry.timesWatched, 1)
            }
        }
        history = sanitizedHistory
        preferredPlayer = profile.preferredPlayer
        seekIntervalSeconds = profile.seekIntervalSeconds
        hdrMode = profile.hdrMode
        videoFillMode = profile.videoFillMode
        subtitleAppearance = profile.subtitleAppearance

        var sanitizedSeasons: [String: Int] = [:]
        for (rawKey, season) in profile.rememberedSeasons {
            let key = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !key.isEmpty, season >= 0 else { continue }
            sanitizedSeasons[key] = season
        }
        rememberedSeasons = sanitizedSeasons

        let trimmedServer = profile.syncServerURL.trimmingCharacters(in: .whitespacesAndNewlines)
        syncServerURL = trimmedServer.isEmpty ? Self.defaultSyncServerURL : trimmedServer
        syncToken = Self.normalizedOptionalString(profile.syncToken)
        syncEmail = Self.normalizedOptionalString(profile.syncEmail)
        syncAccountId = Self.normalizedOptionalString(profile.syncAccountId)
        ratings = profile.ratings
        ratingsBackfilled = profile.ratingsBackfilled
        syncCursor = max(0, profile.syncCursor)
        syncDirtyInitialized = profile.syncDirtyInitialized
        syncDirty = profile.syncDirty

        if !preserveGlobalTheme {
            themeId = profile.themeId
            interfaceLanguage = profile.interfaceLanguage
            spotlightAutoplay = profile.spotlightAutoplay
        }
        showSpotlight = profile.showSpotlight
        blurUnwatched = profile.blurUnwatched
        showPlayerClock = profile.showPlayerClock
        showPlayerStats = profile.showPlayerStats
        skipSegmentsEnabled = profile.skipSegmentsEnabled
        backgroundPlayEnabled = profile.backgroundPlayEnabled
        autoplayNextEpisode = profile.autoplayNextEpisode
        nextVideoCountdownSecs = profile.nextVideoCountdownSecs
        defaultPlaybackSpeed = profile.defaultPlaybackSpeed.isFinite && profile.defaultPlaybackSpeed > 0
            ? profile.defaultPlaybackSpeed
            : 1.0
        primaryAudioLanguage = profile.primaryAudioLanguage
        secondaryAudioLanguage = profile.secondaryAudioLanguage
        primarySubLanguage = profile.primarySubLanguage
        secondarySubLanguage = profile.secondarySubLanguage
        assStyling = profile.assStyling
        audioChannels = profile.audioChannels
        subtitleBackgroundColor = profile.subtitleBackgroundColor
        subtitleOutlineColor = profile.subtitleOutlineColor

        var dedupedSearch: [String] = []
        for raw in profile.searchHistory {
            let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { continue }
            if !dedupedSearch.contains(where: { $0.caseInsensitiveCompare(trimmed) == .orderedSame }) {
                dedupedSearch.append(trimmed)
                if dedupedSearch.count >= Self.maxSearchHistoryCount { break }
            }
        }
        searchHistory = dedupedSearch
        episodeNotifications = profile.episodeNotifications
        notifiedEpisodes = profile.notifiedEpisodes
        releaseNotifications = profile.releaseNotifications
        notifiedReleases = profile.notifiedReleases
        releaseNotificationStates = profile.releaseNotificationStates

        libraryUpdatedAtMs = profile.libraryUpdatedAtMs
        libraryRemovedAtMs = profile.libraryRemovedAtMs
        lastSyncedAtMs = profile.lastSyncedAtMs
        if let ms = profile.lastSyncedAtMs, ms > 0 {
            lastSyncDate = Date(timeIntervalSince1970: Double(ms) / 1000.0)
        } else {
            lastSyncDate = nil
        }
    }

    private func loadProfile() {
        let defaultStored = StoredProfile(meta: .mainDefault(), data: ProfileData())

        guard let data = try? Data(contentsOf: profileURL) else {
            profiles = [defaultStored]
            activeProfileId = .main
            lockState = ProfileLockState.initial(for: defaultStored.meta)
            return
        }

        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601

        if let multi = try? decoder.decode(MultiProfileStoreData.self, from: data) {
            var loadedProfiles: [StoredProfile] = []
            var seenIds = Set<ProfileId>()
            var rawHistoryVideosByProfile: [ProfileId: [MediaMeta]] = [:]
            let migrationNowMs = max(1, Self.epochMilliseconds(Date()))
            var didMigrateAny = false
            for var stored in multi.profiles {
                guard seenIds.insert(stored.meta.id).inserted else { continue }
                if let hash = stored.meta.pinHash, (try? hash.validateFormat()) == nil {
                    stored.meta.pinHash = nil
                }
                let richHistoryMetas = stored.data.history.map(\.meta).filter { !$0.videos.isEmpty }
                if !richHistoryMetas.isEmpty {
                    rawHistoryVideosByProfile[stored.meta.id] = richHistoryMetas
                }
                stored.data.history = Self.sanitizeHistory(stored.data.history)
                if Self.migrateLegacyLibraryFields(&stored.data, nowMs: migrationNowMs) {
                    didMigrateAny = true
                }
                loadedProfiles.append(stored)
            }
            if loadedProfiles.isEmpty {
                loadedProfiles = [defaultStored]
            }
            if !loadedProfiles.contains(where: { $0.meta.isAdmin }) {
                loadedProfiles[0].meta.isAdmin = true
            }

            let resolvedActiveId = loadedProfiles.contains(where: { $0.id == multi.activeProfileId })
                ? multi.activeProfileId
                : loadedProfiles[0].id

            profiles = loadedProfiles
            activeProfileId = resolvedActiveId

            let activeStored = loadedProfiles.first(where: { $0.id == resolvedActiveId }) ?? loadedProfiles[0]
            applyProfileData(activeStored.data)
            for meta in rawHistoryVideosByProfile[resolvedActiveId] ?? [] {
                recordSeriesVideos(for: meta)
            }
            themeId = multi.themeId
            interfaceLanguage = multi.interfaceLanguage
            spotlightAutoplay = multi.spotlightAutoplay
            lockState = ProfileLockState.initial(for: activeStored.meta)
            if didMigrateAny {
                saveProfile()
            }
            return
        }

        if var legacy = try? decoder.decode(ProfileData.self, from: data) {
            let migrationNowMs = max(1, Self.epochMilliseconds(Date()))
            let richHistoryMetas = legacy.history.map(\.meta).filter { !$0.videos.isEmpty }
            legacy.history = Self.sanitizeHistory(legacy.history)
            let didMigrate = Self.migrateLegacyLibraryFields(&legacy, nowMs: migrationNowMs)
            let migrated = StoredProfile(meta: .mainDefault(), data: legacy)
            profiles = [migrated]
            activeProfileId = .main
            applyProfileData(legacy)
            for meta in richHistoryMetas {
                recordSeriesVideos(for: meta)
            }
            lockState = ProfileLockState.initial(for: migrated.meta)
            if didMigrate {
                saveProfile()
            }
            return
        }

        profiles = [defaultStored]
        activeProfileId = .main
        lockState = ProfileLockState.initial(for: defaultStored.meta)
    }

    nonisolated private static func validateStoreData(_ storeData: MultiProfileStoreData) throws {
        guard !storeData.profiles.isEmpty else {
            throw AppStoreProfileError.invalidPersistenceData("Profiles list cannot be empty.")
        }
        var seenIds = Set<ProfileId>()
        var hasAdmin = false
        for stored in storeData.profiles {
            _ = try ProfileId.parse(stored.meta.id.rawValue)
            guard seenIds.insert(stored.meta.id).inserted else {
                throw AppStoreProfileError.invalidPersistenceData("Duplicate profile ID: \(stored.meta.id.rawValue)")
            }
            if stored.meta.isAdmin {
                hasAdmin = true
            }
            if let pinHash = stored.meta.pinHash {
                try pinHash.validateFormat()
            }
            for entry in stored.data.history {
                guard entry.positionSeconds.isFinite, entry.positionSeconds >= 0,
                      entry.durationSeconds.isFinite, entry.durationSeconds >= 0
                else {
                    throw AppStoreProfileError.invalidPersistenceData("History entry contains invalid position or duration.")
                }
            }
        }
        guard hasAdmin else {
            throw AppStoreProfileError.invalidPersistenceData("At least one admin profile is required.")
        }
        guard seenIds.contains(storeData.activeProfileId) else {
            throw AppStoreProfileError.invalidPersistenceData("Active profile ID is missing from profiles list.")
        }
    }

    nonisolated private static let profileWriter = DispatchQueue(label: "com.juanix.lumenfin.profile-writer", qos: .utility)

    private func saveProfile() {
        pendingSaveTask?.cancel()
        pendingSaveTask = nil

        let activeSnapshot = currentProfileData()
        var snapshotProfiles = profiles
        if let index = snapshotProfiles.firstIndex(where: { $0.id == activeProfileId }) {
            snapshotProfiles[index].data = activeSnapshot
        } else {
            let fallbackMeta = ProfileMeta.mainDefault()
            activeProfileId = fallbackMeta.id
            let fallback = StoredProfile(meta: fallbackMeta, data: activeSnapshot)
            profiles.insert(fallback, at: 0)
            snapshotProfiles.insert(fallback, at: 0)
        }

        let storeData = MultiProfileStoreData(
            activeProfileId: activeProfileId,
            profiles: snapshotProfiles,
            themeId: themeId,
            interfaceLanguage: interfaceLanguage,
            spotlightAutoplay: spotlightAutoplay
        )

        #if canImport(UIKit)
        let backgroundTask = BackgroundTaskHandle(name: "LumenfinProfileSave")
        #endif

        Self.profileWriter.async { [profileURL] in
            Self.writeProfile(storeData, to: profileURL)
            #if canImport(UIKit)
            backgroundTask.end()
            #endif
        }
    }

    nonisolated private static func writeProfile(_ snapshot: MultiProfileStoreData, to profileURL: URL) {
        var storeData = snapshot
        for index in storeData.profiles.indices {
            storeData.profiles[index].data.history = sanitizeHistory(snapshot.profiles[index].data.history)
        }
        guard (try? Self.validateStoreData(storeData)) != nil else { return }

        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(storeData) else { return }
        let directory = profileURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try? data.write(to: profileURL, options: .atomic)
    }
}
