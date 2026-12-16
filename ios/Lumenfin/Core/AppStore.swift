import Foundation
import Observation
#if canImport(UIKit)
import UIKit
#endif

@MainActor
@Observable
public final class AppStore {
    public private(set) var addons: [Addon] = []
    public private(set) var library: [MediaMeta] = []
    public private(set) var history: [WatchHistoryEntry] = []

    public var preferredPlayer: PreferredPlayer = .inApp {
        didSet {
            if hasLoadedProfile, preferredPlayer != oldValue {
                saveProfile()
            }
        }
    }

    public var internalPlayerEngine: InternalPlayerEngine = .ksPlayer {
        didSet {
            if hasLoadedProfile, internalPlayerEngine != oldValue {
                saveProfile()
            }
        }
    }

    public var seekIntervalSeconds: Int = 10 {
        didSet {
            if hasLoadedProfile, seekIntervalSeconds != oldValue {
                saveProfile()
            }
        }
    }

    public var audioLeveler: AudioLeveler = .off {
        didSet {
            if hasLoadedProfile, audioLeveler != oldValue {
                saveProfile()
            }
        }
    }

    public var hdrMode: HDRMode = .auto {
        didSet {
            if hasLoadedProfile, hdrMode != oldValue {
                saveProfile()
            }
        }
    }

    public var videoFillMode: VideoFillMode = .fit {
        didSet {
            if hasLoadedProfile, videoFillMode != oldValue {
                saveProfile()
            }
        }
    }

    public var subtitleScale: Double = 1.0 {
        didSet {
            if hasLoadedProfile, abs(subtitleScale - oldValue) > 0.001 {
                saveProfile()
            }
        }
    }

    public var subtitleOffset: Int = 95 {
        didSet {
            if hasLoadedProfile, subtitleOffset != oldValue {
                saveProfile()
            }
        }
    }

    public var subtitleAppearance: SubtitleAppearance = SubtitleAppearance() {
        didSet {
            if hasLoadedProfile, subtitleAppearance != oldValue {
                saveProfile()
            }
        }
    }

    public private(set) var rememberedSeasons: [String: Int] = [:]

    public var verifyShowTelemetry: Bool = false
    public var verifyEngineOverride: InternalPlayerEngine? = nil

    public var effectivePlayerEngine: InternalPlayerEngine {
        verifyEngineOverride ?? internalPlayerEngine
    }

    public static let defaultSyncServerURL = "https://lumenfin-sync.juanix.workers.dev"

    public private(set) var stremioEmail: String?
    public var isStremioLinked: Bool { stremioAuthKey != nil }

    public var syncServerURL: String = AppStore.defaultSyncServerURL {
        didSet {
            if hasLoadedProfile, syncServerURL != oldValue {
                saveProfile()
            }
        }
    }

    public private(set) var syncEmail: String?
    public var isSyncSignedIn: Bool { syncToken != nil }
    public private(set) var isSyncing: Bool = false
    public private(set) var lastSyncDate: Date?
    public var syncStatusMessage: String?
    public var syncErrorMessage: String?

    public private(set) var boardRails: [CatalogRail] = []
    public private(set) var featuredMeta: MediaMeta?
    public private(set) var isLoadingBoard: Bool = false
    public var boardError: String?

    public var searchQuery: String = ""
    public var searchKindFilter: String = "all"
    public private(set) var searchResults: [MediaMeta] = []
    public private(set) var isSearching: Bool = false
    public var searchError: String?

    public var activePlayback: PlaybackSession?

    public private(set) var isInstallingAddon: Bool = false
    public var addonStatusMessage: String?
    public var addonErrorMessage: String?

    private var stremioAuthKey: String?
    private var syncToken: String?
    private var syncAccountId: String?
    private var syncCursor: Int64 = 0

