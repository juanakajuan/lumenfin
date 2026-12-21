import Foundation
import Observation
#if canImport(UIKit)
import UIKit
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

@MainActor
@Observable
public final class AppStore {
    public static let defaultSyncServerURL = "https://lumenfin-sync.juanix.workers.dev"
    public static let coreCinemetaManifestId = "com.linvo.cinemeta"
    private static let maxSearchHistoryCount = 12

    // MARK: - Multi-Profile & Lock State

    public private(set) var profiles: [StoredProfile] = [StoredProfile(meta: .mainDefault())]
    public private(set) var activeProfileId: ProfileId = .main
    public private(set) var lockState: ProfileLockState = .unlocked(lastActivity: Date())

    public var activeProfile: ProfileMeta {
        profiles.first(where: { $0.id == activeProfileId })?.meta
            ?? profiles.first?.meta
            ?? .mainDefault()
    }

    // MARK: - Active Profile Collections

    public private(set) var addons: [Addon] = [] {
        didSet {
            discoverCacheDirty = true
        }
    }
    public private(set) var library: [MediaMeta] = [] {
        didSet {
            libraryIndexDirty = true
        }
    }
    public private(set) var history: [WatchHistoryEntry] = [] {
        didSet {
            historyIndexDirty = true
        }
    }
    public private(set) var searchHistory: [String] = []
    public private(set) var rememberedSeasons: [String: Int] = [:]

    // MARK: - Playback & Appearance Settings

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

    public var subtitleScale: Double = 1.0 {
        didSet {
            if hasLoadedProfile, abs(subtitleScale - oldValue) > 0.001 {
                scheduleSave()
            }
        }
    }

