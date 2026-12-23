import Foundation
import XCTest

final class WatchedWatchlistTests: XCTestCase {
    private func makeTempProfileURL() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-watched-list-tests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
    }

    private func writeProfile(_ data: ProfileData, to url: URL) throws {
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        let encoded = try encoder.encode(data)
        try encoded.write(to: url, options: .atomic)
    }

    private func makeEpisode(
        id: String,
        season: Int,
        episode: Int,
        released: String
    ) -> VideoEpisode {
        VideoEpisode(
            id: id,
            title: "Ep \(episode)",
            season: season,
            episode: episode,
            released: released
        )
    }

    private func makeEntry(
        meta: MediaMeta,
        videoId: String,
        watched: Bool,
        positionSeconds: Double = 0,
        durationSeconds: Double = 1800,
        updatedAtMs: Int64
    ) -> WatchHistoryEntry {
        WatchHistoryEntry(
            meta: meta,
            videoId: videoId,
            positionSeconds: positionSeconds,
            durationSeconds: durationSeconds,
            watched: watched,
            timesWatched: watched ? 1 : 0,
            updatedAt: Date(timeIntervalSince1970: Double(updatedAtMs) / 1000.0)
        )
    }

    @MainActor
    func testWatchedMetasMoviesFilterWatchedOnlyWithoutSavedMeta() throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let today = CalendarYMD(year: 2026, month: 6, day: 1)
        let done = MediaMeta(
            id: "tt_done",
            kind: "movie",
            name: "Done Movie",
            poster: URL(string: "https://img.example/done.jpg")
        )
        let inProg = MediaMeta(id: "tt_prog", kind: "movie", name: "In Progress")
        let unwatched = MediaMeta(id: "tt_un", kind: "movie", name: "Unwatched")

        let profile = ProfileData(
            history: [
                makeEntry(meta: done, videoId: "tt_done", watched: true, positionSeconds: 0, durationSeconds: 5400, updatedAtMs: 200),
                makeEntry(meta: inProg, videoId: "tt_prog", watched: false, positionSeconds: 300, durationSeconds: 5400, updatedAtMs: 300),
                makeEntry(meta: unwatched, videoId: "tt_un", watched: false, positionSeconds: 0, durationSeconds: 5400, updatedAtMs: 400),
            ],
            libraryMigratedV2: true
        )
        try writeProfile(profile, to: profileURL)

        let store = AppStore(profileURL: profileURL)
        XCTAssertEqual(store.watchedMetas(on: today).map(\.id), ["tt_done"])

        store.clearHistory()
        XCTAssertTrue(store.watchedMetas(on: today).isEmpty)
    }

    @MainActor
    func testWatchedMetasSeriesRespectsReleasedAndInProgressEpisodes() throws {
        let today = CalendarYMD(year: 2026, month: 6, day: 1)
        let futureToday = CalendarYMD(year: 2026, month: 6, day: 15)

        let ep1 = makeEpisode(id: "tt_s1:1:1", season: 1, episode: 1, released: "2026-05-01")
        let ep2 = makeEpisode(id: "tt_s1:1:2", season: 1, episode: 2, released: "2026-05-15")
        let ep3Future = makeEpisode(id: "tt_s1:1:3", season: 1, episode: 3, released: "2026-06-10")
        let historyOnlySeries = MediaMeta(
            id: "tt_s1",
            kind: "series",
            name: "History Only Series",
            videos: [ep1, ep2, ep3Future]
        )

        let url1 = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: url1.deletingLastPathComponent()) }
        try writeProfile(
            ProfileData(
                history: [
                    makeEntry(meta: historyOnlySeries, videoId: "tt_s1:1:2", watched: true, updatedAtMs: 500),
                    makeEntry(meta: MediaMeta(id: "tt_s1", kind: "series", name: ""), videoId: "tt_s1:1:1", watched: true, updatedAtMs: 100),
                ],
                libraryMigratedV2: true
            ),
            to: url1
        )
        let store1 = AppStore(profileURL: url1)
        XCTAssertEqual(store1.watchedMetas(on: today).map(\.id), ["tt_s1"])
        XCTAssertTrue(store1.watchedMetas(on: futureToday).isEmpty)

        let url2 = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: url2.deletingLastPathComponent()) }
        let s2 = MediaMeta(
            id: "tt_s2",
            kind: "series",
            name: "Incomplete",
            videos: [
                makeEpisode(id: "tt_s2:1:1", season: 1, episode: 1, released: "2026-05-01"),
                makeEpisode(id: "tt_s2:1:2", season: 1, episode: 2, released: "2026-05-10"),
            ]
        )
        try writeProfile(
            ProfileData(
                history: [
                    makeEntry(meta: s2, videoId: "tt_s2:1:1", watched: true, updatedAtMs: 100),
                ],
                savedMetas: [WatchlistConstants.savedMetaKey(kind: "series", id: "tt_s2"): s2],
                libraryMigratedV2: true
            ),
            to: url2
        )
        let store2 = AppStore(profileURL: url2)
        XCTAssertTrue(store2.watchedMetas(on: today).isEmpty)

        store2.recordProgress(
            meta: s2,
            episode: s2.videos[1],
            stream: StreamSource(
                addonName: "Test",
                name: "1080p",
                description: "",
                label: "1080p",
                url: URL(string: "https://stream.example/ep2.mp4")!
            ),
            positionSeconds: 120,
            durationSeconds: 1800,
            watched: false
        )
        XCTAssertTrue(store2.watchedMetas(on: today).isEmpty)

        let url3 = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: url3.deletingLastPathComponent()) }
        let s3 = MediaMeta(
            id: "tt_s3",
            kind: "series",
            name: "Rewatching",
            videos: [
                makeEpisode(id: "tt_s3:1:1", season: 1, episode: 1, released: "2026-05-01"),
                makeEpisode(id: "tt_s3:1:2", season: 1, episode: 2, released: "2026-06-20"),
            ]
        )
        try writeProfile(
            ProfileData(
                history: [
                    makeEntry(meta: s3, videoId: "tt_s3:1:1", watched: true, updatedAtMs: 100),
                    makeEntry(meta: s3, videoId: "tt_s3:1:2", watched: false, positionSeconds: 60, durationSeconds: 1800, updatedAtMs: 150),
                ],
                libraryMigratedV2: true
            ),
            to: url3
        )
        let store3 = AppStore(profileURL: url3)
        XCTAssertTrue(store3.watchedMetas(on: today).isEmpty)
    }

    @MainActor
    func testWatchedMetasOrdersByUpdatedAtAndFallsBackToHistoryOrder() throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let today = CalendarYMD(year: 2026, month: 6, day: 1)
        func movie(_ id: String, _ name: String) -> MediaMeta {
            MediaMeta(id: id, kind: "movie", name: name)
        }

        try writeProfile(
            ProfileData(
                history: [
                    makeEntry(meta: movie("tt_old_ts", "Zulu"), videoId: "tt_old_ts", watched: true, durationSeconds: 100, updatedAtMs: 100_000),
                    makeEntry(meta: movie("tt_new_ts", "Alpha"), videoId: "tt_new_ts", watched: true, durationSeconds: 100, updatedAtMs: 500_000),
                    makeEntry(meta: movie("tt_legacy_first", "Charlie"), videoId: "tt_legacy_first", watched: true, durationSeconds: 100, updatedAtMs: 0),
                    makeEntry(meta: movie("tt_legacy_second", "Bravo"), videoId: "tt_legacy_second", watched: true, durationSeconds: 100, updatedAtMs: 0),
                ],
                libraryMigratedV2: true
            ),
            to: profileURL
        )

        let store = AppStore(profileURL: profileURL)
        XCTAssertEqual(
            store.watchedMetas(on: today).map(\.id),
            ["tt_new_ts", "tt_old_ts", "tt_legacy_first", "tt_legacy_second"]
        )
        XCTAssertEqual(
            store.sortedListMetas(for: .watched, kindFilter: nil, sort: .lastWatched).map(\.id),
            ["tt_new_ts", "tt_old_ts", "tt_legacy_first", "tt_legacy_second"]
        )
        XCTAssertEqual(
            store.sortedListMetas(for: .watched, kindFilter: nil, sort: .name).map(\.id),
            ["tt_new_ts", "tt_legacy_second", "tt_legacy_first", "tt_old_ts"]
        )
        XCTAssertEqual(
            store.sortedListMetas(for: .watched, kindFilter: nil, sort: .nameReverse).map(\.id),
            ["tt_old_ts", "tt_legacy_first", "tt_legacy_second", "tt_new_ts"]
        )
    }

    @MainActor
    func testWatchedMetasFillsMissingMetadataAndIncludesLocalMovies() throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let today = CalendarYMD(year: 2026, month: 6, day: 1)
        let savedPoster = URL(string: "https://img.example/saved.jpg")!
        let savedBackground = URL(string: "https://img.example/saved-bg.jpg")!
        let siblingPoster = URL(string: "https://img.example/sibling.jpg")!
        let siblingBackground = URL(string: "https://img.example/sibling-bg.jpg")!

        let savedMovie = MediaMeta(
            id: "tt_saved",
            kind: "movie",
            name: "From Saved",
            poster: savedPoster,
            background: savedBackground
        )
        let localMovie = MediaMeta(
            id: "file:///tmp/watched.mkv",
            kind: "local",
            name: "watched.mkv"
        )

        try writeProfile(
            ProfileData(
                history: [
                    makeEntry(
                        meta: MediaMeta(id: "tt_saved", kind: "movie", name: ""),
                        videoId: "tt_saved",
                        watched: true,
                        durationSeconds: 100,
                        updatedAtMs: 300_000
                    ),
                    makeEntry(
                        meta: MediaMeta(id: "tt_sibling", kind: "movie", name: "   "),
                        videoId: "tt_sibling",
                        watched: true,
                        durationSeconds: 100,
                        updatedAtMs: 200_000
                    ),
                    makeEntry(
                        meta: MediaMeta(
                            id: "tt_sibling",
                            kind: "movie",
                            name: "From Sibling",
                            poster: siblingPoster,
                            background: siblingBackground
                        ),
                        videoId: "tt_sibling",
                        watched: false,
                        positionSeconds: 0,
                        durationSeconds: 0,
                        updatedAtMs: 100_000
                    ),
                    makeEntry(
                        meta: localMovie,
                        videoId: "file:///tmp/watched.mkv",
                        watched: true,
                        durationSeconds: 100,
                        updatedAtMs: 100_000
                    ),
                ],
                savedMetas: [WatchlistConstants.savedMetaKey(kind: "movie", id: "tt_saved"): savedMovie],
                libraryMigratedV2: true
            ),
            to: profileURL
        )

        let store = AppStore(profileURL: profileURL)
        let metas = store.watchedMetas(on: today)
        XCTAssertEqual(metas.map(\.id), ["tt_saved", "tt_sibling", "file:///tmp/watched.mkv"])
        XCTAssertEqual(metas[0].name, "From Saved")
        XCTAssertEqual(metas[0].poster, savedPoster)
        XCTAssertEqual(metas[0].background, savedBackground)
        XCTAssertEqual(metas[1].name, "From Sibling")
        XCTAssertEqual(metas[1].poster, siblingPoster)
        XCTAssertEqual(metas[1].background, siblingBackground)
        XCTAssertEqual(store.sortedListMetas(for: .watched, kindFilter: "local", sort: .lastWatched).map(\.id), ["file:///tmp/watched.mkv"])
        XCTAssertEqual(store.sortedListMetas(for: .watched, kindFilter: "movie", sort: .lastWatched).map(\.id), ["tt_saved", "tt_sibling"])
    }

    func testEntryNeedsWatchedMetadataHydrationCoversAllCases() {
        let localEntry = makeEntry(
            meta: MediaMeta(id: "local-1", kind: "local", name: ""),
            videoId: "local-1",
            watched: true,
            updatedAtMs: 100
        )
        XCTAssertFalse(localEntry.needsWatchedMetadataHydration(hasSeriesVideos: false))

        let unwatchedSlim = makeEntry(
            meta: MediaMeta(id: "tt1", kind: "movie", name: ""),
            videoId: "tt1",
            watched: false,
            updatedAtMs: 100
        )
        XCTAssertFalse(unwatchedSlim.needsWatchedMetadataHydration(hasSeriesVideos: false))

        let missingPoster = makeEntry(
            meta: MediaMeta(id: "tt2", kind: "movie", name: "Movie"),
            videoId: "tt2",
            watched: true,
            updatedAtMs: 100
        )
        XCTAssertTrue(missingPoster.needsWatchedMetadataHydration(hasSeriesVideos: false))

        let emptyName = makeEntry(
            meta: MediaMeta(
                id: "tt3",
                kind: "movie",
                name: "   ",
                poster: URL(string: "https://img.example/p.jpg")
            ),
            videoId: "tt3",
            watched: true,
            updatedAtMs: 100
        )
        XCTAssertTrue(emptyName.needsWatchedMetadataHydration(hasSeriesVideos: false))

        let slimSeries = makeEntry(
            meta: MediaMeta(
                id: "tt4",
                kind: "series",
                name: "Show",
                poster: URL(string: "https://img.example/s.jpg")
            ),
            videoId: "tt4:1:1",
            watched: true,
            updatedAtMs: 100
        )
        XCTAssertTrue(slimSeries.needsWatchedMetadataHydration(hasSeriesVideos: false))
        XCTAssertFalse(slimSeries.needsWatchedMetadataHydration(hasSeriesVideos: true))

        let completeMovie = makeEntry(
            meta: MediaMeta(
                id: "tt5",
                kind: "movie",
                name: "Complete",
                poster: URL(string: "https://img.example/c.jpg")
            ),
            videoId: "tt5",
            watched: true,
            updatedAtMs: 100
        )
        XCTAssertFalse(completeMovie.needsWatchedMetadataHydration(hasSeriesVideos: false))
    }

    @MainActor
    func testWatchedSortScopingResolutionAndReservedNameWithLegacySurvival() throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let legacy = CustomList(
            id: "list_legacy_watched",
            name: "Watched",
            position: 0,
            updatedAtMs: 1_000,
            removed: false
        )
        try writeProfile(
            ProfileData(
                customLists: [legacy],
                libraryMigratedV2: true
            ),
            to: profileURL
        )

        let store = AppStore(profileURL: profileURL)

        XCTAssertEqual(
            LibrarySort.availableOptions(for: .watched),
            [.lastWatched, .name, .nameReverse]
        )
        XCTAssertEqual(LibrarySort.lastAdded.resolved(for: .watched), .lastWatched)
        XCTAssertEqual(LibrarySort.watched.resolved(for: .watched), .lastWatched)
        XCTAssertEqual(LibrarySort.notWatched.resolved(for: .watched), .lastWatched)
        XCTAssertEqual(LibrarySort.name.resolved(for: .watched), .name)
        XCTAssertEqual(LibrarySort.nameReverse.resolved(for: .watched), .nameReverse)
        XCTAssertEqual(store.resolveWatchlistView(.watched), .watched)

        XCTAssertEqual(store.customList(byId: legacy.id)?.name, "Watched")
        XCTAssertEqual(store.activeCustomLists.map(\.id), ["list_legacy_watched"])

        XCTAssertThrowsError(try store.createCustomList(name: "watched", nowMs: 1_100)) { error in
            XCTAssertEqual(error as? CustomListError, .reservedName)
        }
        XCTAssertThrowsError(try store.createCustomList(name: "Watched", nowMs: 1_100)) { error in
            XCTAssertEqual(error as? CustomListError, .reservedName)
        }

        let classics = try store.createCustomList(name: "Classics", nowMs: 1_150)
        XCTAssertThrowsError(try store.renameCustomList(id: classics.id, newName: "watched", nowMs: 1_200)) { error in
            XCTAssertEqual(error as? CustomListError, .reservedName)
        }
        XCTAssertThrowsError(try store.renameCustomList(id: classics.id, newName: "Watched", nowMs: 1_200)) { error in
            XCTAssertEqual(error as? CustomListError, .reservedName)
        }

        XCTAssertTrue(store.deleteCustomList(id: legacy.id, nowMs: 1_300))
        XCTAssertNil(store.customList(byId: legacy.id))
        XCTAssertEqual(store.activeCustomLists.map(\.id), [classics.id])
    }

    @MainActor
    func testHydrateWatchedMetadataDeduplicatesSkipsLocalAndClearsCacheOnSync() async throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        final class FetchRecorder: @unchecked Sendable {
            private let lock = NSLock()
            private var paths: [String] = []
            var seriesEpisodeCount = 1

            func record(_ path: String) {
                lock.lock()
                paths.append(path)
                lock.unlock()
            }

            func snapshot() -> [String] {
                lock.lock()
                defer { lock.unlock() }
                return paths
            }
        }

        let recorder = FetchRecorder()
        WatchedHydrationMockURLProtocol.setHandler { request in
            let path = request.url?.path ?? ""
            recorder.record(path)
            if path.contains("/meta/movie/tt_hyd_movie.json") {
                let body = """
                {
                  "meta": {
                    "id": "tt_hyd_movie",
                    "type": "movie",
                    "name": "Hydrated Movie",
                    "poster": "https://img.example/hyd-movie.jpg"
                  }
                }
                """
                return (200, Data(body.utf8))
            }
            if path.contains("/meta/series/tt_hyd_series.json") {
                let videosJSON: String
                if recorder.seriesEpisodeCount == 1 {
                    videosJSON = """
                    [{ "id": "tt_hyd_series:1:1", "title": "Ep 1", "season": 1, "episode": 1, "released": "2026-05-01T00:00:00Z" }]
                    """
                } else {
                    videosJSON = """
                    [
                      { "id": "tt_hyd_series:1:1", "title": "Ep 1", "season": 1, "episode": 1, "released": "2026-05-01T00:00:00Z" },
                      { "id": "tt_hyd_series:1:2", "title": "Ep 2", "season": 1, "episode": 2, "released": "2026-05-10T00:00:00Z" }
                    ]
                    """
                }
                let body = """
                {
                  "meta": {
                    "id": "tt_hyd_series",
                    "type": "series",
                    "name": "Hydrated Series",
                    "poster": "https://img.example/hyd-series.jpg",
                    "videos": \(videosJSON)
                  }
                }
                """
                return (200, Data(body.utf8))
            }
            return (404, Data("{}".utf8))
        }
        defer { WatchedHydrationMockURLProtocol.setHandler(nil) }

        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [WatchedHydrationMockURLProtocol.self]
        let mockClient = AddonClient(session: URLSession(configuration: config))

        let mockAddon = Addon(
            manifestId: "org.test.meta",
            name: "Test Meta",
            url: URL(string: "https://addon.example/manifest.json")!,
            types: ["movie", "series"],
            catalogs: [],
            resources: [AddonResource(name: "meta", types: ["movie", "series"], prefixes: ["tt"])]
        )

        try writeProfile(
            ProfileData(
                addons: [mockAddon],
                history: [
                    makeEntry(
                        meta: MediaMeta(id: "tt_hyd_movie", kind: "movie", name: ""),
                        videoId: "tt_hyd_movie",
                        watched: true,
                        updatedAtMs: 300_000
                    ),
                    makeEntry(
                        meta: MediaMeta(
                            id: "tt_hyd_series",
                            kind: "series",
                            name: "Hydrated Series",
                            poster: URL(string: "https://img.example/hyd-series.jpg")
                        ),
                        videoId: "tt_hyd_series:1:1",
                        watched: true,
                        updatedAtMs: 200_000
                    ),
                    makeEntry(
                        meta: MediaMeta(id: "file:///tmp/local.mkv", kind: "local", name: ""),
                        videoId: "file:///tmp/local.mkv",
                        watched: true,
                        updatedAtMs: 100_000
                    ),
                ],
                libraryMigratedV2: true
            ),
            to: profileURL
        )

        let today = CalendarYMD(year: 2026, month: 6, day: 1)
        let store = AppStore(profileURL: profileURL, addonClient: mockClient)

        XCTAssertEqual(store.watchedMetas(on: today).map(\.id), ["tt_hyd_movie", "file:///tmp/local.mkv"])

        await store.hydrateWatchedMetadataIfNeeded()

        let fetchedFirst = recorder.snapshot()
        XCTAssertEqual(fetchedFirst.count, 2)
        XCTAssertTrue(fetchedFirst.contains(where: { $0.contains("/meta/movie/tt_hyd_movie.json") }))
        XCTAssertTrue(fetchedFirst.contains(where: { $0.contains("/meta/series/tt_hyd_series.json") }))

        let hydrated = store.watchedMetas(on: today)
        XCTAssertEqual(hydrated.map(\.id), ["tt_hyd_movie", "tt_hyd_series", "file:///tmp/local.mkv"])
        XCTAssertEqual(hydrated[0].name, "Hydrated Movie")
        XCTAssertEqual(hydrated[0].poster, URL(string: "https://img.example/hyd-movie.jpg"))

        await store.hydrateWatchedMetadataIfNeeded()
        XCTAssertEqual(recorder.snapshot().count, 2)

        _ = store.applySyncPull(
            SyncPullResponse(
                cursor: 5,
                progress: [
                    SyncProgressRecord(
                        kind: "movie",
                        metaId: "tt_hyd_movie_2",
                        videoId: "tt_hyd_movie_2",
                        title: "",
                        poster: nil,
                        positionMs: 0,
                        durationMs: 1800_000,
                        watched: true,
                        timesWatched: 1,
                        updatedAtMs: 400_000,
                        removed: false
                    )
                ],
                library: [],
                lists: [],
                listItems: [],
                releaseNotifications: []
            )
        )
        await store.hydrateWatchedMetadataIfNeeded()
        XCTAssertTrue(recorder.snapshot().contains(where: { $0.contains("/meta/movie/tt_hyd_movie_2.json") }))
    }
}

private final class WatchedHydrationMockURLProtocol: URLProtocol {
    private final class HandlerBox: @unchecked Sendable {
        private let lock = NSLock()
        private var handler: (@Sendable (URLRequest) -> (Int, Data))?

        func set(_ newHandler: (@Sendable (URLRequest) -> (Int, Data))?) {
            lock.lock()
            handler = newHandler
            lock.unlock()
        }

        func get() -> (@Sendable (URLRequest) -> (Int, Data))? {
            lock.lock()
            defer { lock.unlock() }
            return handler
        }
    }

    private static let handlerBox = HandlerBox()

    static func setHandler(_ newHandler: (@Sendable (URLRequest) -> (Int, Data))?) {
        handlerBox.set(newHandler)
    }

    override class func canInit(with request: URLRequest) -> Bool {
        true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        let activeHandler = Self.handlerBox.get()
        let (status, data) = activeHandler?(request) ?? (500, Data())
        let response = HTTPURLResponse(
            url: request.url!,
            statusCode: status,
            httpVersion: "HTTP/1.1",
            headerFields: ["Content-Type": "application/json"]
        )!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}