    @ObservationIgnored private let stremioClient: StremioClient
    @ObservationIgnored private let accountClient: StremioAccountClient
    @ObservationIgnored private let profileURL: URL
    @ObservationIgnored private var hasLoadedProfile: Bool = false
    @ObservationIgnored private var cachedSyncClient: LumenfinSyncClient?
    @ObservationIgnored private var cachedSyncClientURL: String?
    @ObservationIgnored private var syncPollTask: Task<Void, Never>?
    @ObservationIgnored private var syncGeneration: UInt64 = 0
    @ObservationIgnored private var lastProgressPushTimes: [String: Date] = [:]
    @ObservationIgnored private var pendingRemovedProgress: [String: SyncProgressRecord] = [:]
    @ObservationIgnored private var libraryUpdatedAtMs: [String: Int64] = [:]
    @ObservationIgnored private var libraryRemovedAtMs: [String: Int64] = [:]

    public init() {
        self.stremioClient = StremioClient()
        self.accountClient = StremioAccountClient()
        self.profileURL = Self.makeProfileURL()
        loadProfile()
        self.hasLoadedProfile = true
        observeAppForeground()
    }

    internal init(profileURL: URL) {
        self.stremioClient = StremioClient()
        self.accountClient = StremioAccountClient()
        self.profileURL = profileURL
        loadProfile()
        self.hasLoadedProfile = true
        observeAppForeground()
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

    public var discoverTypes: [String] {
        var seen = Set<String>()
        var ordered: [String] = []
        for addon in addons {
            for catalog in addon.catalogs where Self.isDiscoverableCatalog(catalog) {
                let kind = catalog.kind.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !kind.isEmpty else { continue }
                if seen.insert(kind).inserted {
                    ordered.append(kind)
                }
            }
        }
        let priority = ["movie", "series"]
        var result: [String] = []
        for kind in priority where seen.contains(kind) {
            result.append(kind)
        }
        for kind in ordered where !priority.contains(kind) {
            result.append(kind)
        }
        return result
    }

    public func discoverCatalogs(for kind: String) -> [DiscoverCatalogOption] {
        let targetKind = kind.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !targetKind.isEmpty else { return [] }

        var entries: [(addon: Addon, catalog: AddonCatalog, baseTitle: String)] = []
        var seenIDs = Set<String>()

        for addon in addons {
            for catalog in addon.catalogs
            where catalog.kind == targetKind && Self.isDiscoverableCatalog(catalog) {
                let optionId = "\(addon.url.absoluteString)::\(catalog.kind)::\(catalog.id)"
                guard seenIDs.insert(optionId).inserted else { continue }
                let trimmedName = catalog.name.trimmingCharacters(in: .whitespacesAndNewlines)
                let baseTitle: String
                if trimmedName.isEmpty {
                    baseTitle = catalog.id
                } else if trimmedName.caseInsensitiveCompare(catalog.kind) == .orderedSame {
                    baseTitle = "\(addon.name) · \(trimmedName.capitalized)"
                } else {
                    baseTitle = trimmedName
                }
                entries.append((addon: addon, catalog: catalog, baseTitle: baseTitle))
            }
        }

        var titleCounts: [String: Int] = [:]
        for entry in entries {
            titleCounts[entry.baseTitle.lowercased(), default: 0] += 1
        }

        return entries.map { entry in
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
        for addon in supportingAddons {
            if let full = try? await stremioClient.fetchMeta(
                addon: addon,
                kind: meta.kind,
                id: meta.id
            ) {
                return full
            }
        }
        return meta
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

    // MARK: - Add-ons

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
            saveProfile()
            await refreshBoard()
        } catch {
            addonErrorMessage = error.localizedDescription
        }
    }

    public func removeAddon(_ addon: Addon) {
        addons.removeAll { $0.id == addon.id }
        saveProfile()
        Task { [weak self] in
            await self?.refreshBoard()
        }
    }

    // MARK: - Library

    public func isInLibrary(_ meta: MediaMeta) -> Bool {
        library.contains { $0.kind == meta.kind && $0.id == meta.id }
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

    // MARK: - Watch History

    public func historyEntry(for meta: MediaMeta) -> WatchHistoryEntry? {
        history
            .filter { $0.meta.kind == meta.kind && $0.meta.id == meta.id }
            .max(by: { $0.updatedAt < $1.updatedAt })
    }

    public func historyEntry(for meta: MediaMeta, videoId: String) -> WatchHistoryEntry? {
        history.first {
            $0.meta.kind == meta.kind && $0.meta.id == meta.id && $0.videoId == videoId
        }
    }

    public func isEpisodeWatched(metaId: String, videoId: String) -> Bool {
        history.contains { entry in
            entry.meta.id == metaId && entry.videoId == videoId && entry.watched
        }
    }

    public func recordProgress(
        meta: MediaMeta,
        episode: VideoEpisode?,
        stream: StreamSource,
        positionSeconds: Double,
        durationSeconds: Double,
        watched: Bool? = nil,
        immediateSync: Bool = false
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
                resolvedTimesWatched = 0
            }
        } else {
            resolvedWatched = existing?.watched ?? false
            resolvedTimesWatched = existing?.timesWatched ?? 0
        }

        let sanitizedPosition = positionSeconds.isFinite ? max(0, positionSeconds) : 0
        let sanitizedDuration = durationSeconds.isFinite && durationSeconds > 0
            ? durationSeconds
            : (existing?.durationSeconds ?? 0)

        let entry = WatchHistoryEntry(
            meta: meta,
            videoId: videoId,
            episodeTitle: episode?.title ?? existing?.episodeTitle,
            season: episode?.season ?? existing?.season,
            episode: episode?.episode ?? existing?.episode,
            positionSeconds: sanitizedPosition,
            durationSeconds: sanitizedDuration,
            watched: resolvedWatched,
            timesWatched: resolvedTimesWatched,
            updatedAt: Date(),
            bingeGroup: stream.bingeGroup ?? existing?.bingeGroup
        )

        history.removeAll {
            $0.meta.kind == meta.kind && $0.meta.id == meta.id && $0.videoId == videoId
        }
        history.insert(entry, at: 0)
        pendingRemovedProgress.removeValue(forKey: entry.id)
        saveProfile()

        pushProgressIfNeeded(for: entry, immediate: immediateSync)
    }

