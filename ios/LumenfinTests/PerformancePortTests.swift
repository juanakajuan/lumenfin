import Foundation
import XCTest

final class PerformancePortTests: XCTestCase {
    private func makeTempProfileURL() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-perf-tests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
    }

    private func makeAddon(id: String, name: String, baseURL: String, resources: [String]) -> Addon {
        Addon(
            manifestId: id,
            name: name,
            url: URL(string: "\(baseURL)/manifest.json")!,
            types: ["movie", "series"],
            catalogs: [],
            resources: resources.map { AddonResource(name: $0, types: ["movie", "series"], prefixes: ["tt"]) }
        )
    }

    private func makeMovie(id: String, name: String) -> MediaMeta {
        MediaMeta(
            id: id,
            kind: "movie",
            name: name,
            poster: URL(string: "https://img.example/\(id).jpg")
        )
    }

    private func makeStream() -> StreamSource {
        StreamSource(
            addonName: "Test",
            name: "1080p",
            description: "Test",
            label: "1080p",
            url: URL(string: "https://stream.example/video.mp4")!
        )
    }

    func testPushBatchChunkSizeIs400() {
        XCTAssertEqual(LumenfinSyncClient.pushBatchChunkSize, 400)
    }

    @MainActor
    func testSyncDirtyDeltaSteadyStateSkipsPushAndSurvivesOutageRetry() async {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let pushCount = LockedBox(0)
        let shouldFailPush = LockedBox(false)
        let lastPushBody = LockedBox<Data?>(nil)

        let session = StubURLProtocol.jsonSession { request in
            let path = request.url?.path ?? ""
            if path.hasSuffix("/v1/sync/push") {
                pushCount.withLock { $0 += 1 }
                lastPushBody.value = request.readBody()
                if shouldFailPush.value {
                    return (500, Data(#"{"error":"outage"}"#.utf8))
                }
                return (
                    200,
                    Data(#"{"applied_progress":1,"applied_library":0,"applied_lists":0,"applied_list_items":1,"applied_release_notifications":0,"cursor":11}"#.utf8)
                )
            }
            if path.hasSuffix("/v1/sync/pull") {
                return (
                    200,
                    Data(#"{"cursor":10,"progress":[],"library":[],"lists":[],"list_items":[],"release_notifications":[]}"#.utf8)
                )
            }
            return (404, Data())
        }

        let client = LumenfinSyncClient(
            baseURL: URL(string: "http://127.0.0.1:8787")!,
            authToken: "tok",
            session: session
        )
        let store = AppStore(profileURL: profileURL)
        store.configureSyncSessionForTesting(
            serverURL: "http://127.0.0.1:8787",
            token: "tok",
            cursor: 10,
            lastSyncedAtMs: 5_000,
            dirtyInitialized: true,
            dirty: SyncDirtyState(),
            client: client
        )

        await store.syncNow(backgroundPoll: true, pushLocal: true)
        XCTAssertEqual(pushCount.value, 0)
        XCTAssertEqual(store.currentSyncCursorForTesting, 10)

        shouldFailPush.value = true
        let movie = makeMovie(id: "tt_dirty_1", name: "Dirty Movie")
        _ = store.addToList(WatchlistConstants.watchLaterId, meta: movie, nowMs: 6_000, sync: false)
        XCTAssertFalse(store.currentSyncDirtyStateForTesting.isEmpty)

        await store.syncNow(backgroundPoll: false, pushLocal: true)
        XCTAssertEqual(pushCount.value, 1)
        XCTAssertFalse(store.currentSyncDirtyStateForTesting.isEmpty)

        shouldFailPush.value = false
        await store.syncNow(backgroundPoll: false, pushLocal: true)
        XCTAssertEqual(pushCount.value, 2)
        XCTAssertTrue(store.currentSyncDirtyStateForTesting.isEmpty)
        if let body = lastPushBody.value,
           let obj = try? JSONSerialization.jsonObject(with: body) as? [String: Any],
           let items = obj["list_items"] as? [[String: Any]]
        {
            XCTAssertEqual(items.count, 1)
            XCTAssertEqual(items.first?["meta_id"] as? String, "tt_dirty_1")
        } else {
            XCTFail("Expected list_items payload in push body")
        }

        await store.syncNow(backgroundPoll: true, pushLocal: true)
        XCTAssertEqual(pushCount.value, 2)
    }

    @MainActor
    func testLegacyProfileDirtyBootstrapScansTimestampsOnce() async {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let oldMovie = makeMovie(id: "tt_old", name: "Old Movie")
        let newMovie = makeMovie(id: "tt_new", name: "New Movie")

        let store = AppStore(profileURL: profileURL)
        _ = store.addToList(WatchlistConstants.watchLaterId, meta: oldMovie, nowMs: 500, sync: false)
        _ = store.addToList(WatchlistConstants.watchLaterId, meta: newMovie, nowMs: 2_000, sync: false)

        store.configureSyncSessionForTesting(
            serverURL: "http://127.0.0.1:8787",
            token: "tok",
            cursor: 5,
            lastSyncedAtMs: 1_000,
            dirtyInitialized: false,
            dirty: SyncDirtyState(),
            client: nil
        )

        let (payload, ack) = store.buildSyncPushPayload()
        XCTAssertTrue(ack.markInitialized)
        XCTAssertEqual(payload.listItems.map(\.metaId), ["tt_new"])
    }

    @MainActor
    func testApplySyncPullIndexedMergeAndBatchedOrphanPrune() {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let store = AppStore(profileURL: profileURL)
        let keptMovie = makeMovie(id: "tt_kept", name: "Kept")
        let orphanMovie = makeMovie(id: "tt_orphan", name: "Orphan")
        _ = store.addToList(WatchlistConstants.watchLaterId, meta: keptMovie, nowMs: 1_000, sync: false)
        _ = store.addToList(WatchlistConstants.favoritesId, meta: keptMovie, nowMs: 1_000, sync: false)
        _ = store.addToList(WatchlistConstants.watchLaterId, meta: orphanMovie, nowMs: 1_000, sync: false)

        let delta = SyncPullResponse(
            cursor: 42,
            progress: [
                SyncProgressRecord(
                    kind: "movie",
                    metaId: "tt_kept",
                    videoId: "tt_kept",
                    title: "Kept",
                    positionMs: 30_000,
                    durationMs: 120_000,
                    watched: false,
                    timesWatched: 0,
                    updatedAtMs: 2_000,
                    removed: false
                ),
            ],
            lists: [
                SyncListRecord(id: "list_custom_1", name: "Sci-Fi", position: 0, removed: false, updatedAtMs: 2_000),
            ],
            listItems: [
                SyncListItemRecord(
                    listId: WatchlistConstants.watchLaterId,
                    kind: "movie",
                    metaId: "tt_kept",
                    title: "",
                    removed: true,
                    updatedAtMs: 2_000
                ),
                SyncListItemRecord(
                    listId: WatchlistConstants.watchLaterId,
                    kind: "movie",
                    metaId: "tt_orphan",
                    title: "",
                    removed: true,
                    updatedAtMs: 2_000
                ),
            ]
        )

        let summary = store.applySyncPull(delta)
        XCTAssertEqual(summary.progressUpdated, 1)
        XCTAssertEqual(summary.listsUpdated, 1)
        XCTAssertEqual(summary.listItemsRemoved, 2)
        XCTAssertEqual(store.currentSyncCursorForTesting, 42)
        XCTAssertNotNil(store.savedMeta(kind: "movie", id: "tt_kept"))
        XCTAssertNil(store.savedMeta(kind: "movie", id: "tt_orphan"))

        let stale = SyncPullResponse(cursor: 10)
        _ = store.applySyncPull(stale)
        XCTAssertEqual(store.currentSyncCursorForTesting, 42)
    }

    func testAddonCircuitBreakerIgnores404AndRecoversHalfOpen() async throws {
        let statusToReturn = LockedBox(404)
        let requestCount = LockedBox(0)

        let session = StubURLProtocol.jsonSession { _ in
            requestCount.withLock { $0 += 1 }
            let code = statusToReturn.value
            if code == 200 {
                return (200, Data(#"{"meta":{"id":"tt1","type":"movie","name":"Recovered"}}"#.utf8))
            }
            return (code, Data(#"{"error":"err"}"#.utf8))
        }

        let breaker = AddonCircuitBreaker(
            cooldown: .milliseconds(80),
            deprioritizeDuration: .milliseconds(80)
        )
        let client = AddonClient(session: session, circuitBreaker: breaker)
        let addon = makeAddon(id: "org.test.a", name: "Addon A", baseURL: "http://127.0.0.1:9101", resources: ["meta"])

        for _ in 0..<3 {
            do {
                _ = try await client.fetchMeta(addon: addon, kind: "movie", id: "tt1", bypassCache: true)
                XCTFail("Expected HTTP 404")
            } catch {}
        }
        let openAfter404 = await client.isCircuitOpen(for: addon.url)
        XCTAssertFalse(openAfter404)
        XCTAssertEqual(requestCount.value, 3)

        statusToReturn.value = 500
        for _ in 0..<2 {
            do {
                _ = try await client.fetchMeta(addon: addon, kind: "movie", id: "tt1", bypassCache: true)
                XCTFail("Expected HTTP 500")
            } catch {}
        }
        let openAfter500 = await client.isCircuitOpen(for: addon.url)
        XCTAssertTrue(openAfter500)
        XCTAssertEqual(requestCount.value, 5)

        do {
            _ = try await client.fetchMeta(addon: addon, kind: "movie", id: "tt1", bypassCache: true)
            XCTFail("Expected fast circuit rejection")
        } catch {}
        XCTAssertEqual(requestCount.value, 5)

        try await Task.sleep(for: .milliseconds(120))
        statusToReturn.value = 200
        let recovered = try await client.fetchMeta(addon: addon, kind: "movie", id: "tt1", bypassCache: true)
        XCTAssertEqual(recovered.name, "Recovered")
        let openAfterRecovery = await client.isCircuitOpen(for: addon.url)
        XCTAssertFalse(openAfterRecovery)
    }

    func testHedgedMetaFailoverReturnsSecondaryWithoutWaitingForSlowPrimary() async throws {
        let session = URLSession(configuration: StubURLProtocol.configuration { request in
            let host = request.url?.host ?? ""
            if host == "slow.local" {
                return .hang
            }
            return try .respond(
                status: 200,
                data: Data(#"{"meta":{"id":"tt_hedge","type":"movie","name":"Fast Secondary"}}"#.utf8),
                headers: ["Content-Type": "application/json"],
                to: request
            )
        })

        let client = AddonClient(session: session)
        let slowAddon = makeAddon(id: "org.slow", name: "Slow", baseURL: "https://slow.local", resources: ["meta"])
        let fastAddon = makeAddon(id: "org.fast", name: "Fast", baseURL: "https://fast.local", resources: ["meta"])

        let start = ContinuousClock.now
        let meta = try await client.fetchMetaFromAddons(
            addons: [slowAddon, fastAddon],
            kind: "movie",
            id: "tt_hedge",
            hedgeDelay: .milliseconds(50)
        )
        let elapsed = start.duration(to: .now)

        XCTAssertEqual(meta.name, "Fast Secondary")
        XCTAssertLessThan(elapsed, .milliseconds(500))
    }

    @MainActor
    func testDetailPreviewsAreScopedToProfileAndKind() throws {
        let store = AppStore(profileURL: makeTempProfileURL())
        let seed = MediaMeta(id: "tt1234567", kind: "series", name: "Title")
        var preview = seed
        preview.details = DetailsEnrichment(certification: "TV-14")
        store.rememberDetails(preview)
        XCTAssertEqual(store.detailSeed(for: seed).details, preview.details)
        XCTAssertNil(store.detailSeed(for: makeMovie(id: seed.id, name: seed.name)).details)
        XCTAssertNil(store.savedMeta(kind: seed.kind, id: seed.id))
        let other = try store.createProfile(name: "Second", color: .ocean, copyAddons: true)
        store.switchProfile(to: other.id)
        XCTAssertNil(store.detailSeed(for: seed).details)
    }

    func testStreamWarmupCoalescesAndRefreshReplacesCachedResponse() async throws {
        let count = LockedBox(0)
        let session = StubURLProtocol.jsonSession { _ in
            count.withLock { $0 += 1 }
            return (200, Data(#"{"streams":[{"url":"https://cdn.example/movie.mkv"}]}"#.utf8))
        }
        let client = AddonClient(session: session)
        let addon = makeAddon(id: "streams", name: "Streams", baseURL: "https://streams.test", resources: ["stream"])
        async let warm = client.fetchStreams(addon: addon, kind: "movie", videoId: "tt1234567")
        async let picker = client.fetchStreams(addon: addon, kind: "movie", videoId: "tt1234567")
        let sources = try await (warm, picker)
        XCTAssertEqual(sources.0.count, 1)
        XCTAssertEqual(sources.1.count, 1)
        XCTAssertEqual(count.value, 1)
        _ = try await client.fetchStreams(addon: addon, kind: "movie", videoId: "tt1234567", bypassCache: true)
        _ = try await client.fetchStreams(addon: addon, kind: "movie", videoId: "tt1234567")
        XCTAssertEqual(count.value, 2)
        _ = try await client.isolatedClient().fetchStreams(addon: addon, kind: "movie", videoId: "tt1234567")
        XCTAssertEqual(count.value, 3)
    }

    func testAddonResponseCacheSingleflightAndInvalidation() async throws {
        let requestCount = LockedBox(0)
        let session = StubURLProtocol.jsonSession { _ in
            let count = requestCount.withLock { value -> Int in
                value += 1
                return value
            }
            Thread.sleep(forTimeInterval: 0.05)
            return (200, Data(#"{"meta":{"id":"tt_cache","type":"movie","name":"Hit \#(count)"}}"#.utf8))
        }

        let client = AddonClient(session: session, cacheTTLOverride: .seconds(60))
        let addon = makeAddon(id: "org.cache", name: "CacheAddon", baseURL: "https://cache.local", resources: ["meta"])

        async let first = client.fetchMeta(addon: addon, kind: "movie", id: "tt_cache")
        async let second = client.fetchMeta(addon: addon, kind: "movie", id: "tt_cache")
        let (m1, m2) = try await (first, second)
        XCTAssertEqual(m1.name, m2.name)
        XCTAssertEqual(requestCount.value, 1)

        _ = try await client.fetchMeta(addon: addon, kind: "movie", id: "tt_cache")
        XCTAssertEqual(requestCount.value, 1)

        await client.invalidateCache()
        _ = try await client.fetchMeta(addon: addon, kind: "movie", id: "tt_cache")
        XCTAssertEqual(requestCount.value, 2)
    }

    func testReleaseProbeEarlyExitsWithoutWaitingForSlowAddon() async {
        let session = URLSession(configuration: StubURLProtocol.configuration { request in
            if request.url?.host == "slow-rel.local" {
                return .hang
            }
            let body = #"{"streams":[{"name":"1080p","url":"https://cdn.example/movie-1080p.mkv"}]}"#
            return try .respond(
                status: 200,
                data: Data(body.utf8),
                headers: ["Content-Type": "application/json"],
                to: request
            )
        })

        let client = AddonClient(session: session)
        let slowAddon = makeAddon(id: "org.rel.slow", name: "SlowRel", baseURL: "https://slow-rel.local", resources: ["stream"])
        let fastAddon = makeAddon(id: "org.rel.fast", name: "FastRel", baseURL: "https://fast-rel.local", resources: ["stream"])
        let movie = makeMovie(id: "tt3030001", name: "Fast Release")
        let target = DigitalReleaseNotificationEngine.ReleaseTarget(
            key: DigitalReleaseNotificationEngine.libraryKey(kind: movie.kind, id: movie.id),
            meta: movie,
            videoId: movie.primaryVideoId
        )

        let start = ContinuousClock.now
        let results = await DigitalReleaseNotificationEngine.probeTargets(
            [target],
            addons: [slowAddon, fastAddon],
            client: client
        )
        let elapsed = start.duration(to: .now)

        XCTAssertEqual(results.count, 1)
        XCTAssertEqual(results.first?.addonNames, ["FastRel"])
        XCTAssertLessThan(elapsed, .milliseconds(500))
    }

    func testSkipSegmentsStreamsFastProviderWithoutWaitingForSlowSibling() async {
        let session = URLSession(configuration: StubURLProtocol.configuration { request in
            if request.url?.host == "tidb.local" {
                return .hang
            }
            if request.url?.host == "idb.local" {
                let body = #"{"intro":{"start_sec":12,"end_sec":95}}"#
                return try .respond(
                    status: 200,
                    data: Data(body.utf8),
                    headers: ["Content-Type": "application/json"],
                    to: request
                )
            }
            return try .respond(status: 404, data: Data(), to: request)
        })

        let service = SkipSegmentService(
            session: session,
            introDBBase: "https://idb.local",
            theIntroDBBase: "https://tidb.local",
            aniSkipBase: "https://aniskip.local",
            armBase: "https://arm.local"
        )
        let query = SkipLookupQuery(imdbId: "tt0903747", season: 1, episode: 1)

        let start = ContinuousClock.now
        var firstBatch: [SkipSegment]?
        let stream = await service.streamSegments(
            for: query,
            episodeLength: 2400,
            fallbackGraceWindow: .milliseconds(50)
        )
        for await batch in stream {
            firstBatch = batch
            break
        }
        let elapsed = start.duration(to: .now)

        XCTAssertEqual(firstBatch?.count, 1)
        XCTAssertEqual(firstBatch?.first?.kind, .intro)
        XCTAssertEqual(firstBatch?.first?.source, .introDB)
        XCTAssertLessThan(elapsed, .milliseconds(500))
    }

    @MainActor
    func testDetailWatchSnapshotParityAndCacheInvalidation() {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let store = AppStore(profileURL: profileURL)
        let today = CalendarYMD(year: 2026, month: 6, day: 15)
        let videos = [
            VideoEpisode(id: "tt_s:0:1", title: "Special 1", season: 0, episode: 1, released: "2026-01-01"),
            VideoEpisode(id: "tt_s:0:2", title: "Special 2", season: 0, episode: 2, released: "2026-01-02"),
            VideoEpisode(id: "tt_s:1:1", title: "Pilot", season: 1, episode: 1, released: "2026-02-01"),
            VideoEpisode(id: "tt_s:1:2", title: "Second", season: 1, episode: 2, released: "2026-02-08"),
            VideoEpisode(id: "tt_s:1:3", title: "Future", season: 1, episode: 3, released: "2027-01-01"),
            VideoEpisode(id: "tt_s:2:1", title: "Season 2 Ep 1", season: 2, episode: 1, released: "2026-05-01"),
        ]
        let series = MediaMeta(id: "tt_s", kind: "series", name: "Test Show", videos: videos)

        store.markWatched(meta: series, episode: videos[2], watched: true)

        let snap1 = store.detailWatchSnapshot(for: series, on: today)
        let snap2 = store.detailWatchSnapshot(for: series, on: today)
        XCTAssertEqual(store.detailSnapshotBuildCountForTesting, 1)
        XCTAssertEqual(snap1.seasonStats, snap2.seasonStats)

        XCTAssertEqual(snap1.seasonStats(for: 1), SeasonWatchSummary(watched: 1, total: 3, allReleasedWatched: false))
        XCTAssertTrue(snap1.isWatched(videos[2]))
        XCTAssertFalse(snap1.isWatched(videos[3]))
        XCTAssertFalse(snap1.hasUnwatchedEpisodesBefore(videos[3]))
        XCTAssertTrue(snap1.hasUnwatchedEpisodesBefore(videos[5]))
        XCTAssertTrue(snap1.hasUnwatchedEpisodesBefore(videos[1]))

        store.markWatched(meta: series, episode: videos[3], watched: true)
        let snap3 = store.detailWatchSnapshot(for: series, on: today)
        XCTAssertEqual(store.detailSnapshotBuildCountForTesting, 2)
        XCTAssertEqual(snap3.seasonStats(for: 1), SeasonWatchSummary(watched: 2, total: 3, allReleasedWatched: true))
        XCTAssertFalse(snap3.hasUnwatchedEpisodesBefore(videos[5]))
    }

    @MainActor
    func testWatchStatsAndCalendarCachesInvalidateOnMutation() {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let store = AppStore(profileURL: profileURL)
        let movie = makeMovie(id: "tt_ws", name: "Stats Movie")
        let stream = makeStream()

        store.recordProgress(
            meta: movie,
            episode: nil,
            stream: stream,
            positionSeconds: 1800,
            durationSeconds: 3600,
            watched: false
        )

        let stats1 = store.watchStats(sort: .mostRewatched)
        let stats2 = store.watchStats(sort: .mostRewatched)
        XCTAssertEqual(stats1, stats2)
        XCTAssertEqual(store.watchStatsBuildCountForTesting, 1)

        _ = store.monthCalendarEpisodes(year: 2026, month: 6)
        _ = store.monthCalendarEpisodes(year: 2026, month: 6)
        XCTAssertEqual(store.calendarBuildCountForTesting, 1)

        store.markWatched(meta: movie, episode: nil, watched: true)
        _ = store.watchStats(sort: .mostRewatched)
        XCTAssertEqual(store.watchStatsBuildCountForTesting, 2)

        _ = store.monthCalendarEpisodes(year: 2026, month: 6)
        XCTAssertEqual(store.calendarBuildCountForTesting, 2)
    }

    @MainActor
    func testContinueWatchingHydrationIsBounded() async {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let inFlight = LockedBox(0)
        let peakInFlight = LockedBox(0)
        let fetchedCount = LockedBox(0)

        let session = StubURLProtocol.jsonSession { request in
            let current = inFlight.withLock { value -> Int in
                value += 1
                return value
            }
            peakInFlight.withLock { peak in
                if current > peak { peak = current }
            }
            fetchedCount.withLock { $0 += 1 }
            Thread.sleep(forTimeInterval: 0.04)
            inFlight.withLock { $0 -= 1 }

            let path = request.url?.path ?? ""
            let id = path.split(separator: "/").last?.replacingOccurrences(of: ".json", with: "") ?? "tt0"
            let body = #"{"meta":{"id":"\#(id)","type":"series","name":"Hydrated \#(id)","background":"https://img.example/bg-\#(id).jpg","videos":[{"id":"\#(id):1:1","title":"Ep 1","season":1,"episode":1}]}}"#
            return (200, Data(body.utf8))
        }

        let client = AddonClient(session: session)
        let store = AppStore(profileURL: profileURL, addonClient: client)
        let addon = makeAddon(id: "org.cw.test", name: "CW Addon", baseURL: "https://cw.local", resources: ["meta"])
        store.setAddonsForTesting([addon])

        let stream = makeStream()
        for i in 1...20 {
            let meta = MediaMeta(id: "tt\(10000 + i)", kind: "series", name: "Show \(i)")
            let ep = VideoEpisode(id: "tt\(10000 + i):1:1", title: "", season: 1, episode: 1)
            store.recordProgress(
                meta: meta,
                episode: ep,
                stream: stream,
                positionSeconds: 300,
                durationSeconds: 1800,
                watched: false
            )
        }

        await store.hydrateContinueWatchingMetadataIfNeeded()

        XCTAssertEqual(fetchedCount.value, AppStore.maxInitialContinueWatchingHydration)
        XCTAssertLessThanOrEqual(peakInFlight.value, AppStore.maxContinueWatchingHydrationConcurrency)
    }
}