    public var subtitleOffset: Int = 95 {
        didSet {
            if hasLoadedProfile, subtitleOffset != oldValue {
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
            if hasLoadedProfile, themeId != oldValue {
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
    // MARK: - Accounts & Sync State

    public private(set) var stremioEmail: String?
    public var isStremioLinked: Bool { stremioAuthKey != nil }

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

    // MARK: - Board, Search, Calendar & Playback UI State

    public private(set) var boardRails: [CatalogRail] = []
    public private(set) var featuredMeta: MediaMeta?
    public private(set) var isLoadingBoard: Bool = false
    public var boardError: String?

    public var searchQuery: String = ""
    public var searchKindFilter: String = "all"
    public private(set) var searchResults: [MediaMeta] = []
    public private(set) var isSearching: Bool = false
    public var searchError: String?

    public private(set) var calendarLoading: Bool = false
    public var calendarError: String?
    public private(set) var calendarLastUpdated: Date?

    public var activePlayback: PlaybackSession?

    public private(set) var isInstallingAddon: Bool = false
    public var addonStatusMessage: String?
    public var addonErrorMessage: String?

    private var stremioAuthKey: String?
    private var syncToken: String?
    private var syncAccountId: String?
    private var syncCursor: Int64 = 0

    @ObservationIgnored internal let stremioClient: StremioClient
    @ObservationIgnored private let accountClient: StremioAccountClient
    @ObservationIgnored private let profileURL: URL
    @ObservationIgnored private var hasLoadedProfile: Bool = false
    @ObservationIgnored private var cachedSyncClient: LumenfinSyncClient?
    @ObservationIgnored private var cachedSyncClientURL: String?
    @ObservationIgnored private var syncPollTask: Task<Void, Never>?
    @ObservationIgnored private var pendingSaveTask: Task<Void, Never>?
    @ObservationIgnored private var syncGeneration: UInt64 = 0
    @ObservationIgnored private var lastProgressPushTimes: [String: Date] = [:]
    @ObservationIgnored private var pendingRemovedProgress: [String: SyncProgressRecord] = [:]
    @ObservationIgnored private var libraryUpdatedAtMs: [String: Int64] = [:]
    @ObservationIgnored private var libraryRemovedAtMs: [String: Int64] = [:]
    @ObservationIgnored private var lastActivityDate: Date = Date()

    // Derived O(1) lookup indices (rebuilt lazily when library/history/addons mutate).
    @ObservationIgnored private var libraryIndexDirty: Bool = true
    @ObservationIgnored private var cachedLibraryKeySet: Set<String> = []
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

    public init() {
        self.stremioClient = StremioClient()
        self.accountClient = StremioAccountClient()
        self.profileURL = Self.makeProfileURL()
        loadProfile()
        self.hasLoadedProfile = true
    }

    internal init(profileURL: URL) {
        self.stremioClient = StremioClient()
        self.accountClient = StremioAccountClient()
        self.profileURL = profileURL
        loadProfile()
        self.hasLoadedProfile = true
    }

    // MARK: - Multi-Profile Management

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
                libraryCount: library.count,
                historyCount: history.count,
                addonCount: addons.count
            )
        }
        guard let stored = profiles.first(where: { $0.id == id }) else {
            return ProfileCounts(libraryCount: 0, historyCount: 0, addonCount: 0)
        }
        return ProfileCounts(
            libraryCount: stored.data.library.count,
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

    // MARK: - PIN Lock State Machine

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

    public func recordUserActivity() {
        guard !lockState.isLocked else { return }
        lastActivityDate = Date()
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

    // MARK: - Search History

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

    // MARK: - Bootstrap & Board

    public func bootstrap() async {
        if addons.isEmpty {
            do {
                let cinemeta = try await stremioClient.installAddon(
                    from: StremioClient.defaultCinemetaManifestURL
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
            featuredMeta = nil
            return
        }

        let client = stremioClient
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
                            catalogId: target.catalog.id,
                            genres: target.catalog.genres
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

        let allItems = rails.flatMap(\.items)
        featuredMeta = allItems.first(where: { $0.background != nil })
            ?? allItems.first(where: { $0.poster != nil })
            ?? allItems.first
    }

    // MARK: - Discover

    private func ensureDiscoverCache() {
        // Touch observed `addons` so SwiftUI registers observation dependency.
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

        return try await stremioClient.fetchCatalog(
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

    // MARK: - Search

    public func performSearch() async {
        let query = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else {
            searchResults = []
            searchError = nil
            isSearching = false
            return
        }

        isSearching = true
        searchError = nil
        defer { isSearching = false }

        let kindFilter = searchKindFilter
        var targets: [(index: Int, addon: Addon, catalog: AddonCatalog)] = []
        for addon in addons {
            for catalog in addon.catalogs where catalog.search {
                if kindFilter != "all" && catalog.kind != kindFilter {
                    continue
                }
                targets.append((targets.count, addon, catalog))
            }
        }

        guard !targets.isEmpty else {
            searchResults = []
            return
        }

        let client = stremioClient
        var batches: [(index: Int, items: [MediaMeta])] = []
        var firstError: String?

        await withTaskGroup(of: (Int, Result<[MediaMeta], any Error>).self) { group in
            for target in targets {
                group.addTask {
                    do {
                        let items = try await client.fetchCatalog(
                            addon: target.addon,
                            catalog: target.catalog,
                            search: query
                        )
                        return (target.index, .success(items))
                    } catch {
                        return (target.index, .failure(error))
                    }
                }
            }

            for await (index, outcome) in group {
                switch outcome {
                case .success(let items):
                    batches.append((index, items))
                case .failure(let error):
                    if firstError == nil {
                        firstError = error.localizedDescription
                    }
                }
            }
        }

        batches.sort { $0.index < $1.index }

        var seen = Set<String>()
        var deduped: [MediaMeta] = []
        for batch in batches {
            for item in batch.items {
                if kindFilter != "all" && item.kind != kindFilter {
                    continue
                }
                let key = "\(item.kind)::\(item.id)"
                if seen.insert(key).inserted {
                    deduped.append(item)
                }
            }
        }

        searchResults = deduped
        if deduped.isEmpty, let firstError {
            searchError = firstError
        }
    }

    // MARK: - Meta & Streams

    public func fetchFullMeta(for meta: MediaMeta) async throws -> MediaMeta {
        let supportingAddons = addons.filter {
            $0.supports(resource: "meta", kind: meta.kind, id: meta.id)
        }
        var primary: MediaMeta?
        for addon in supportingAddons {
            guard let full = try? await stremioClient.fetchMeta(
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
            enrichHistoryMetadata(with: resolved)
            return resolved
        }
        return meta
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

    /// Backfills episode preview thumbnails, episode titles, and widescreen backdrops
    /// onto slim or synced Continue Watching entries so cards show episode stills instead of posters.
    public func hydrateContinueWatchingMetadataIfNeeded() async {
        let entries = continueWatchingEntries
        guard !entries.isEmpty else { return }

        // First apply any already-loaded library metadata without network calls.
        let libraryByKey = Dictionary(
            library.map { (Self.libraryKey(kind: $0.kind, id: $0.id), $0) },
            uniquingKeysWith: { first, _ in first }
        )
        var libraryMetasToApply: [MediaMeta] = []
        var seenLibraryKeys = Set<String>()
        for entry in entries where entry.needsContinueWatchingMetadataHydration {
            let key = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
            if seenLibraryKeys.insert(key).inserted,
               let libMeta = libraryByKey[key],
               !libMeta.videos.isEmpty || libMeta.background != nil
            {
                libraryMetasToApply.append(libMeta)
            }
        }
        if !libraryMetasToApply.isEmpty {
            enrichHistoryMetadata(with: libraryMetasToApply)
        }

        // Now fetch full meta for any Continue Watching titles still missing episode stills/backdrops.
        let remainingEntries = continueWatchingEntries
        var metasToFetchByKey: [String: MediaMeta] = [:]
        var newlyAttemptedKeys: [String] = []
        for entry in remainingEntries where entry.needsContinueWatchingMetadataHydration {
            guard !attemptedContinueWatchingHydrationKeys.contains(entry.id) else { continue }
            newlyAttemptedKeys.append(entry.id)
            let mediaKey = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
            if metasToFetchByKey[mediaKey] == nil {
                metasToFetchByKey[mediaKey] = entry.meta
            }
        }

        guard !metasToFetchByKey.isEmpty else { return }
        for key in newlyAttemptedKeys {
            attemptedContinueWatchingHydrationKeys.insert(key)
        }

        let addonsSnapshot = addons
        let client = stremioClient
        let targets = Array(metasToFetchByKey.values)
        var fetchedMetas: [MediaMeta] = []

        await withTaskGroup(of: MediaMeta?.self) { group in
            for targetMeta in targets {
                let supporting = addonsSnapshot.filter {
                    $0.supports(resource: "meta", kind: targetMeta.kind, id: targetMeta.id)
                }
                guard !supporting.isEmpty else { continue }
                group.addTask {
                    for addon in supporting {
                        if let full = try? await client.fetchMeta(
                            addon: addon,
                            kind: targetMeta.kind,
                            id: targetMeta.id
                        ) {
                            return full
                        }
                    }
                    return nil
                }
            }

            for await result in group {
                if let full = result {
                    fetchedMetas.append(full)
                }
            }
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
            }

            updatedHistory[index] = entry
        }

        if didChange {
            history = updatedHistory
            scheduleSave()
        }
    }

    public func fetchStreams(kind: String, videoId: String) async throws -> [StreamSource] {
        let supportingAddons = addons.enumerated().filter { _, addon in
            addon.supports(resource: "stream", kind: kind, id: videoId)
        }
        guard !supportingAddons.isEmpty else {
            return []
        }

        let client = stremioClient
        var batches: [(index: Int, streams: [StreamSource])] = []
        var firstError: (any Error)?

        await withTaskGroup(of: (Int, Result<[StreamSource], any Error>).self) { group in
            for (index, addon) in supportingAddons {
                group.addTask {
                    do {
                        let streams = try await client.fetchStreams(
                            addon: addon,
                            kind: kind,
                            videoId: videoId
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

        let client = stremioClient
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

    // MARK: - Add-ons & Directory

    public func isCoreAddon(_ addon: Addon) -> Bool {
        addon.manifestId.caseInsensitiveCompare(Self.coreCinemetaManifestId) == .orderedSame
            || addon.url.absoluteString.caseInsensitiveCompare(StremioClient.defaultCinemetaManifestURL) == .orderedSame
    }

    public func fetchAddonDirectory(official: Bool) async throws -> [AddonListing] {
        try await stremioClient.fetchAddonDirectory(official: official)
    }

    public func refreshAddon(id: String) async throws {
        guard let index = addons.firstIndex(where: { $0.id == id || $0.manifestId == id }) else {
            throw AppStoreProfileError.addonNotFound
        }
        let target = addons[index]
        let refreshed = try await stremioClient.installAddon(from: target.url.absoluteString)
        if let currentIndex = addons.firstIndex(where: { $0.url == target.url }) {
            addons[currentIndex] = refreshed
        } else {
            addons.append(refreshed)
        }
        addonStatusMessage = "Refreshed \(refreshed.name)."
        addonErrorMessage = nil
        attemptedContinueWatchingHydrationKeys.removeAll()
        saveProfile()
        await refreshBoard()
    }

    public func installAddon(from rawInput: String) async {
        isInstallingAddon = true
        addonStatusMessage = nil
        addonErrorMessage = nil
        defer { isInstallingAddon = false }

        do {
            let addon = try await stremioClient.installAddon(from: rawInput)
            if let existingIndex = addons.firstIndex(where: { $0.url == addon.url }) {
                addons[existingIndex] = addon
                addonStatusMessage = "Updated \(addon.name)."
            } else {
                addons.append(addon)
                addonStatusMessage = "Installed \(addon.name)."
            }
            attemptedContinueWatchingHydrationKeys.removeAll()
            saveProfile()
            await refreshBoard()
        } catch {
            addonErrorMessage = error.localizedDescription
        }
    }

    public func removeAddon(_ addon: Addon) {
        guard !isCoreAddon(addon) else { return }
        addons.removeAll { $0.id == addon.id }
        attemptedContinueWatchingHydrationKeys.removeAll()
        saveProfile()
        Task { [weak self] in
            await self?.refreshBoard()
        }
    }

    // MARK: - Calendar

    public func refreshCalendar() async {
        guard !calendarLoading else { return }
        calendarLoading = true
        calendarError = nil
        defer { calendarLoading = false }

        let report = await CalendarEngine.fetchLibrarySeriesMetas(
            library: library,
            addons: addons,
            client: stremioClient
        )

        var updatedLibrary = library
        var didUpdate = false
        for item in report.updated {
            if let idx = updatedLibrary.firstIndex(where: { $0.kind == item.kind && $0.id == item.id }) {
                let current = updatedLibrary[idx]
                if current.videos != item.videos {
                    updatedLibrary[idx] = Self.replacingVideos(on: current, with: item.videos)
                    didUpdate = true
                }
            }
        }

        if didUpdate {
            library = updatedLibrary
            scheduleSave()
        }

        if report.attempted > 0 && report.updated.isEmpty && report.failed == report.attempted {
            calendarError = "Could not refresh episode schedules from installed add-ons."
        }
        calendarLastUpdated = Date()
    }

    public func monthCalendarEpisodes(year: Int, month: Int) -> [Int: [CalendarEpisode]] {
        CalendarEngine.collectMonthEpisodes(
            library: library,
            history: history,
            year: year,
            month: month
        )
    }

    public func upcomingAndRecentCalendarEpisodes(
        windowDays: Int = 14
    ) -> (upcoming: [CalendarEpisode], recent: [CalendarEpisode]) {
        CalendarEngine.collectUpcomingAndRecent(
            library: library,
            history: history,
            windowDays: windowDays
        )
    }

    // MARK: - Library

    private func ensureLibraryIndex() {
        let currentLibrary = library
        guard libraryIndexDirty else { return }
        libraryIndexDirty = false
        var keys = Set<String>()
        keys.reserveCapacity(currentLibrary.count)
        for meta in currentLibrary {
            keys.insert(Self.libraryKey(kind: meta.kind, id: meta.id))
        }
        cachedLibraryKeySet = keys
    }

    public func isInLibrary(_ meta: MediaMeta) -> Bool {
        ensureLibraryIndex()
        return cachedLibraryKeySet.contains(Self.libraryKey(kind: meta.kind, id: meta.id))
    }

    public func toggleLibrary(_ meta: MediaMeta) {
        let key = Self.libraryKey(kind: meta.kind, id: meta.id)
        let nowMs = Self.epochMilliseconds(Date())
        let removed: Bool
        if let index = library.firstIndex(where: { $0.kind == meta.kind && $0.id == meta.id }) {
            library.remove(at: index)
            libraryUpdatedAtMs.removeValue(forKey: key)
            libraryRemovedAtMs[key] = nowMs
            removed = true
        } else {
            library.insert(meta, at: 0)
            libraryUpdatedAtMs[key] = nowMs
            libraryRemovedAtMs.removeValue(forKey: key)
            removed = false
        }
        saveProfile()

        guard isSyncSignedIn else { return }
        let record = SyncLibraryRecord(
            kind: meta.kind,
            metaId: meta.id,
            title: meta.name,
            poster: meta.poster?.absoluteString,
            removed: removed,
            updatedAtMs: nowMs
        )
        pushLibraryRecordsInBackground([record])
    }

    public func sortedLibrary(kindFilter: String?, sort: LibrarySort) -> [MediaMeta] {
        let trimmedFilter = kindFilter?.trimmingCharacters(in: .whitespacesAndNewlines)
        let filtered: [MediaMeta]
        if let trimmedFilter, !trimmedFilter.isEmpty, trimmedFilter.lowercased() != "all" {
            filtered = library.filter { $0.kind == trimmedFilter }
        } else {
            filtered = library
        }

        guard filtered.count > 1 else { return filtered }

        switch sort {
        case .name, .nameReverse:
            let order: ComparisonResult = sort == .name ? .orderedAscending : .orderedDescending
            return filtered.sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == order }

        case .lastAdded:
            return filtered.map { meta in
                let key = Self.libraryKey(kind: meta.kind, id: meta.id)
                return (meta: meta, added: libraryUpdatedAtMs[key] ?? 0)
            }.sorted { $0.added > $1.added }.map(\.meta)

        case .timesWatched:
            var counts: [String: Int] = [:]
            for entry in history {
                let key = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
                counts[key, default: 0] += entry.timesWatched
            }
            return filtered.map { meta in
                let key = Self.libraryKey(kind: meta.kind, id: meta.id)
                return (meta: meta, times: counts[key] ?? 0)
            }.sorted { lhs, rhs in
                if lhs.times != rhs.times { return lhs.times > rhs.times }
                return lhs.meta.name.localizedCaseInsensitiveCompare(rhs.meta.name) == .orderedAscending
            }.map(\.meta)

        case .lastWatched, .watched, .notWatched:
            let groupByWatched = sort != .lastWatched
            var latest: [String: Date] = [:]
            var watchedVideos: [String: [String: Set<String>]] = [:]
            for entry in history {
                let key = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
                latest[key] = max(latest[key] ?? entry.updatedAt, entry.updatedAt)
                if groupByWatched && entry.watched {
                    watchedVideos[entry.meta.kind, default: [:]][entry.meta.id, default: []].insert(entry.videoId)
                }
            }

            func watched(_ meta: MediaMeta) -> Bool {
                guard let ids = watchedVideos[meta.kind]?[meta.id] else { return false }
                if meta.isSeries && !meta.videos.isEmpty {
                    return Self.releasedEpisodes(for: meta).allSatisfy { ids.contains($0.id) }
                }
                return true
            }

            return filtered.map { meta in
                let key = Self.libraryKey(kind: meta.kind, id: meta.id)
                return (meta: meta, date: latest[key] ?? .distantPast, watched: watched(meta))
            }.sorted { lhs, rhs in
                if lhs.watched != rhs.watched { return sort == .watched ? lhs.watched : rhs.watched }
                if lhs.date != rhs.date { return lhs.date > rhs.date }
                return lhs.meta.name.localizedCaseInsensitiveCompare(rhs.meta.name) == .orderedAscending
            }.map(\.meta)
        }
    }

    // MARK: - Watch History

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

    public func isEpisodeWatched(metaId: String, videoId: String) -> Bool {
        ensureHistoryIndex()
        if let entry = cachedHistoryByMetaAndVideo["\(metaId)::\(videoId)"] {
            return entry.watched
        }
        return isEpisodeWatched(kind: "series", metaId: metaId, videoId: videoId)
    }

    public func isMediaWatched(_ meta: MediaMeta) -> Bool {
        ensureHistoryIndex()
        let mediaKey = Self.libraryKey(kind: meta.kind, id: meta.id)
        if meta.isSeries && !meta.videos.isEmpty {
            let released = Self.releasedEpisodes(for: meta)
            if !released.isEmpty {
                return released.allSatisfy { isEpisodeWatched(for: meta, episode: $0) }
            }
        }
        return cachedWatchedAnyByMediaKey.contains(mediaKey)
    }

    public func seasonWatchStats(for meta: MediaMeta, season: Int) -> (watched: Int, total: Int, allReleasedWatched: Bool) {
        let episodes = meta.episodes(in: season)
        guard !episodes.isEmpty else { return (0, 0, false) }
        let watchedCount = episodes.filter { isEpisodeWatched(for: meta, episode: $0) }.count
        let released = Self.releasedEpisodes(in: episodes)
        let targetForAll = released.isEmpty ? episodes : released
        let allReleasedWatched = !targetForAll.isEmpty
            && targetForAll.allSatisfy { isEpisodeWatched(for: meta, episode: $0) }
        return (watched: watchedCount, total: episodes.count, allReleasedWatched: allReleasedWatched)
    }

    public func hasUnwatchedEpisodesBefore(meta: MediaMeta, episode: VideoEpisode) -> Bool {
        let predecessors = Self.episodesBefore(episode, in: meta)
        return predecessors.contains { !isEpisodeWatched(for: meta, episode: $0) }
    }

    public func recordProgress(
        meta: MediaMeta,
        episode: VideoEpisode?,
        stream: StreamSource,
        positionSeconds: Double,
        durationSeconds: Double,
        watched: Bool? = nil,
        immediateSync: Bool = false,
        lastStream: SavedStream? = nil
    ) {
        let videoId = episode?.id ?? meta.primaryVideoId
        let existing = historyEntry(for: meta, videoId: videoId)

        let resolvedWatched: Bool
        let resolvedTimesWatched: Int
        if let watched {
            resolvedWatched = watched
            if watched {
                resolvedTimesWatched = existing?.watched == true
                    ? max(existing?.timesWatched ?? 1, 1)
                    : (existing?.timesWatched ?? 0) + 1
            } else {
                resolvedTimesWatched = existing?.timesWatched ?? 0
            }
        } else {
            resolvedWatched = existing?.watched ?? false
            resolvedTimesWatched = existing?.timesWatched ?? 0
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

        let entry = WatchHistoryEntry(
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
            updatedAt: Date(),
            bingeGroup: stream.bingeGroup ?? existing?.bingeGroup,
            lastStream: resolvedSavedStream
        )

        var updatedHistory = history
        updatedHistory.removeAll {
            $0.meta.kind == meta.kind && $0.meta.id == meta.id && $0.videoId == videoId
        }
        updatedHistory.insert(entry, at: 0)
        history = updatedHistory
        pendingRemovedProgress.removeValue(forKey: entry.id)
        if immediateSync {
            saveProfile(inBackground: true)
        } else {
            scheduleSave()
        }

        pushProgressIfNeeded(for: entry, immediate: immediateSync)
    }

    public func recordPlaybackProgress(
        meta: MediaMeta,
        episode: VideoEpisode?,
        stream: StreamSource,
        positionSeconds: Double,
        durationSeconds: Double,
        watched: Bool? = nil,
        immediateSync: Bool = false,
        lastStream: SavedStream? = nil
    ) {
        recordProgress(
            meta: meta,
            episode: episode,
            stream: stream,
            positionSeconds: positionSeconds,
            durationSeconds: durationSeconds,
            watched: watched,
            immediateSync: immediateSync,
            lastStream: lastStream
        )
    }

    public func saveLastStream(
        meta: MediaMeta,
        episode: VideoEpisode?,
        lastStream: SavedStream?
    ) {
        let videoId = episode?.id ?? meta.primaryVideoId
        let existing = historyEntry(for: meta, videoId: videoId)
        let matchedMetaVideo = meta.videos.first(where: { $0.id == videoId })
        let entry = WatchHistoryEntry(
            meta: Self.preservingArtwork(meta.slimSummary(), fallback: existing?.meta),
            videoId: videoId,
            episodeTitle: episode?.title ?? matchedMetaVideo?.title ?? existing?.episodeTitle,
            episodeThumbnail: episode?.thumbnail ?? matchedMetaVideo?.thumbnail ?? existing?.resolvedEpisodeThumbnail,
            season: episode?.season ?? matchedMetaVideo?.season ?? existing?.season,
            episode: episode?.episode ?? matchedMetaVideo?.episode ?? existing?.episode,
            positionSeconds: existing?.positionSeconds ?? 0,
            durationSeconds: existing?.durationSeconds ?? 0,
            watched: existing?.watched ?? false,
            timesWatched: existing?.timesWatched ?? 0,
            updatedAt: existing?.updatedAt ?? Date(),
            bingeGroup: lastStream?.bingeGroup ?? existing?.bingeGroup,
            lastStream: lastStream ?? existing?.lastStream
        )
        var updatedHistory = history
        updatedHistory.removeAll {
            $0.meta.kind == meta.kind && $0.meta.id == meta.id && $0.videoId == videoId
        }
        updatedHistory.insert(entry, at: 0)
        history = updatedHistory
        scheduleSave()
    }

    public func markWatched(meta: MediaMeta, episode: VideoEpisode?, watched: Bool) {
        let videoId = episode?.id ?? meta.primaryVideoId
        let existing = episode.flatMap { historyEntry(for: meta, episode: $0) }
            ?? historyEntry(for: meta, videoId: videoId)

        let timesWatched: Int
        if watched {
            timesWatched = existing?.watched == true
                ? max(existing?.timesWatched ?? 1, 1)
                : (existing?.timesWatched ?? 0) + 1
        } else {
            timesWatched = existing?.timesWatched ?? 0
        }

        let matchedMetaVideo = meta.videos.first(where: { $0.id == videoId })
        let resolvedPositionSeconds = watched ? (existing?.positionSeconds ?? 0) : 0
        let entry = WatchHistoryEntry(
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
            updatedAt: Date(),
            bingeGroup: existing?.bingeGroup,
            lastStream: existing?.lastStream
        )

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
        updatedHistory.insert(entry, at: 0)
        history = updatedHistory
        pendingRemovedProgress.removeValue(forKey: entry.id)
        scheduleSave()

        pushProgressIfNeeded(for: entry, immediate: true)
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

    private func markEpisodesBatch(meta: MediaMeta, episodes: [VideoEpisode], watched: Bool) {
        let slimMeta = meta.slimSummary()
        let now = Date()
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
            let timesWatched: Int
            if watched {
                timesWatched = existing?.watched == true
                    ? max(existing?.timesWatched ?? 1, 1)
                    : (existing?.timesWatched ?? 0) + 1
            } else {
                timesWatched = existing?.timesWatched ?? 0
            }

            let resolvedPositionSeconds = watched ? (existing?.positionSeconds ?? 0) : 0
            let entry = WatchHistoryEntry(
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
                updatedAt: now,
                bingeGroup: existing?.bingeGroup,
                lastStream: existing?.lastStream
            )

            pendingRemovedProgress.removeValue(forKey: entry.id)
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
        scheduleSave()

        if isSyncSignedIn && !syncRecords.isEmpty {
            pushProgressBatchInBackground(syncRecords)
        }
    }

    public func dismissContinueWatching(entry: WatchHistoryEntry) {
        removeHistoryEntry(entry)
    }

    public func removeHistoryEntry(_ entry: WatchHistoryEntry) {
        history.removeAll { $0.id == entry.id }
        saveProfile()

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
            updatedAtMs: Self.epochMilliseconds(Date()),
            removed: true
        )
        pendingRemovedProgress[tombstone.progressKey] = tombstone

        guard isSyncSignedIn else { return }
        pushProgressRecordInBackground(tombstone)
    }

    public func clearHistory() {
        let removedEntries = history
        history = []
        attemptedContinueWatchingHydrationKeys.removeAll()
        saveProfile()

        guard !removedEntries.isEmpty else { return }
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
                updatedAtMs: nowMs,
                removed: true
            )
        }
        for tombstone in tombstones {
            pendingRemovedProgress[tombstone.progressKey] = tombstone
        }

        guard isSyncSignedIn else { return }
        pushProgressBatchInBackground(tombstones)
    }

    // MARK: - Playback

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

    // MARK: - Remembered Seasons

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

    // MARK: - Stremio Account Sync

    public func createStremioLinkCode() async throws -> StremioLinkCode {
        try await accountClient.createLinkCode()
    }

    public func pollStremioLinkCode(_ code: String) async throws -> Bool {
        guard let session = try await accountClient.readLinkCode(code: code) else {
            return false
        }
        stremioAuthKey = session.authKey
        if let email = session.email {
            stremioEmail = email
        }
        saveProfile()
        _ = try await syncStremioAccount()
        return true
    }

    public func loginStremio(email: String, password: String) async throws -> Int {
        let authKey = try await accountClient.login(email: email, password: password)
        stremioAuthKey = authKey
        stremioEmail = email.trimmingCharacters(in: .whitespacesAndNewlines)
        saveProfile()
        let result = try await syncStremioAccount()
        return result.addonsAdded + result.libraryAdded
    }

    public func syncStremioAccount() async throws -> (addonsAdded: Int, libraryAdded: Int) {
        guard let authKey = stremioAuthKey else {
            throw StremioAccountError.apiError("No Stremio account is linked.")
        }

        let account = accountClient
        async let remoteAddonURLsTask = account.fetchAddons(authKey: authKey)
        async let remoteLibraryItemsTask = account.fetchLibraryItems(authKey: authKey)

        let remoteAddonURLs = try await remoteAddonURLsTask
        let remoteItems = try await remoteLibraryItemsTask

        var existingURLs = Set(addons.map(\.url))
        var addonsAdded = 0

        for rawURL in remoteAddonURLs {
            guard let normalized = try? stremioClient.normalizeManifestURL(rawURL),
                  !existingURLs.contains(normalized)
            else {
                continue
            }
            if let installed = try? await stremioClient.installAddon(from: normalized.absoluteString) {
                addons.append(installed)
                existingURLs.insert(installed.url)
                addonsAdded += 1
            }
        }

        var existingLibraryKeys = Set(library.map { Self.libraryKey(kind: $0.kind, id: $0.id) })
        var remoteLiveLibraryKeys = Set<String>()
        var libraryAdded = 0
        let nowMs = Self.epochMilliseconds(Date())
        var newlyAddedLibraryRecords: [SyncLibraryRecord] = []
        var importedHistoryRecords: [SyncProgressRecord] = []

        for item in remoteItems {
            let key = Self.libraryKey(kind: item.meta.kind, id: item.meta.id)
            if !item.removed && !item.temp {
                remoteLiveLibraryKeys.insert(key)
                if existingLibraryKeys.insert(key).inserted {
                    library.append(item.meta)
                    let updatedMs = item.state.mtimeMs ?? nowMs
                    libraryUpdatedAtMs[key] = updatedMs
                    libraryRemovedAtMs.removeValue(forKey: key)
                    libraryAdded += 1
                    newlyAddedLibraryRecords.append(
                        SyncLibraryRecord(
                            kind: item.meta.kind,
                            metaId: item.meta.id,
                            title: item.meta.name,
                            poster: item.meta.poster?.absoluteString,
                            removed: false,
                            updatedAtMs: updatedMs
                        )
                    )
                }
            }

            let hasState = item.state.timeOffset > 0
                || item.state.flaggedWatched
                || item.state.timesWatched > 0
            if !item.removed && hasState {
                let videoId = item.state.videoId ?? item.meta.primaryVideoId
                let remoteUpdatedAt = item.state.mtimeMs.map {
                    Date(timeIntervalSince1970: Double($0) / 1000.0)
                } ?? Date()
                let existing = historyEntry(for: item.meta, videoId: videoId)
                if existing == nil || remoteUpdatedAt > (existing?.updatedAt ?? .distantPast) {
                    let parsedEpisode = Self.parseSeasonEpisode(from: videoId, metaId: item.meta.id)
                    let matchedVideo = (existing?.meta ?? item.meta).videos.first(where: { $0.id == videoId })
                    let entry = WatchHistoryEntry(
                        meta: existing?.meta ?? item.meta,
                        videoId: videoId,
                        episodeTitle: existing?.episodeTitle ?? matchedVideo?.title,
                        episodeThumbnail: existing?.resolvedEpisodeThumbnail ?? matchedVideo?.thumbnail,
                        season: existing?.season ?? matchedVideo?.season ?? parsedEpisode?.season,
                        episode: existing?.episode ?? matchedVideo?.episode ?? parsedEpisode?.episode,
                        positionSeconds: item.state.timeOffset.isFinite ? max(0, item.state.timeOffset) : 0,
                        durationSeconds: item.state.duration.isFinite && item.state.duration > 0
                            ? item.state.duration
                            : (existing?.durationSeconds ?? 0),
                        watched: item.state.flaggedWatched,
                        timesWatched: max(item.state.timesWatched, existing?.timesWatched ?? 0),
                        updatedAt: remoteUpdatedAt,
                        bingeGroup: existing?.bingeGroup,
                        lastStream: existing?.lastStream
                    )
                    history.removeAll {
                        $0.meta.kind == item.meta.kind && $0.meta.id == item.meta.id && $0.videoId == videoId
                    }
                    history.insert(entry, at: 0)
                    importedHistoryRecords.append(makeSyncProgressRecord(from: entry, removed: false))
                }
            }
        }

        if !importedHistoryRecords.isEmpty {
            history.sort { $0.updatedAt > $1.updatedAt }
        }

        let localUploadItems: [StremioLibraryUploadItem] = library.compactMap { meta in
            guard meta.id.hasPrefix("tt") else { return nil }
            let key = Self.libraryKey(kind: meta.kind, id: meta.id)
            guard !remoteLiveLibraryKeys.contains(key) else { return nil }
            let latestHistory = historyEntry(for: meta)
            let state: StremioLibraryItemState? = latestHistory.map { entry in
                StremioLibraryItemState(
                    mtimeMs: Self.epochMilliseconds(entry.updatedAt),
                    timeOffset: entry.positionSeconds,
                    duration: entry.durationSeconds,
                    flaggedWatched: entry.watched,
                    videoId: entry.videoId,
                    timesWatched: entry.timesWatched
                )
            }
            return StremioLibraryUploadItem(
                id: meta.id,
                kind: meta.kind,
                name: meta.name,
                removed: false,
                temp: false,
                state: state
            )
        }

        if !localUploadItems.isEmpty {
            try? await account.putLibraryItems(authKey: authKey, items: localUploadItems)
        }

        saveProfile()
        if !newlyAddedLibraryRecords.isEmpty && isSyncSignedIn {
            pushLibraryRecordsInBackground(newlyAddedLibraryRecords)
        }
        if !importedHistoryRecords.isEmpty && isSyncSignedIn {
            pushProgressBatchInBackground(importedHistoryRecords)
        }
        if addonsAdded > 0 {
            await refreshBoard()
        }
        return (addonsAdded, libraryAdded)
    }

    public func unlinkStremio() {
        stremioAuthKey = nil
        stremioEmail = nil
        saveProfile()
    }

    // MARK: - Lumenfin Cloud Sync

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

    public func syncNow(backgroundPoll: Bool = false) async {
        guard isSyncSignedIn, let token = syncToken else { return }
        guard !isSyncing else { return }

        let generation = syncGeneration
        if !backgroundPoll {
            isSyncing = true
            syncErrorMessage = nil
        }
        defer {
            if !backgroundPoll && syncGeneration == generation {
                isSyncing = false
            }
        }

        do {
            let client = try resolvedSyncClient(for: syncServerURL)
            await client.setAuthToken(token)

            let initialCursor = syncCursor
            var didPushInitial = false
            if initialCursor == 0 {
                let localProgress = localProgressRecords()
                let localLibrary = localLibraryRecords()
                if !localProgress.isEmpty || !localLibrary.isEmpty {
                    _ = try await client.pushBatch(progress: localProgress, library: localLibrary)
                    guard syncGeneration == generation else { return }
                    didPushInitial = true
                }
            }

            let delta = try await client.pull(since: initialCursor)
            guard syncGeneration == generation else { return }

            let hasRemoteChanges = !delta.progress.isEmpty || !delta.library.isEmpty
            let cursorAdvanced = delta.cursor > syncCursor

            if !delta.progress.isEmpty {
                applyRemoteProgress(delta.progress)
            }
            if !delta.library.isEmpty {
                applyRemoteLibrary(delta.library)
            }
            if cursorAdvanced {
                syncCursor = delta.cursor
            }

            // Skip unnecessary @Observable churn and disk writes on quiet background polls with no changes.
            if backgroundPoll && !hasRemoteChanges && !cursorAdvanced && !didPushInitial {
                return
            }

            let now = Date()
            lastSyncDate = now
            lastSyncedAtMs = Self.epochMilliseconds(now)
            syncErrorMessage = nil
            if hasRemoteChanges || cursorAdvanced || didPushInitial {
                scheduleSave()
            }
            if !backgroundPoll {
                syncStatusMessage = "Synced."
            }
        } catch is CancellationError {
            return
        } catch {
            guard syncGeneration == generation else { return }
            syncErrorMessage = error.localizedDescription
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
        let client = try resolvedSyncClient(for: syncServerURL)
        await client.setAuthToken(token)
        let response = try await client.clearCloudHistory()
        history = []
        pendingRemovedProgress = [:]
        lastProgressPushTimes = [:]
        syncCursor = max(syncCursor, response.cursor)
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
            return ExportProfileSummary(
                id: stored.meta.id,
                name: stored.meta.name,
                avatarColor: stored.meta.avatarColor,
                isAdmin: stored.meta.isAdmin,
                pinLocked: stored.meta.hasPin,
                lockTimeout: stored.meta.lockTimeout,
                syncAccount: syncSummary,
                stremioLinked: stored.data.stremioAuthKey != nil,
                addons: stored.data.addons,
                library: stored.data.library,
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
                try? await Task.sleep(for: .seconds(60))
                guard !Task.isCancelled, let self, self.isSyncSignedIn else {
                    break
                }
                if self.activePlayback != nil {
                    continue
                }
                await self.syncNow(backgroundPoll: true)
            }
        }
    }

    public func pauseSyncPolling() {
        syncPollTask?.cancel()
        syncPollTask = nil
    }

    // MARK: - Sync Helpers

    private func clearLocalSyncSession() {
        syncGeneration &+= 1
        syncPollTask?.cancel()
        syncPollTask = nil
        syncToken = nil
        syncEmail = nil
        syncAccountId = nil
        syncCursor = 0
        isSyncing = false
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
        lastProgressPushTimes = [:]
        cachedSyncClient = client
        cachedSyncClientURL = serverURL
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
            liveKeys.insert(entry.id)
            records.append(makeSyncProgressRecord(from: entry, removed: false))
        }

        for (key, tombstone) in pendingRemovedProgress where !liveKeys.contains(key) {
            records.append(tombstone)
        }

        return records
    }

    private func localLibraryRecords() -> [SyncLibraryRecord] {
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

    private func makeSyncProgressRecord(
        from entry: WatchHistoryEntry,
        removed: Bool
    ) -> SyncProgressRecord {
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
            updatedAtMs: Self.epochMilliseconds(entry.updatedAt),
            removed: removed
        )
    }

    private func applyRemoteProgress(_ remote: [SyncProgressRecord]) {
        guard !remote.isEmpty else { return }

        var existingByKey: [String: WatchHistoryEntry] = [:]
        existingByKey.reserveCapacity(history.count)
        var richMetaByKey: [String: MediaMeta] = [:]

        for meta in library {
            richMetaByKey[Self.libraryKey(kind: meta.kind, id: meta.id)] = meta
        }
        for entry in history {
            existingByKey[entry.id] = entry
            let metaKey = Self.libraryKey(kind: entry.meta.kind, id: entry.meta.id)
            if let current = richMetaByKey[metaKey] {
                if entry.meta.videos.count > current.videos.count || (current.background == nil && entry.meta.background != nil) {
                    richMetaByKey[metaKey] = entry.meta
                }
            } else {
                richMetaByKey[metaKey] = entry.meta
            }
        }

        let merged = LumenfinSyncLogic.mergeProgress(
            local: localProgressRecords(),
            remote: remote
        )

        var rebuilt: [WatchHistoryEntry] = []
        rebuilt.reserveCapacity(merged.count)

        for record in merged {
            if record.removed {
                pendingRemovedProgress[record.progressKey] = record
                continue
            }
            pendingRemovedProgress.removeValue(forKey: record.progressKey)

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

            if var existing = existingByKey[record.progressKey] {
                let unchanged = Self.epochMilliseconds(existing.updatedAt) == record.updatedAtMs
                    && Self.secondsToMilliseconds(existing.positionSeconds) == record.positionMs
                    && Self.secondsToMilliseconds(existing.durationSeconds) == record.durationMs
                    && existing.watched == record.watched
                    && existing.timesWatched == record.timesWatched

                if unchanged {
                    rebuilt.append(existing)
                    continue
                }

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
                existing.updatedAt = updatedAt
                existing.episodeTitle = existing.episodeTitle ?? matchedVideo?.title
                existing.episodeThumbnail = existing.resolvedEpisodeThumbnail ?? matchedVideo?.thumbnail
                existing.season = existing.season ?? matchedVideo?.season ?? parsedEpisode?.season
                existing.episode = existing.episode ?? matchedVideo?.episode ?? parsedEpisode?.episode
                rebuilt.append(existing)
            } else {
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

                rebuilt.append(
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
                        updatedAt: updatedAt,
                        bingeGroup: nil
                    )
                )
            }
        }

        rebuilt.sort { $0.updatedAt > $1.updatedAt }
        history = rebuilt
    }

    private func applyRemoteLibrary(_ remote: [SyncLibraryRecord]) {
        guard !remote.isEmpty else { return }

        var existingByKey: [String: MediaMeta] = [:]
        existingByKey.reserveCapacity(library.count)
        for meta in library {
            existingByKey[Self.libraryKey(kind: meta.kind, id: meta.id)] = meta
        }

        let merged = LumenfinSyncLogic.mergeLibrary(
            local: localLibraryRecords(),
            remote: remote
        )

        var rebuilt: [MediaMeta] = []
        rebuilt.reserveCapacity(merged.count)

        for record in merged {
            guard !record.kind.isEmpty, record.kind != "local", !record.metaId.isEmpty else {
                continue
            }

            if record.removed {
                libraryUpdatedAtMs.removeValue(forKey: record.libraryKey)
                libraryRemovedAtMs[record.libraryKey] = record.updatedAtMs
                continue
            }

            libraryUpdatedAtMs[record.libraryKey] = record.updatedAtMs
            libraryRemovedAtMs.removeValue(forKey: record.libraryKey)

            if let existing = existingByKey[record.libraryKey] {
                rebuilt.append(
                    Self.mergeMeta(
                        existing: existing,
                        title: record.title,
                        poster: record.poster
                    )
                )
            } else {
                rebuilt.append(
                    MediaMeta(
                        id: record.metaId,
                        kind: record.kind,
                        name: record.title.isEmpty ? record.metaId : record.title,
                        poster: Self.sanitizedPosterURL(record.poster)
                    )
                )
            }
        }

        library = rebuilt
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
        guard isSyncSignedIn, let token = syncToken else { return }
        let generation = syncGeneration
        let serverURL = syncServerURL

        Task { [weak self] in
            guard let self else { return }
            do {
                let client = try self.resolvedSyncClient(for: serverURL)
                await client.setAuthToken(token)
                let response = try await client.pushProgress(record)
                guard self.syncGeneration == generation else { return }
                if !response.applied, let remoteRecord = response.record {
                    self.applyRemoteProgress([remoteRecord])
                }
                if self.syncCursor > 0 && response.cursor == self.syncCursor + 1 {
                    self.syncCursor = response.cursor
                }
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

    private func pushProgressBatchInBackground(_ records: [SyncProgressRecord]) {
        guard isSyncSignedIn, let token = syncToken, !records.isEmpty else { return }
        let generation = syncGeneration
        let serverURL = syncServerURL

        Task { [weak self] in
            guard let self else { return }
            do {
                let client = try self.resolvedSyncClient(for: serverURL)
                await client.setAuthToken(token)
                let response = try await client.pushBatch(progress: records, library: [])
                guard self.syncGeneration == generation else { return }
                if self.syncCursor > 0 && response.cursor == self.syncCursor + Int64(response.appliedProgress) {
                    self.syncCursor = response.cursor
                }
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

    private func pushLibraryRecordsInBackground(_ records: [SyncLibraryRecord]) {
        guard isSyncSignedIn, let token = syncToken, !records.isEmpty else { return }
        let generation = syncGeneration
        let serverURL = syncServerURL

        Task { [weak self] in
            guard let self else { return }
            do {
                let client = try self.resolvedSyncClient(for: serverURL)
                await client.setAuthToken(token)
                let response = try await client.pushBatch(progress: [], library: records)
                guard self.syncGeneration == generation else { return }
                if self.syncCursor > 0 && response.cursor == self.syncCursor + Int64(response.appliedLibrary) {
                    self.syncCursor = response.cursor
                }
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

    // MARK: - Static Helpers

    private static func releasedEpisodes(for meta: MediaMeta) -> [VideoEpisode] {
        let regular = meta.videos.filter { $0.season > 0 }
        let candidates = regular.isEmpty ? meta.videos : regular
        return releasedEpisodes(in: candidates)
    }

    private static func releasedEpisodes(in episodes: [VideoEpisode]) -> [VideoEpisode] {
        let today = CalendarYMD.today()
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
            originalLanguage: meta.originalLanguage
        )
    }

    private static func libraryKey(kind: String, id: String) -> String {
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

        if resolvedName == primary.name,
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
            originalLanguage: primary.originalLanguage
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
            originalLanguage: existing.originalLanguage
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

    private static func epochMilliseconds(_ date: Date) -> Int64 {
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

    // MARK: - Persistence & Profile Switching Helpers

    private func openExternalURL(_ url: URL) {
        #if canImport(UIKit)
        UIApplication.shared.open(url)
        #endif
    }

    private static func makeProfileURL() -> URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return base
            .appendingPathComponent("Lumenfin", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
    }

    private func resetTransientProfileState() {
        syncGeneration &+= 1
        syncPollTask?.cancel()
        syncPollTask = nil
        isSyncing = false
        syncStatusMessage = nil
        syncErrorMessage = nil
        lastProgressPushTimes = [:]
        pendingRemovedProgress = [:]
        cachedSyncClient = nil
        cachedSyncClientURL = nil
        activePlayback = nil
        searchQuery = ""
        searchResults = []
        isSearching = false
        searchError = nil
        calendarLoading = false
        calendarError = nil
        calendarLastUpdated = nil
        attemptedContinueWatchingHydrationKeys.removeAll()
    }

    private func scheduleSave() {
        pendingSaveTask?.cancel()
        pendingSaveTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(400))
            guard !Task.isCancelled, let self else { return }
            self.pendingSaveTask = nil
            self.saveProfile(inBackground: true)
        }
    }

    public func flushPendingSave() {
        let hadPending = pendingSaveTask != nil
        pendingSaveTask?.cancel()
        pendingSaveTask = nil
        if hadPending {
            saveProfile(inBackground: true)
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
            stremioAuthKey: stremioAuthKey,
            stremioEmail: stremioEmail,
            seekIntervalSeconds: seekIntervalSeconds,
            hdrMode: hdrMode,
            videoFillMode: videoFillMode,
            subtitleScale: subtitleScale,
            subtitleOffset: subtitleOffset,
            syncServerURL: normalizedServer,
            syncToken: syncToken,
            syncEmail: syncEmail,
            syncAccountId: syncAccountId,
            syncCursor: syncCursor,
            subtitleAppearance: subtitleAppearance,
            rememberedSeasons: rememberedSeasons,
            themeId: themeId,
            spotlightAutoplay: spotlightAutoplay,
            showSpotlight: showSpotlight,
            blurUnwatched: blurUnwatched,
            showPlayerClock: showPlayerClock,
            showPlayerStats: showPlayerStats,
            skipSegmentsEnabled: skipSegmentsEnabled,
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
            libraryUpdatedAtMs: libraryUpdatedAtMs,
            libraryRemovedAtMs: libraryRemovedAtMs,
            lastSyncedAtMs: lastSyncedAtMs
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
        stremioAuthKey = profile.stremioAuthKey
        stremioEmail = profile.stremioEmail
        seekIntervalSeconds = profile.seekIntervalSeconds
        hdrMode = profile.hdrMode
        videoFillMode = profile.videoFillMode
        subtitleScale = profile.subtitleScale
        subtitleOffset = profile.subtitleOffset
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
        syncCursor = max(0, profile.syncCursor)

        if !preserveGlobalTheme {
            themeId = profile.themeId
            spotlightAutoplay = profile.spotlightAutoplay
        }
        showSpotlight = profile.showSpotlight
        blurUnwatched = profile.blurUnwatched
        showPlayerClock = profile.showPlayerClock
        showPlayerStats = profile.showPlayerStats
        skipSegmentsEnabled = profile.skipSegmentsEnabled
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
            for var stored in multi.profiles {
                guard seenIds.insert(stored.meta.id).inserted else { continue }
                if let hash = stored.meta.pinHash, (try? hash.validateFormat()) == nil {
                    stored.meta.pinHash = nil
                }
                stored.data.history = Self.sanitizeHistory(stored.data.history)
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
            themeId = multi.themeId
            spotlightAutoplay = multi.spotlightAutoplay
            lockState = ProfileLockState.initial(for: activeStored.meta)
            return
        }

        if let legacy = try? decoder.decode(ProfileData.self, from: data) {
            let migrated = StoredProfile(meta: .mainDefault(), data: legacy)
            profiles = [migrated]
            activeProfileId = .main
            applyProfileData(legacy)
            lockState = ProfileLockState.initial(for: migrated.meta)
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

    // Keep all profile persistence off the main thread on a serial queue so
    // writes remain strictly ordered without ever stalling UI frames.
    private static let profileWriter = DispatchQueue(label: "com.juanix.lumenfin.profile-writer", qos: .utility)

    private func saveProfile(inBackground: Bool = true) {
        pendingSaveTask?.cancel()
        pendingSaveTask = nil

        // Build snapshot locally without mutating `@Observable profiles` to avoid
        // invalidating profile UI across every tab on routine saves.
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
            spotlightAutoplay: spotlightAutoplay
        )

        #if canImport(UIKit)
        let bgTaskId: UIBackgroundTaskIdentifier
        if UIApplication.shared.applicationState != .active {
            final class Box: @unchecked Sendable {
                var id: UIBackgroundTaskIdentifier = .invalid
            }
            let box = Box()
            let started = UIApplication.shared.beginBackgroundTask(withName: "LumenfinProfileSave") {
                Task { @MainActor in
                    let id = box.id
                    box.id = .invalid
                    if id != .invalid {
                        UIApplication.shared.endBackgroundTask(id)
                    }
                }
            }
            box.id = started
            bgTaskId = started
        } else {
            bgTaskId = .invalid
        }
        let finishBgTask: @Sendable () -> Void = {
            guard bgTaskId != .invalid else { return }
            Task { @MainActor in
                UIApplication.shared.endBackgroundTask(bgTaskId)
            }
        }
        #else
        let finishBgTask: @Sendable () -> Void = {}
        #endif

        Self.profileWriter.async { [profileURL] in
            Self.writeProfile(storeData, to: profileURL)
            finishBgTask()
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