    public func markWatched(meta: MediaMeta, episode: VideoEpisode?, watched: Bool) {
        let videoId = episode?.id ?? meta.primaryVideoId
        let existing = historyEntry(for: meta, videoId: videoId)

        let timesWatched: Int
        if watched {
            timesWatched = existing?.watched == true
                ? max(existing?.timesWatched ?? 1, 1)
                : (existing?.timesWatched ?? 0) + 1
        } else {
            timesWatched = 0
        }

        let entry = WatchHistoryEntry(
            meta: meta,
            videoId: videoId,
            episodeTitle: episode?.title ?? existing?.episodeTitle,
            season: episode?.season ?? existing?.season,
            episode: episode?.episode ?? existing?.episode,
            positionSeconds: existing?.positionSeconds ?? 0,
            durationSeconds: existing?.durationSeconds ?? 0,
            watched: watched,
            timesWatched: timesWatched,
            updatedAt: Date(),
            bingeGroup: existing?.bingeGroup
        )

        history.removeAll {
            $0.meta.kind == meta.kind && $0.meta.id == meta.id && $0.videoId == videoId
        }
        history.insert(entry, at: 0)
        pendingRemovedProgress.removeValue(forKey: entry.id)
        saveProfile()

        pushProgressIfNeeded(for: entry, immediate: true)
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

    public func startPlayback(meta: MediaMeta, episode: VideoEpisode?, stream: StreamSource) {
        let videoId = episode?.id ?? meta.primaryVideoId
        let existing = historyEntry(for: meta, videoId: videoId)
        let resumeSeconds: Double
        if let existing, existing.positionSeconds > 1 {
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
                immediateSync: true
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
        async let remoteLibraryTask = account.fetchLibrary(authKey: authKey)

        let remoteAddonURLs = try await remoteAddonURLsTask
        let remoteLibrary = try await remoteLibraryTask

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

        var existingLibraryKeys = Set(library.map { "\($0.kind)::\($0.id)" })
        var libraryAdded = 0
        let nowMs = Self.epochMilliseconds(Date())
        var newlyAddedLibraryRecords: [SyncLibraryRecord] = []
        for item in remoteLibrary {
            let key = "\(item.kind)::\(item.id)"
            if existingLibraryKeys.insert(key).inserted {
                library.append(item)
                libraryUpdatedAtMs[key] = nowMs
                libraryRemovedAtMs.removeValue(forKey: key)
                libraryAdded += 1
                newlyAddedLibraryRecords.append(
                    SyncLibraryRecord(
                        kind: item.kind,
                        metaId: item.id,
                        title: item.name,
                        poster: item.poster?.absoluteString,
                        removed: false,
                        updatedAtMs: nowMs
                    )
                )
            }
        }

        saveProfile()
        if !newlyAddedLibraryRecords.isEmpty && isSyncSignedIn {
            pushLibraryRecordsInBackground(newlyAddedLibraryRecords)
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

    public func syncNow() async {
        guard isSyncSignedIn, let token = syncToken else { return }
        guard !isSyncing else { return }

        let generation = syncGeneration
        isSyncing = true
        syncErrorMessage = nil
        defer {
            if syncGeneration == generation {
                isSyncing = false
            }
        }

        do {
            let client = try resolvedSyncClient(for: syncServerURL)
            await client.setAuthToken(token)

            let initialCursor = syncCursor
            if initialCursor == 0 {
                let localProgress = localProgressRecords()
                let localLibrary = localLibraryRecords()
                if !localProgress.isEmpty || !localLibrary.isEmpty {
                    _ = try await client.pushBatch(progress: localProgress, library: localLibrary)
                    guard syncGeneration == generation else { return }
                }
            }

            let delta = try await client.pull(since: initialCursor)
            guard syncGeneration == generation else { return }

            applyRemoteProgress(delta.progress)
            applyRemoteLibrary(delta.library)
            syncCursor = max(syncCursor, delta.cursor)
            lastSyncDate = Date()
            saveProfile()
            syncStatusMessage = "Synced."
        } catch {
            guard syncGeneration == generation else { return }
            syncErrorMessage = error.localizedDescription
        }
    }

    public func logoutLumenfinSync() async {
        let oldToken = syncToken
        let oldServerURL = syncServerURL

        syncGeneration &+= 1
        syncPollTask?.cancel()
        syncPollTask = nil
        syncToken = nil
        syncEmail = nil
        syncAccountId = nil
        syncCursor = 0
        isSyncing = false
        lastSyncDate = nil
        syncStatusMessage = nil
        syncErrorMessage = nil
        lastProgressPushTimes = [:]
        pendingRemovedProgress = [:]
        cachedSyncClient = nil
        cachedSyncClientURL = nil
        saveProfile()

        if let oldToken, let parsed = try? Self.parseSyncBaseURL(oldServerURL) {
            let client = LumenfinSyncClient(baseURL: parsed.url, authToken: oldToken)
            try? await client.logout()
        }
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
                await self.syncNow()
            }
        }
    }

    // MARK: - Sync Helpers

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
           now.timeIntervalSince(lastPush) < 8.0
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
                if !response.applied {
                    self.applyRemoteProgress([response.record])
                }
                if self.syncCursor > 0 && response.cursor == self.syncCursor + 1 {
                    self.syncCursor = response.cursor
                }
                self.lastSyncDate = Date()
                self.syncErrorMessage = nil
                self.saveProfile()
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
                self.lastSyncDate = Date()
                self.syncErrorMessage = nil
                self.saveProfile()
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
                self.lastSyncDate = Date()
                self.syncErrorMessage = nil
                self.saveProfile()
            } catch {
                guard self.syncGeneration == generation else { return }
                self.syncErrorMessage = error.localizedDescription
            }
        }
    }

    private func observeAppForeground() {
        #if canImport(UIKit)
        _ = NotificationCenter.default.addObserver(
            forName: UIApplication.willEnterForegroundNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self, self.isSyncSignedIn else { return }
                self.startSyncPollingIfNeeded()
                await self.syncNow()
            }
        }
        #endif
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
        guard var components = URLComponents(string: candidate),
              let scheme = components.scheme?.lowercased(),
              scheme == "https" || scheme == "http",
              let host = components.host,
              !host.isEmpty
        else {
            throw SyncError.invalidBaseURL
        }
        while components.path.hasSuffix("/") {
            components.path.removeLast()
        }
        guard let url = components.url else {
            throw SyncError.invalidBaseURL
        }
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
            directors: existing.directors
        )
    }

    private static func parseSeasonEpisode(from videoId: String, metaId: String) -> (season: Int, episode: Int)? {
        guard videoId != metaId else { return nil }
        if videoId.hasPrefix(metaId + ":") {
            let suffix = videoId.dropFirst(metaId.count + 1)
            let tail = suffix.split(separator: ":")
            if tail.count == 2,
               let season = Int(tail[0]),
               let episode = Int(tail[1]),
               season >= 0, episode >= 0,
               season > 0 || episode > 0
            {
                return (season, episode)
            }
            return nil
        }
        let parts = videoId.split(separator: ":")
        guard parts.count == 3,
              let season = Int(parts[1]),
              let episode = Int(parts[2]),
              season >= 0, episode >= 0,
              season > 0 || episode > 0
        else {
            return nil
        }
        return (season, episode)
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

    // MARK: - Persistence & Helpers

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

    private func loadProfile() {
        guard let data = try? Data(contentsOf: profileURL) else { return }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        guard let profile = try? decoder.decode(ProfileData.self, from: data) else { return }
        addons = profile.addons
        library = profile.library
        history = profile.history.sorted { $0.updatedAt > $1.updatedAt }
        preferredPlayer = profile.preferredPlayer
        internalPlayerEngine = profile.internalPlayerEngine
        stremioAuthKey = profile.stremioAuthKey
        stremioEmail = profile.stremioEmail
        seekIntervalSeconds = profile.seekIntervalSeconds
        audioLeveler = profile.audioLeveler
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
    }

    private func saveProfile() {
        let normalizedServer = (try? Self.parseSyncBaseURL(syncServerURL).normalized)
            ?? (syncServerURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                ? Self.defaultSyncServerURL
                : syncServerURL.trimmingCharacters(in: .whitespacesAndNewlines))
        let profile = ProfileData(
            addons: addons,
            library: library,
            history: history,
            preferredPlayer: preferredPlayer,
            stremioAuthKey: stremioAuthKey,
            stremioEmail: stremioEmail,
            seekIntervalSeconds: seekIntervalSeconds,
            audioLeveler: audioLeveler,
            hdrMode: hdrMode,
            videoFillMode: videoFillMode,
            subtitleScale: subtitleScale,
            subtitleOffset: subtitleOffset,
            syncServerURL: normalizedServer,
            syncToken: syncToken,
            syncEmail: syncEmail,
            syncAccountId: syncAccountId,
            syncCursor: syncCursor,
            internalPlayerEngine: internalPlayerEngine,
            subtitleAppearance: subtitleAppearance,
            rememberedSeasons: rememberedSeasons
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        guard let data = try? encoder.encode(profile) else { return }
        let directory = profileURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        try? data.write(to: profileURL, options: .atomic)
    }
}
