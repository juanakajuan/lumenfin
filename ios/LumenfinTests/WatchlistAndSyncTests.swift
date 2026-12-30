import Foundation
import XCTest

final class WatchlistAndSyncTests: XCTestCase {
    @MainActor
    func testRatingsPersistPerProfileAndRetainSharedMetadata() async throws {
        let url = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = AppStore(profileURL: url)
        let movie = makeMovie(id: "same", name: "Film")
        let show = makeSeries(id: "same", name: "Show")
        store.setRating(.four, for: movie)
        store.setRating(.two, for: show)
        store.setRating(.five, for: movie)
        store.flushPendingSave()
        for _ in 0..<100 {
            if FileManager.default.fileExists(atPath: url.path) { break }
            try await Task.sleep(for: .milliseconds(10))
        }
        let restored = AppStore(profileURL: url)
        XCTAssertEqual(restored.rating(for: movie), .five)
        XCTAssertEqual(restored.rating(for: show), .two)
        XCTAssertEqual(restored.sortedListMetas(for: .rated, kindFilter: "series", sort: .lastRated), [show])
        restored.setRating(.one, for: show)
        XCTAssertEqual(restored.sortedListMetas(for: .rated, kindFilter: nil, sort: .highestRated), [movie, show])
        XCTAssertEqual(restored.sortedListMetas(for: .rated, kindFilter: nil, sort: .lastRated), [show, movie])
        let exported = try await restored.exportAccountDataJSON()
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let account = try decoder.decode(AccountExport.self, from: exported)
        XCTAssertEqual(account.profiles.first?.ratings.count, 2)
        restored.addToList(WatchlistConstants.favoritesId, meta: movie)
        restored.setRating(nil, for: movie)
        XCTAssertEqual(restored.listMetas(for: WatchlistConstants.favoritesId).first?.meta.name, movie.name)
        XCTAssertEqual(restored.sortedListMetas(for: .rated, kindFilter: nil, sort: .lastRated), [show])
        let other = try restored.createProfile(name: "Other", color: .ocean, copyAddons: false)
        restored.switchProfile(to: other.id)
        XCTAssertNil(restored.rating(for: show))
    }

    @MainActor
    func testRatingPromptRequiresUnratedCompletedMovieOrFinalEpisode() {
        let url = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = AppStore(profileURL: url)
        let movie = makeMovie(id: "movie", name: "Film")
        let series = makeSeries(id: "series", name: "Show", videos: [
            makeEpisode(id: "a", season: 1, episode: 1, title: "First", released: nil),
            makeEpisode(id: "b", season: 2, episode: 1, title: "Last", released: nil)
        ])
        XCTAssertFalse(store.shouldPromptRating(for: movie, videoId: movie.id, completed: false))
        XCTAssertTrue(store.shouldPromptRating(for: movie, videoId: movie.id, completed: true))
        XCTAssertFalse(store.shouldPromptRating(for: series, videoId: "a", completed: true))
        XCTAssertTrue(store.shouldPromptRating(for: series, videoId: "b", completed: true))
        store.setRating(.three, for: series)
        XCTAssertFalse(store.shouldPromptRating(for: series, videoId: "b", completed: true))
        let local = MediaMeta(id: "file", kind: "local", name: "File")
        store.setRating(.one, for: local)
        XCTAssertNil(store.rating(for: local))
        XCTAssertFalse(store.shouldPromptRating(for: local, videoId: local.id, completed: true))
    }

    @MainActor
    func testRatingSyncRejectsInvalidStarsAndStaleUpdatesAfterRemoval() throws {
        let url = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = AppStore(profileURL: url)
        let movie = makeMovie(id: "tt1", name: "Film")
        let json = #"{"ratings":[{"kind":"movie","meta_id":"tt1","title":"Film","poster":null,"stars":4,"updated_at_ms":123}]}"#
        let pull = try JSONDecoder().decode(SyncPullResponse.self, from: Data(json.utf8))
        _ = store.applySyncPull(pull)
        XCTAssertEqual(store.rating(for: movie), .four)
        for invalid in [0, 6] {
            let bad = json.replacingOccurrences(of: ":4,", with: ":\(invalid),")
            XCTAssertThrowsError(try JSONDecoder().decode(SyncPullResponse.self, from: Data(bad.utf8)))
        }
        store.setRating(.five, for: movie)
        let (_, staleAck) = store.buildSyncPushPayload()
        store.setRating(nil, for: movie)
        _ = store.applySyncPull(pull)
        XCTAssertNil(store.rating(for: movie))
        let (payload, ack) = store.buildSyncPushPayload()
        XCTAssertGreaterThan(try XCTUnwrap(ack.ratings.first?.seq), try XCTUnwrap(staleAck.ratings.first?.seq))
        let removal = try XCTUnwrap(payload.ratings.first)
        let wire = try XCTUnwrap(JSONSerialization.jsonObject(with: JSONEncoder().encode(removal)) as? [String: Any])
        XCTAssertTrue(wire["stars"] is NSNull)
        XCTAssertTrue(wire["poster"] is NSNull)
        XCTAssertEqual(wire["meta_id"] as? String, movie.id)
    }

    @MainActor
    func testExistingProfileBackfillsRatingsOnceWithoutRewindingCursor() async throws {
        let url = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let store = AppStore(profileURL: url)
        let recorder = RequestRecorder()
        let base = URL(string: "http://127.0.0.1:8787")!
        let client = LumenfinSyncClient(baseURL: base, authToken: "test", session: StubURLProtocol.jsonSession(handler: recorder.handle))
        store.configureSyncSessionForTesting(serverURL: base.absoluteString, token: "test", cursor: 40, client: client)
        await store.syncNow(pushLocal: false)
        await store.syncNow(pushLocal: false)
        XCTAssertEqual(recorder.recordedEndpoints(), ["GET /v1/sync/pull?since=0", "GET /v1/sync/pull?since=40"])
        XCTAssertEqual(store.currentSyncCursorForTesting, 40)
    }

    func testRatingsPushSplitsLargeBatchesAndReportsAppliedCount() async throws {
        let session = StubURLProtocol.jsonSession { request in
            let body = try? JSONDecoder().decode(SyncPullResponse.self, from: request.readBody())
            guard let records = body?.ratings, !records.isEmpty,
                  records.count <= LumenfinSyncClient.pushBatchChunkSize else { return (400, Data()) }
            return (200, Data("{\"applied_ratings\":\(records.count)}".utf8))
        }
        let client = LumenfinSyncClient(baseURL: URL(string: "http://127.0.0.1:8787")!, authToken: "test", session: session)
        let records = (0...LumenfinSyncClient.pushBatchChunkSize).map {
            SyncRatingRecord(kind: "movie", metaId: String($0), title: "Film", poster: nil, stars: .three, updatedAtMs: 10)
        }
        let response = try await client.pushBatch(progress: [], library: [], ratings: records)
        XCTAssertEqual(response.appliedRatings, records.count)
    }

    private func makeTempProfileURL() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-watchlist-tests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
    }

    private func makeEpisode(
        id: String,
        season: Int,
        episode: Int,
        title: String,
        released: String?
    ) -> VideoEpisode {
        VideoEpisode(
            id: id,
            title: title,
            season: season,
            episode: episode,
            released: released
        )
    }

    private func makeSeries(
        id: String,
        kind: String = "series",
        name: String,
        videos: [VideoEpisode] = []
    ) -> MediaMeta {
        MediaMeta(
            id: id,
            kind: kind,
            name: name,
            poster: URL(string: "https://img.example/\(id).jpg"),
            videos: videos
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

    @MainActor
    func testSmartMigrationRoutesLegacyLibraryForActiveAndInactiveProfilesAndIsIdempotent() throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let localVideo = MediaMeta(id: "file:///videos/home.mkv", kind: "local", name: "home.mkv")
        let startedSeries = makeSeries(id: "tt_s_started", name: "Started Show")
        let notifiedSeries = makeSeries(id: "tt_s_notified", name: "Notified Show")
        let startedAnime = makeSeries(id: "kitsu:99", kind: "anime", name: "Started Anime")
        let unwatchedSeries = makeSeries(id: "tt_s_unwatched", name: "Queued Show")
        let watchedMovie = makeMovie(id: "tt_m_watched", name: "Loved Movie")
        let unwatchedMovie = makeMovie(id: "tt_m_unwatched", name: "Queued Movie")

        let mainData = ProfileData(
            library: [
                localVideo,
                localVideo,
                startedSeries,
                notifiedSeries,
                startedAnime,
                unwatchedSeries,
                watchedMovie,
                unwatchedMovie,
            ],
            history: [
                WatchHistoryEntry(
                    meta: startedSeries,
                    videoId: "tt_s_started:1:1",
                    positionSeconds: 420,
                    durationSeconds: 1800,
                    watched: false,
                    timesWatched: 0,
                    updatedAt: Date(timeIntervalSince1970: 4)
                ),
                WatchHistoryEntry(
                    meta: startedAnime,
                    videoId: "kitsu:99:1",
                    positionSeconds: 120,
                    durationSeconds: 1440,
                    watched: false,
                    timesWatched: 0,
                    updatedAt: Date(timeIntervalSince1970: 5)
                ),
                WatchHistoryEntry(
                    meta: watchedMovie,
                    videoId: "tt_m_watched",
                    positionSeconds: 7200,
                    durationSeconds: 7200,
                    watched: true,
                    timesWatched: 1,
                    updatedAt: Date(timeIntervalSince1970: 6)
                ),
            ],
            episodeNotifications: [
                EpisodeNotificationEngine.libraryKey(kind: "series", id: "tt_s_notified")
            ],
            libraryUpdatedAtMs: [
                "series::tt_s_started": 5_000,
                "movie::tt_m_watched": 7_000,
            ],
            libraryRemovedAtMs: [
                "movie::tt_old_removed": 3_000,
            ],
            libraryMigratedV2: false
        )

        let guestId = try ProfileId.parse("prof_guest")
        let guestMovie = makeMovie(id: "tt_guest_m", name: "Guest Movie")
        let guestData = ProfileData(
            library: [guestMovie],
            libraryUpdatedAtMs: ["movie::tt_guest_m": 8_000],
            libraryMigratedV2: false
        )

        let multi = MultiProfileStoreData(
            activeProfileId: .main,
            profiles: [
                StoredProfile(meta: .mainDefault(), data: mainData),
                StoredProfile(
                    meta: ProfileMeta(id: guestId, name: "Guest", avatarColor: .amber),
                    data: guestData
                ),
            ]
        )

        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        try FileManager.default.createDirectory(
            at: profileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try encoder.encode(multi).write(to: profileURL, options: .atomic)

        let store = AppStore(profileURL: profileURL)

        XCTAssertTrue(store.libraryMigratedV2)
        XCTAssertTrue(store.library.isEmpty)
        XCTAssertEqual(store.localFiles.count, 1)
        XCTAssertEqual(store.localFiles.first?.id, "file:///videos/home.mkv")

        XCTAssertTrue(store.isFollowing(kind: "series", id: "tt_s_started"))
        XCTAssertTrue(store.isFollowing(kind: "series", id: "tt_s_notified"))
        XCTAssertTrue(store.isFollowing(kind: "anime", id: "kitsu:99"))
        XCTAssertTrue(store.isInWatchLater(kind: "series", id: "tt_s_unwatched"))
        XCTAssertTrue(store.isInFavorites(kind: "movie", id: "tt_m_watched"))
        XCTAssertTrue(store.isInWatchLater(kind: "movie", id: "tt_m_unwatched"))

        XCTAssertEqual(
            store.listItems[WatchlistConstants.listItemKey(listId: WatchlistConstants.followingId, kind: "series", id: "tt_s_started")]?.addedAtMs,
            5_000
        )
        XCTAssertEqual(
            store.listItems[WatchlistConstants.listItemKey(listId: WatchlistConstants.favoritesId, kind: "movie", id: "tt_m_watched")]?.addedAtMs,
            7_000
        )
        XCTAssertFalse(store.migrateLegacyLibraryToLists(nowMs: 10_000))

        let guestStored = store.profiles.first(where: { $0.id == guestId })?.data
        XCTAssertEqual(guestStored?.libraryMigratedV2, true)
        XCTAssertEqual(guestStored?.library.isEmpty, true)
        let guestItemKey = WatchlistConstants.listItemKey(
            listId: WatchlistConstants.watchLaterId,
            kind: "movie",
            id: "tt_guest_m"
        )
        XCTAssertEqual(guestStored?.listItems[guestItemKey]?.removed, false)
        XCTAssertEqual(guestStored?.listItems[guestItemKey]?.addedAtMs, 8_000)
    }

    @MainActor
    func testCustomListCRUDValidationMonotonicLWWAndOrphanPruning() throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }
        let store = AppStore(profileURL: profileURL)

        XCTAssertThrowsError(try store.createCustomList(name: "   ")) { error in
            XCTAssertEqual(error as? CustomListError, .emptyName)
        }
        XCTAssertThrowsError(try store.createCustomList(name: String(repeating: "a", count: 61))) { error in
            XCTAssertEqual(error as? CustomListError, .nameTooLong(60))
        }
        XCTAssertThrowsError(try store.createCustomList(name: "Watch Later")) { error in
            XCTAssertEqual(error as? CustomListError, .reservedName)
        }
        XCTAssertThrowsError(try store.createCustomList(name: "favorites")) { error in
            XCTAssertEqual(error as? CustomListError, .reservedName)
        }

        let dune = makeMovie(id: "tt_dune", name: "Dune")
        let sciFi = try store.createCustomList(name: "  Sci-Fi  ", attachMeta: dune, nowMs: 1_000)
        XCTAssertEqual(sciFi.name, "Sci-Fi")
        XCTAssertTrue(sciFi.id.hasPrefix("list_"))
        XCTAssertTrue(store.isInList(sciFi.id, meta: dune))
        XCTAssertNotNil(store.savedMeta(kind: "movie", id: "tt_dune"))

        XCTAssertThrowsError(try store.createCustomList(name: "sci-fi")) { error in
            XCTAssertEqual(error as? CustomListError, .duplicateName)
        }
        XCTAssertThrowsError(try store.renameCustomList(id: WatchlistConstants.watchLaterId, newName: "Queue")) { error in
            XCTAssertEqual(error as? CustomListError, .builtinCannotBeRenamed)
        }

        try store.renameCustomList(id: sciFi.id, newName: "Space Epics", nowMs: 900)
        let renamed = store.customList(byId: sciFi.id)
        XCTAssertEqual(renamed?.name, "Space Epics")
        XCTAssertEqual(renamed?.updatedAtMs, 1_001)

        XCTAssertTrue(store.removeFromList(sciFi.id, kind: "movie", id: "tt_dune", nowMs: 900))
        let itemKey = WatchlistConstants.listItemKey(listId: sciFi.id, kind: "movie", id: "tt_dune")
        XCTAssertEqual(store.listItems[itemKey]?.removed, true)
        XCTAssertEqual(store.listItems[itemKey]?.updatedAtMs, 1_001)
        XCTAssertNil(store.savedMeta(kind: "movie", id: "tt_dune"))

        XCTAssertTrue(store.addToList(sciFi.id, meta: dune, nowMs: 1_000))
        XCTAssertEqual(store.listItems[itemKey]?.removed, false)
        XCTAssertEqual(store.listItems[itemKey]?.updatedAtMs, 1_002)

        let matrix = makeMovie(id: "tt_matrix", name: "The Matrix")
        XCTAssertTrue(store.addToList(sciFi.id, meta: matrix, nowMs: 1_500))
        XCTAssertTrue(store.addToList(WatchlistConstants.favoritesId, meta: matrix, nowMs: 1_500))

        XCTAssertEqual(store.resolveWatchlistView(.custom(sciFi.id)), .custom(sciFi.id))
        XCTAssertTrue(store.deleteCustomList(id: sciFi.id, nowMs: 1_000))
        XCTAssertEqual(store.resolveWatchlistView(.custom(sciFi.id)), .watchLater)
        XCTAssertNil(store.customList(byId: sciFi.id))
        XCTAssertNil(store.savedMeta(kind: "movie", id: "tt_dune"))
        XCTAssertNotNil(store.savedMeta(kind: "movie", id: "tt_matrix"))
        XCTAssertTrue(store.isInFavorites(matrix))
    }

    @MainActor
    func testWatchLaterAutoTransitionsForMovieSeriesAndAnime() {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }
        let store = AppStore(profileURL: profileURL)

        let movie = makeMovie(id: "tt_m1", name: "Arrival")
        store.addToList(WatchlistConstants.watchLaterId, meta: movie, nowMs: 1_000)

        store.recordProgress(
            meta: movie,
            episode: nil,
            stream: makeStream(),
            positionSeconds: 300,
            durationSeconds: 7000,
            watched: false
        )
        XCTAssertTrue(store.isInWatchLater(movie))

        store.markWatched(meta: movie, episode: nil, watched: true)
        XCTAssertFalse(store.isInWatchLater(movie))

        let richEp = makeEpisode(id: "tt_s1:1:1", season: 1, episode: 1, title: "Pilot", released: "2026-06-16")
        let series = makeSeries(id: "tt_s1", name: "Severance", videos: [richEp])
        store.addToList(WatchlistConstants.watchLaterId, meta: series, nowMs: 2_000)
        store.recordProgress(
            meta: series,
            episode: richEp,
            stream: makeStream(),
            positionSeconds: 120,
            durationSeconds: 3000,
            watched: false
        )
        XCTAssertFalse(store.isInWatchLater(series))
        XCTAssertTrue(store.isFollowing(series))
        XCTAssertEqual(store.savedMeta(kind: "series", id: "tt_s1")?.videos.count, 1)

        let anime = makeSeries(id: "kitsu:42", kind: "anime", name: "Frieren")
        store.addToList(WatchlistConstants.watchLaterId, meta: anime, nowMs: 3_000)
        store.markWatched(meta: anime, episode: nil, watched: true)
        XCTAssertFalse(store.isInWatchLater(anime))
        XCTAssertTrue(store.isFollowing(anime))
    }

    @MainActor
    func testCalendarUsesFollowingAndContinueWatchingExcludingWatchLaterAndFavorites() async {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }
        let store = AppStore(profileURL: profileURL)

        let followed = makeSeries(
            id: "tt_cal_follow",
            name: "Followed Show",
            videos: [makeEpisode(id: "tt_cal_follow:1:1", season: 1, episode: 1, title: "Followed Ep", released: "2026-06-16")]
        )
        let cwEp1 = makeEpisode(id: "tt_cal_cw:1:1", season: 1, episode: 1, title: "CW Ep 1", released: "2026-06-10")
        let cwEp2 = makeEpisode(id: "tt_cal_cw:1:2", season: 1, episode: 2, title: "CW Ep 2", released: "2026-06-17")
        let cwShow = makeSeries(id: "tt_cal_cw", name: "Continue Watching Show", videos: [cwEp1, cwEp2])
        let wlShow = makeSeries(
            id: "tt_cal_wl",
            name: "Watch Later Show",
            videos: [makeEpisode(id: "tt_cal_wl:1:1", season: 1, episode: 1, title: "WL Ep", released: "2026-06-16")]
        )
        let favShow = makeSeries(
            id: "tt_cal_fav",
            name: "Favorite Show",
            videos: [makeEpisode(id: "tt_cal_fav:1:1", season: 1, episode: 1, title: "Fav Ep", released: "2026-06-16")]
        )

        store.addToList(WatchlistConstants.followingId, meta: followed, nowMs: 1_000)
        store.addToList(WatchlistConstants.watchLaterId, meta: wlShow, nowMs: 1_100)
        store.addToList(WatchlistConstants.favoritesId, meta: favShow, nowMs: 1_200)
        store.recordProgress(
            meta: cwShow,
            episode: cwEp1,
            stream: makeStream(),
            positionSeconds: 200,
            durationSeconds: 1800,
            watched: false
        )

        let seriesIds = Set(store.calendarSeries().map(\.id))
        XCTAssertEqual(seriesIds, Set(["tt_cal_follow", "tt_cal_cw"]))

        let month = store.monthCalendarEpisodes(year: 2026, month: 6)
        XCTAssertEqual(month[16]?.map(\.meta.id), ["tt_cal_follow"])

        let notifSeries = makeSeries(id: "tt_ep_notif", name: "Alert Show")
        _ = await store.toggleEpisodeNotifications(for: notifSeries)
        XCTAssertTrue(store.isFollowing(notifSeries))

        let notifMovie = makeMovie(id: "tt_rel_notif", name: "Upcoming Film")
        _ = await store.toggleReleaseNotifications(for: notifMovie)
        XCTAssertTrue(store.isInWatchLater(notifMovie))
    }

    @MainActor
    func testSyncRoundTripLegacyCloudMigrationAndClearHistoryPreservesLists() async throws {
        let urlA = makeTempProfileURL()
        let urlB = makeTempProfileURL()
        defer {
            try? FileManager.default.removeItem(at: urlA.deletingLastPathComponent())
            try? FileManager.default.removeItem(at: urlB.deletingLastPathComponent())
        }

        let deviceA = AppStore(profileURL: urlA)
        let deviceB = AppStore(profileURL: urlB)

        let dune = makeMovie(id: "tt_dune", name: "Dune")
        let sciFi = try deviceA.createCustomList(name: "Sci-Fi", attachMeta: dune, nowMs: 1_000)
        deviceA.addToList(WatchlistConstants.watchLaterId, meta: dune, nowMs: 1_100)

        let payload1 = deviceA.buildPushPayload()
        XCTAssertEqual(payload1.lists.count, 1)
        XCTAssertEqual(payload1.listItems.count, 2)

        let pullSummary1 = deviceB.applySyncPull(
            SyncPullResponse(
                cursor: 5,
                progress: payload1.progress,
                library: payload1.library,
                lists: payload1.lists,
                listItems: payload1.listItems
            )
        )
        XCTAssertEqual(pullSummary1.listsUpdated, 1)
        XCTAssertEqual(pullSummary1.listItemsAdded, 2)
        XCTAssertTrue(deviceB.isInList(sciFi.id, meta: dune))
        XCTAssertTrue(deviceB.isInWatchLater(dune))
        XCTAssertEqual(deviceB.currentSyncCursorForTesting, 5)

        let stalePull = deviceB.applySyncPull(
            SyncPullResponse(
                cursor: 2,
                lists: [
                    SyncListRecord(id: sciFi.id, name: "Stale Name", position: 0, removed: false, updatedAtMs: 500)
                ],
                listItems: [
                    SyncListItemRecord(
                        listId: WatchlistConstants.watchLaterId,
                        kind: "movie",
                        metaId: "tt_dune",
                        title: "",
                        poster: nil,
                        removed: true,
                        updatedAtMs: 500
                    )
                ]
            )
        )
        XCTAssertEqual(stalePull.listsUpdated, 0)
        XCTAssertEqual(stalePull.listItemsRemoved, 0)
        XCTAssertEqual(deviceB.customList(byId: sciFi.id)?.name, "Sci-Fi")
        XCTAssertTrue(deviceB.isInWatchLater(dune))
        XCTAssertEqual(deviceB.currentSyncCursorForTesting, 5)

        XCTAssertTrue(deviceA.deleteCustomList(id: sciFi.id, nowMs: 3_000))
        let payloadDelete = deviceA.buildPushPayload()
        let deleteSummary = deviceB.applySyncPull(
            SyncPullResponse(
                cursor: 8,
                lists: payloadDelete.lists,
                listItems: payloadDelete.listItems
            )
        )
        XCTAssertEqual(deleteSummary.listsUpdated, 1)
        XCTAssertNil(deviceB.customList(byId: sciFi.id))
        XCTAssertFalse(deviceB.isInList(sciFi.id, meta: dune))
        XCTAssertTrue(deviceB.isInWatchLater(dune))

        let urlFresh = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: urlFresh.deletingLastPathComponent()) }
        let fresh = AppStore(profileURL: urlFresh)
        let legacySummary = fresh.applySyncPull(
            SyncPullResponse(
                cursor: 3,
                progress: [
                    SyncProgressRecord(
                        kind: "movie",
                        metaId: "tt_done_movie",
                        videoId: "tt_done_movie",
                        title: "Done Movie",
                        positionMs: 5_000,
                        durationMs: 5_000,
                        watched: true,
                        timesWatched: 1,
                        updatedAtMs: 2_000,
                        removed: false
                    ),
                    SyncProgressRecord(
                        kind: "anime",
                        metaId: "kitsu:99",
                        videoId: "kitsu:99:1",
                        title: "Legacy Anime",
                        positionMs: 60_000,
                        durationMs: 1_400_000,
                        watched: false,
                        timesWatched: 0,
                        updatedAtMs: 2_100,
                        removed: false
                    ),
                ],
                library: [
                    SyncLibraryRecord(kind: "movie", metaId: "tt_done_movie", title: "Done Movie", removed: false, updatedAtMs: 2_200),
                    SyncLibraryRecord(kind: "anime", metaId: "kitsu:99", title: "Legacy Anime", removed: false, updatedAtMs: 2_300),
                    SyncLibraryRecord(kind: "movie", metaId: "tt_unwatched", title: "Queued Movie", removed: false, updatedAtMs: 2_400),
                    SyncLibraryRecord(kind: "movie", metaId: "tt_removed", title: "", removed: true, updatedAtMs: 2_500),
                ]
            )
        )
        XCTAssertEqual(legacySummary.listItemsAdded, 3)
        XCTAssertTrue(fresh.isInFavorites(kind: "movie", id: "tt_done_movie"))
        XCTAssertTrue(fresh.isFollowing(kind: "anime", id: "kitsu:99"))
        XCTAssertTrue(fresh.isInWatchLater(kind: "movie", id: "tt_unwatched"))
        XCTAssertFalse(fresh.isInWatchLater(kind: "movie", id: "tt_removed"))
    }

    @MainActor
    func testInitialSyncPullsBeforePushAndClearCloudHistoryPreservesCursorAndLists() async throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }
        let store = AppStore(profileURL: profileURL)

        let localMovie = makeMovie(id: "tt_local", name: "Local Queue")
        store.addToList(WatchlistConstants.watchLaterId, meta: localMovie, nowMs: 1_000)

        let recorder = RequestRecorder()
        let session = StubURLProtocol.jsonSession(handler: recorder.handle)
        let baseURL = URL(string: "http://127.0.0.1:8787")!
        let client = LumenfinSyncClient(baseURL: baseURL, authToken: "tok_test", session: session)
        store.configureSyncSessionForTesting(
            serverURL: baseURL.absoluteString,
            token: "tok_test",
            cursor: 0,
            client: client
        )

        await store.syncNow()

        let methods = recorder.recordedEndpoints()
        XCTAssertEqual(methods.first, "GET /v1/sync/pull?since=0")
        XCTAssertTrue(store.isInWatchLater(kind: "movie", id: "tt_legacy_cloud"))
        XCTAssertTrue(store.isInWatchLater(kind: "movie", id: "tt_local"))
        XCTAssertGreaterThanOrEqual(store.currentSyncCursorForTesting, 4)

        let cursorBeforeClear = store.currentSyncCursorForTesting
        store.markWatched(meta: localMovie, episode: nil, watched: false)
        _ = try await store.clearCloudHistory()
        XCTAssertEqual(store.currentSyncCursorForTesting, cursorBeforeClear)
        XCTAssertTrue(store.history.isEmpty)
        XCTAssertTrue(store.isInWatchLater(kind: "movie", id: "tt_legacy_cloud"))
        XCTAssertTrue(store.isInWatchLater(kind: "movie", id: "tt_local"))
    }

    func testSyncWireEncodingIncludesExplicitNullPosterAndListsFields() throws {
        let record = SyncListItemRecord(
            listId: WatchlistConstants.watchLaterId,
            kind: "movie",
            metaId: "tt123",
            title: "Test Film",
            poster: nil,
            removed: false,
            updatedAtMs: 9_999
        )
        let data = try JSONEncoder().encode(record)
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        XCTAssertEqual(json["list_id"] as? String, "watch_later")
        XCTAssertEqual(json["meta_id"] as? String, "tt123")
        XCTAssertTrue(json["poster"] is NSNull)
        XCTAssertEqual(json["updated_at_ms"] as? Int64, 9_999)

        let exportJSON = """
        {
          "exported_at_ms": 1000,
          "account": { "id": "acc_1", "email": "a@b.com", "created_at_ms": 500 },
          "cursor": 7,
          "active_sessions": 1,
          "progress": [],
          "library": [],
          "lists": [{ "id": "list_1", "name": "Cozy", "position": 0, "removed": false, "updated_at_ms": 900 }],
          "list_items": [{ "list_id": "list_1", "kind": "movie", "meta_id": "tt1", "title": "Cozy Film", "poster": null, "removed": false, "updated_at_ms": 950 }]
        }
        """
        let decoded = try JSONDecoder().decode(CloudAccountExport.self, from: Data(exportJSON.utf8))
        XCTAssertEqual(decoded.lists.count, 1)
        XCTAssertEqual(decoded.listItems.count, 1)
        XCTAssertEqual(decoded.listItems.first?.listId, "list_1")
    }

    @MainActor
    func testWatchedAndNotWatchedFiltersAndWatchLaterSortScoping() throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }
        let store = AppStore(profileURL: profileURL)

        XCTAssertEqual(
            LibrarySort.availableOptions(for: .watchLater),
            [.lastAdded, .name, .nameReverse]
        )
        XCTAssertEqual(
            LibrarySort.availableOptions(for: .following),
            [.lastAdded, .lastWatched, .name, .nameReverse, .notWatched, .watched]
        )
        XCTAssertEqual(LibrarySort.watched.resolved(for: .watchLater), .lastAdded)
        XCTAssertEqual(LibrarySort.notWatched.resolved(for: .watchLater), .lastAdded)
        XCTAssertEqual(LibrarySort.lastWatched.resolved(for: .watchLater), .lastAdded)
        XCTAssertEqual(LibrarySort.watched.resolved(for: .favorites), .watched)

        let unwatched = makeMovie(id: "tt_u1", name: "Alpha Unwatched")
        let watchedOlder = makeMovie(id: "tt_w1", name: "Beta Watched")
        let watchedNewer = makeMovie(id: "tt_w2", name: "Gamma Watched")

        store.addToList(WatchlistConstants.favoritesId, meta: unwatched, nowMs: 1_000)
        store.addToList(WatchlistConstants.favoritesId, meta: watchedOlder, nowMs: 2_000)
        store.addToList(WatchlistConstants.favoritesId, meta: watchedNewer, nowMs: 3_000)

        store.markWatched(meta: watchedOlder, episode: nil, watched: true)
        store.markWatched(meta: watchedNewer, episode: nil, watched: true)

        let onlyWatched = store.sortedListMetas(for: .favorites, kindFilter: nil, sort: .watched)
        XCTAssertEqual(Set(onlyWatched.map(\.id)), Set(["tt_w1", "tt_w2"]))
        XCTAssertFalse(onlyWatched.contains(where: { $0.id == "tt_u1" }))

        let onlyUnwatched = store.sortedListMetas(for: .favorites, kindFilter: nil, sort: .notWatched)
        XCTAssertEqual(onlyUnwatched.map(\.id), ["tt_u1"])

        let byLastWatched = store.sortedListMetas(for: .favorites, kindFilter: nil, sort: .lastWatched)
        XCTAssertEqual(byLastWatched.last?.id, "tt_u1")

        let custom = try store.createCustomList(name: "Solo List", attachMeta: unwatched, nowMs: 4_000)
        XCTAssertTrue(store.sortedListMetas(for: .custom(custom.id), kindFilter: nil, sort: .watched).isEmpty)
        XCTAssertEqual(store.sortedListMetas(for: .custom(custom.id), kindFilter: nil, sort: .notWatched).map(\.id), ["tt_u1"])

        let wlMovie = makeMovie(id: "tt_wl_only", name: "Queued Movie")
        store.addToList(WatchlistConstants.watchLaterId, meta: wlMovie, nowMs: 5_000)
        XCTAssertEqual(
            store.sortedListMetas(for: .watchLater, kindFilter: nil, sort: .watched).map(\.id),
            ["tt_wl_only"]
        )

        let syncedSeries = makeSeries(id: "tt_inprog", name: "In Progress Show")
        store.markWatched(
            meta: syncedSeries,
            episode: makeEpisode(id: "tt_inprog:1:1", season: 1, episode: 1, title: "Ep 1", released: "2026-01-01"),
            watched: true
        )
        store.recordProgress(
            meta: syncedSeries,
            episode: makeEpisode(id: "tt_inprog:1:2", season: 1, episode: 2, title: "Ep 2", released: "2026-01-08"),
            stream: makeStream(),
            positionSeconds: 300,
            durationSeconds: 1800,
            watched: false
        )
        XCTAssertFalse(store.isMediaWatched(syncedSeries))
    }

    func testPushBatchChunksLargePayloadsListsFirst() async throws {
        final class ChunkRecorder: @unchecked Sendable {
            private let lock = NSLock()
            private var batches: [[String: Int]] = []

            func snapshot() -> [[String: Int]] {
                lock.lock()
                defer { lock.unlock() }
                return batches
            }

            func handle(_ request: URLRequest) -> (Int, Data) {
                let bodyData = request.readBody()
                let json = (try? JSONSerialization.jsonObject(with: bodyData) as? [String: Any]) ?? [:]
                let progressCount = (json["progress"] as? [Any])?.count ?? 0
                let libraryCount = (json["library"] as? [Any])?.count ?? 0
                let listsCount = (json["lists"] as? [Any])?.count ?? 0
                let listItemsCount = (json["list_items"] as? [Any])?.count ?? 0
                lock.lock()
                batches.append([
                    "progress": progressCount,
                    "library": libraryCount,
                    "lists": listsCount,
                    "list_items": listItemsCount,
                ])
                let cursor = batches.count * 10
                lock.unlock()
                let resp = """
                {
                  "cursor": \(cursor),
                  "applied_progress": \(progressCount),
                  "applied_library": \(libraryCount),
                  "applied_lists": \(listsCount),
                  "applied_list_items": \(listItemsCount)
                }
                """
                return (200, Data(resp.utf8))
            }
        }

        let recorder = ChunkRecorder()
        let session = StubURLProtocol.jsonSession(handler: recorder.handle)

        let client = LumenfinSyncClient(
            baseURL: URL(string: "http://127.0.0.1:8787")!,
            authToken: "tok_chunk",
            session: session
        )
        let chunkSize = LumenfinSyncClient.pushBatchChunkSize
        let progressCount = chunkSize + 5
        let progress = (0..<progressCount).map { idx in
            SyncProgressRecord(
                kind: "series",
                metaId: "tt1",
                videoId: "tt1:1:\(idx + 1)",
                title: "Ep \(idx + 1)",
                positionMs: 1_000,
                durationMs: 2_000,
                watched: true,
                timesWatched: 1,
                updatedAtMs: Int64(1_000 + idx),
                removed: false
            )
        }
        let lists = [
            SyncListRecord(id: "list_a", name: "Sci-Fi", position: 0, removed: false, updatedAtMs: 5_000)
        ]
        let listItems = (0..<3).map { idx in
            SyncListItemRecord(
                listId: WatchlistConstants.watchLaterId,
                kind: "movie",
                metaId: "tt_wl_\(idx)",
                title: "Movie \(idx)",
                removed: false,
                updatedAtMs: Int64(6_000 + idx)
            )
        }

        let response = try await client.pushBatch(
            progress: progress,
            library: [],
            lists: lists,
            listItems: listItems
        )
        XCTAssertEqual(response.appliedProgress, progressCount)
        XCTAssertEqual(response.appliedLists, 1)
        XCTAssertEqual(response.appliedListItems, 3)
        XCTAssertEqual(response.cursor, 20)

        let chunks = recorder.snapshot()
        XCTAssertEqual(chunks.count, 2)
        XCTAssertEqual(chunks[0]["lists"], 1)
        XCTAssertEqual(chunks[0]["list_items"], 3)
        XCTAssertEqual(chunks[0]["progress"], chunkSize - 4)
        XCTAssertEqual(chunks[1]["lists"], 0)
        XCTAssertEqual(chunks[1]["list_items"], 0)
        XCTAssertEqual(chunks[1]["progress"], 9)
    }

    func testSyncReleaseNotificationWireEncodingDecodingAndBackwardCompatibility() throws {
        let record = SyncReleaseNotificationRecord(
            kind: "movie",
            metaId: "tt15239678",
            title: "Dune: Messiah",
            poster: nil,
            removed: false,
            updatedAtMs: 12_345
        )
        XCTAssertEqual(record.id, "movie::tt15239678")
        let encoded = try JSONEncoder().encode(record)
        let json = try XCTUnwrap(JSONSerialization.jsonObject(with: encoded) as? [String: Any])
        XCTAssertEqual(json["kind"] as? String, "movie")
        XCTAssertEqual(json["meta_id"] as? String, "tt15239678")
        XCTAssertEqual(json["title"] as? String, "Dune: Messiah")
        XCTAssertTrue(json["poster"] is NSNull)
        XCTAssertEqual(json["removed"] as? Bool, false)
        XCTAssertEqual(json["updated_at_ms"] as? Int64, 12_345)

        let minimalRecordJSON = """
        { "kind": "movie", "meta_id": "tt900", "updated_at_ms": 500 }
        """
        let decodedMinimal = try JSONDecoder().decode(
            SyncReleaseNotificationRecord.self,
            from: Data(minimalRecordJSON.utf8)
        )
        XCTAssertEqual(decodedMinimal.title, "")
        XCTAssertNil(decodedMinimal.poster)
        XCTAssertFalse(decodedMinimal.removed)
        XCTAssertEqual(decodedMinimal.updatedAtMs, 500)

        let legacyPullJSON = """
        { "cursor": 3, "progress": [], "library": [], "lists": [], "list_items": [] }
        """
        let decodedLegacyPull = try JSONDecoder().decode(SyncPullResponse.self, from: Data(legacyPullJSON.utf8))
        XCTAssertTrue(decodedLegacyPull.releaseNotifications.isEmpty)

        let legacyPushJSON = """
        { "cursor": 4, "applied_progress": 1, "applied_library": 0, "applied_lists": 0, "applied_list_items": 0 }
        """
        let decodedLegacyPush = try JSONDecoder().decode(SyncPushResponse.self, from: Data(legacyPushJSON.utf8))
        XCTAssertEqual(decodedLegacyPush.appliedReleaseNotifications, 0)

        let newPushJSON = """
        {
          "cursor": 5,
          "applied_progress": 0,
          "applied_library": 0,
          "applied_lists": 0,
          "applied_list_items": 1,
          "applied_release_notifications": 2
        }
        """
        let decodedNewPush = try JSONDecoder().decode(SyncPushResponse.self, from: Data(newPushJSON.utf8))
        XCTAssertEqual(decodedNewPush.appliedReleaseNotifications, 2)

        let exportWithReleasesJSON = """
        {
          "exported_at_ms": 2000,
          "account": { "id": "acc_1", "email": "a@b.com", "created_at_ms": 500 },
          "cursor": 9,
          "active_sessions": 1,
          "progress": [],
          "library": [],
          "lists": [],
          "list_items": [],
          "release_notifications": [
            { "kind": "movie", "meta_id": "tt15239678", "title": "Dune: Messiah", "poster": null, "removed": false, "updated_at_ms": 1500 }
          ]
        }
        """
        let decodedExport = try JSONDecoder().decode(
            CloudAccountExport.self,
            from: Data(exportWithReleasesJSON.utf8)
        )
        XCTAssertEqual(decodedExport.releaseNotifications.count, 1)
        XCTAssertEqual(decodedExport.releaseNotifications.first?.metaId, "tt15239678")
    }

    func testPushBatchChunksReleaseNotificationsAcrossBatches() async throws {
        final class ReleaseChunkRecorder: @unchecked Sendable {
            private let lock = NSLock()
            private var batches: [[String: Int]] = []

            func snapshot() -> [[String: Int]] {
                lock.lock()
                defer { lock.unlock() }
                return batches
            }

            func handle(_ request: URLRequest) -> (Int, Data) {
                let bodyData = request.readBody()
                let json = (try? JSONSerialization.jsonObject(with: bodyData) as? [String: Any]) ?? [:]
                let releaseCount = (json["release_notifications"] as? [Any])?.count ?? 0
                let listItemCount = (json["list_items"] as? [Any])?.count ?? 0
                lock.lock()
                batches.append([
                    "release_notifications": releaseCount,
                    "list_items": listItemCount,
                ])
                let cursor = batches.count * 5
                lock.unlock()
                let resp = """
                {
                  "cursor": \(cursor),
                  "applied_progress": 0,
                  "applied_library": 0,
                  "applied_lists": 0,
                  "applied_list_items": \(listItemCount),
                  "applied_release_notifications": \(releaseCount)
                }
                """
                return (200, Data(resp.utf8))
            }
        }

        let recorder = ReleaseChunkRecorder()
        let session = StubURLProtocol.jsonSession(handler: recorder.handle)

        let client = LumenfinSyncClient(
            baseURL: URL(string: "http://127.0.0.1:8787")!,
            authToken: "tok_rel_chunk",
            session: session
        )
        let chunkSize = LumenfinSyncClient.pushBatchChunkSize
        let releaseCount = chunkSize + 4
        let releaseNotifications = (0..<releaseCount).map { idx in
            SyncReleaseNotificationRecord(
                kind: "movie",
                metaId: "tt_rel_\(idx)",
                title: "Release \(idx)",
                poster: nil,
                removed: false,
                updatedAtMs: Int64(1_000 + idx)
            )
        }
        let response = try await client.pushBatch(
            progress: [],
            library: [],
            lists: [],
            listItems: [],
            releaseNotifications: releaseNotifications
        )
        XCTAssertEqual(response.appliedReleaseNotifications, releaseCount)
        XCTAssertEqual(response.cursor, 10)
        let chunks = recorder.snapshot()
        XCTAssertEqual(chunks.count, 2)
        XCTAssertEqual(chunks[0]["release_notifications"], chunkSize)
        XCTAssertEqual(chunks[1]["release_notifications"], 4)
    }

    @MainActor
    func testApplySyncPullReleaseNotificationsLWWOrphanPruningNotifiedResetAndPendingTargets() throws {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let seededData = ProfileData(
            releaseNotifications: ["movie:tt_legacy"],
            notifiedReleases: ["movie:tt_legacy"]
        )
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        try FileManager.default.createDirectory(
            at: profileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try encoder.encode(
            MultiProfileStoreData(
                activeProfileId: .main,
                profiles: [StoredProfile(meta: .mainDefault(), data: seededData)]
            )
        ).write(to: profileURL, options: .atomic)

        let store = AppStore(profileURL: profileURL)
        let legacyMovie = makeMovie(id: "tt_legacy", name: "Legacy Film")
        XCTAssertTrue(store.releaseNotificationsEnabled(for: legacyMovie))
        XCTAssertTrue(store.releaseNotificationDelivered(for: legacyMovie))

        let initialPayload = store.buildPushPayload()
        XCTAssertFalse(initialPayload.isEmpty)
        XCTAssertEqual(initialPayload.releaseNotifications.count, 1)
        XCTAssertEqual(initialPayload.releaseNotifications.first?.metaId, "tt_legacy")
        XCTAssertEqual(initialPayload.releaseNotifications.first?.updatedAtMs, 0)
        XCTAssertEqual(initialPayload.releaseNotifications.first?.removed, false)

        let legacyNormSummary = store.applySyncPull(
            SyncPullResponse(
                cursor: 2,
                releaseNotifications: [
                    SyncReleaseNotificationRecord(
                        kind: "movie",
                        metaId: "tt_legacy",
                        title: "Legacy Film",
                        poster: "https://img.example/tt_legacy.jpg",
                        removed: false,
                        updatedAtMs: 0
                    )
                ]
            )
        )
        XCTAssertEqual(legacyNormSummary.releaseNotificationsAdded, 0)
        XCTAssertTrue(store.releaseNotifications.contains("movie::tt_legacy"))
        XCTAssertFalse(store.releaseNotifications.contains("movie:tt_legacy"))
        XCTAssertTrue(store.releaseNotificationDelivered(for: legacyMovie))
        XCTAssertEqual(store.currentSyncCursorForTesting, 2)

        let remoteEnableSummary = store.applySyncPull(
            SyncPullResponse(
                cursor: 5,
                releaseNotifications: [
                    SyncReleaseNotificationRecord(
                        kind: "movie",
                        metaId: "tt_remote",
                        title: "Remote Upcoming",
                        poster: "https://img.example/tt_remote.jpg",
                        removed: false,
                        updatedAtMs: 1_000
                    )
                ]
            )
        )
        XCTAssertEqual(remoteEnableSummary.releaseNotificationsAdded, 1)
        XCTAssertEqual(remoteEnableSummary.releaseNotificationsRemoved, 0)
        XCTAssertEqual(store.currentSyncCursorForTesting, 5)
        XCTAssertEqual(store.savedMeta(kind: "movie", id: "tt_remote")?.name, "Remote Upcoming")
        XCTAssertEqual(store.pendingReleaseTargets().map(\.key), ["movie::tt_remote"])

        let staleSummary = store.applySyncPull(
            SyncPullResponse(
                cursor: 3,
                releaseNotifications: [
                    SyncReleaseNotificationRecord(
                        kind: "movie",
                        metaId: "tt_remote",
                        title: "",
                        poster: nil,
                        removed: true,
                        updatedAtMs: 1_000
                    )
                ]
            )
        )
        XCTAssertEqual(staleSummary.releaseNotificationsRemoved, 0)
        XCTAssertTrue(store.releaseNotifications.contains("movie::tt_remote"))
        XCTAssertEqual(store.currentSyncCursorForTesting, 5)

        let reEnableLegacy = store.applySyncPull(
            SyncPullResponse(
                cursor: 7,
                releaseNotifications: [
                    SyncReleaseNotificationRecord(
                        kind: "movie",
                        metaId: "tt_legacy",
                        title: "Legacy Film",
                        poster: nil,
                        removed: false,
                        updatedAtMs: 2_500
                    )
                ]
            )
        )
        XCTAssertEqual(reEnableLegacy.releaseNotificationsAdded, 0)
        XCTAssertEqual(reEnableLegacy.releaseNotificationsRearmed, 1)
        XCTAssertFalse(store.releaseNotificationDelivered(for: legacyMovie))
        XCTAssertEqual(store.releaseNotificationStates["movie::tt_legacy"]?.updatedAtMs, 2_500)

        let removeSummary = store.applySyncPull(
            SyncPullResponse(
                cursor: 9,
                releaseNotifications: [
                    SyncReleaseNotificationRecord(
                        kind: "movie",
                        metaId: "tt_remote",
                        title: "",
                        poster: nil,
                        removed: true,
                        updatedAtMs: 3_000
                    )
                ]
            )
        )
        XCTAssertEqual(removeSummary.releaseNotificationsRemoved, 1)
        XCTAssertFalse(store.releaseNotifications.contains("movie::tt_remote"))
        XCTAssertEqual(store.releaseNotificationStates["movie::tt_remote"]?.removed, true)
        XCTAssertEqual(store.releaseNotificationStates["movie::tt_remote"]?.updatedAtMs, 3_000)
        XCTAssertNil(store.savedMeta(kind: "movie", id: "tt_remote"))
        XCTAssertEqual(store.currentSyncCursorForTesting, 9)
    }

    @MainActor
    func testToggleReleaseNotificationsSyncsEnableAndDisableWithoutAdvancingCursor() async throws {
        final class ToggleSyncRecorder: @unchecked Sendable {
            private let lock = NSLock()
            private var pushes: [[String: Any]] = []

            func snapshot() -> [[String: Any]] {
                lock.lock()
                defer { lock.unlock() }
                return pushes
            }

            func handle(_ request: URLRequest) -> (Int, Data) {
                let path = request.url?.path ?? ""
                if path == "/v1/sync/push" {
                    let bodyData = request.readBody()
                    let json = (try? JSONSerialization.jsonObject(with: bodyData) as? [String: Any]) ?? [:]
                    lock.lock()
                    pushes.append(json)
                    lock.unlock()
                    let resp = """
                    {
                      "cursor": 99,
                      "applied_progress": 0,
                      "applied_library": 0,
                      "applied_lists": 0,
                      "applied_list_items": 1,
                      "applied_release_notifications": 1
                    }
                    """
                    return (200, Data(resp.utf8))
                }
                return (404, Data("{}".utf8))
            }
        }

        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }
        let store = AppStore(profileURL: profileURL)

        let recorder = ToggleSyncRecorder()
        let session = StubURLProtocol.jsonSession(handler: recorder.handle)

        let baseURL = URL(string: "http://127.0.0.1:8787")!
        let client = LumenfinSyncClient(
            baseURL: baseURL,
            authToken: "tok_toggle",
            session: session
        )
        store.configureSyncSessionForTesting(
            serverURL: baseURL.absoluteString,
            token: "tok_toggle",
            cursor: 12,
            client: client
        )

        let localMeta = MediaMeta(id: "file_1", kind: "local", name: "Local Video")
        let localEnabled = await store.toggleReleaseNotifications(for: localMeta, nowMs: 4_500)
        XCTAssertFalse(localEnabled)
        XCTAssertTrue(store.releaseNotificationStates.isEmpty)
        XCTAssertEqual(recorder.snapshot().count, 0)

        let movie = makeMovie(id: "tt_toggle_sync", name: "Sync Movie")

        let enabled = await store.toggleReleaseNotifications(for: movie, nowMs: 5_000)
        XCTAssertTrue(enabled)

        for _ in 0..<40 where recorder.snapshot().count < 1 {
            try await Task.sleep(for: .milliseconds(25))
        }
        XCTAssertEqual(recorder.snapshot().count, 1)
        let enableBody = try XCTUnwrap(recorder.snapshot().first)
        XCTAssertEqual((enableBody["list_items"] as? [[String: Any]])?.count, 1)
        let enableNotifs = try XCTUnwrap(enableBody["release_notifications"] as? [[String: Any]])
        XCTAssertEqual(enableNotifs.count, 1)
        XCTAssertEqual(enableNotifs.first?["meta_id"] as? String, "tt_toggle_sync")
        XCTAssertEqual(enableNotifs.first?["removed"] as? Bool, false)
        XCTAssertEqual(enableNotifs.first?["updated_at_ms"] as? Int64, 5_000)
        XCTAssertEqual(store.currentSyncCursorForTesting, 12)

        let disabled = await store.toggleReleaseNotifications(for: movie, nowMs: 6_000)
        XCTAssertFalse(disabled)

        for _ in 0..<40 where recorder.snapshot().count < 2 {
            try await Task.sleep(for: .milliseconds(25))
        }
        XCTAssertEqual(recorder.snapshot().count, 2)
        let disableBody = try XCTUnwrap(recorder.snapshot().last)
        XCTAssertEqual((disableBody["list_items"] as? [[String: Any]])?.count, 0)
        let disableNotifs = try XCTUnwrap(disableBody["release_notifications"] as? [[String: Any]])
        XCTAssertEqual(disableNotifs.count, 1)
        XCTAssertEqual(disableNotifs.first?["meta_id"] as? String, "tt_toggle_sync")
        XCTAssertEqual(disableNotifs.first?["removed"] as? Bool, true)
        XCTAssertEqual(disableNotifs.first?["updated_at_ms"] as? Int64, 6_000)
        XCTAssertEqual(store.currentSyncCursorForTesting, 12)
    }

    func testSyncMeResponseDecodesWithAndWithoutExpiresAtMs() throws {
        let withExpiryJSON = """
        {
          "account": { "id": "acc_1", "email": "user@example.com", "created_at_ms": 1000 },
          "expires_at_ms": 999999
        }
        """
        let decodedWithExpiry = try JSONDecoder().decode(
            SyncMeResponse.self,
            from: Data(withExpiryJSON.utf8)
        )
        XCTAssertEqual(decodedWithExpiry.account.id, "acc_1")
        XCTAssertEqual(decodedWithExpiry.account.email, "user@example.com")
        XCTAssertEqual(decodedWithExpiry.expiresAtMs, 999999)

        let withoutExpiryJSON = """
        {
          "account": { "id": "acc_2", "email": "other@example.com", "created_at_ms": 2000 }
        }
        """
        let decodedWithoutExpiry = try JSONDecoder().decode(
            SyncMeResponse.self,
            from: Data(withoutExpiryJSON.utf8)
        )
        XCTAssertEqual(decodedWithoutExpiry.account.id, "acc_2")
        XCTAssertNil(decodedWithoutExpiry.expiresAtMs)

        let nullExpiryJSON = """
        {
          "account": { "id": "acc_3", "email": "null@example.com", "created_at_ms": 3000 },
          "expires_at_ms": null
        }
        """
        let decodedNullExpiry = try JSONDecoder().decode(
            SyncMeResponse.self,
            from: Data(nullExpiryJSON.utf8)
        )
        XCTAssertEqual(decodedNullExpiry.account.id, "acc_3")
        XCTAssertNil(decodedNullExpiry.expiresAtMs)
    }

    @MainActor
    func testSyncProgressKeyDeduplicatesAcrossDifferingMetaIds() {
        let localRecord = SyncProgressRecord(
            kind: "series",
            metaId: "kitsu:100",
            videoId: "tt1234567:1:1",
            title: "Show",
            positionMs: 120_000,
            durationMs: 1_800_000,
            watched: false,
            timesWatched: 0,
            updatedAtMs: 1_000,
            removed: false
        )
        let remoteRecord = SyncProgressRecord(
            kind: "series",
            metaId: "tt1234567",
            videoId: "tt1234567:1:1",
            title: "Show",
            positionMs: 900_000,
            durationMs: 1_800_000,
            watched: false,
            timesWatched: 0,
            updatedAtMs: 2_000,
            removed: false
        )

        XCTAssertEqual(localRecord.progressKey, "series::tt1234567:1:1")
        XCTAssertEqual(remoteRecord.progressKey, localRecord.progressKey)

        let merged = LumenfinSyncLogic.mergeProgress(local: [localRecord], remote: [remoteRecord])
        XCTAssertEqual(merged.count, 1)
        XCTAssertEqual(merged.first?.positionMs, 900_000)
        XCTAssertEqual(merged.first?.metaId, "tt1234567")

        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }
        let store = AppStore(profileURL: profileURL)

        let kitsuShow = makeSeries(id: "kitsu:100", name: "Show")
        let ep = makeEpisode(id: "tt1234567:1:1", season: 1, episode: 1, title: "Pilot", released: "2026-01-01")
        store.recordProgress(
            meta: kitsuShow,
            episode: ep,
            stream: makeStream(),
            positionSeconds: 120,
            durationSeconds: 1800,
            watched: false
        )
        XCTAssertEqual(store.history.count, 1)

        let futureMs = Int64(Date().timeIntervalSince1970 * 1000) + 60_000
        let newerRemote = SyncProgressRecord(
            kind: "series",
            metaId: "tt1234567",
            videoId: "tt1234567:1:1",
            title: "Show",
            positionMs: 1_100_000,
            durationMs: 1_800_000,
            watched: false,
            timesWatched: 0,
            updatedAtMs: futureMs,
            removed: false
        )
        let summary = store.applySyncPull(SyncPullResponse(cursor: 5, progress: [newerRemote]))
        XCTAssertEqual(summary.progressUpdated, 1)
        XCTAssertEqual(store.history.count, 1)
        XCTAssertEqual(store.history.first?.positionSeconds, 1100)

        let removeRemote = SyncProgressRecord(
            kind: "series",
            metaId: "tt1234567",
            videoId: "tt1234567:1:1",
            title: "Show",
            positionMs: 1_100_000,
            durationMs: 1_800_000,
            watched: false,
            timesWatched: 0,
            updatedAtMs: futureMs + 1_000,
            removed: true
        )
        let removeSummary = store.applySyncPull(SyncPullResponse(cursor: 6, progress: [removeRemote]))
        XCTAssertEqual(removeSummary.progressRemoved, 1)
        XCTAssertTrue(store.history.isEmpty)
    }
}

private final class RequestRecorder: @unchecked Sendable {
    private let lock = NSLock()
    private var endpoints: [String] = []

    func recordedEndpoints() -> [String] {
        lock.lock()
        defer { lock.unlock() }
        return endpoints
    }

    func handle(_ request: URLRequest) -> (Int, Data) {
        let method = request.httpMethod ?? "GET"
        let path = request.url?.path ?? ""
        let query = request.url?.query.map { "?\($0)" } ?? ""
        let key = "\(method) \(path)\(query)"
        lock.lock()
        endpoints.append(key)
        lock.unlock()

        if path == "/v1/sync/pull" {
            let body = """
            {
              "cursor": 4,
              "progress": [],
              "library": [
                { "kind": "movie", "meta_id": "tt_legacy_cloud", "title": "Legacy Cloud", "poster": null, "removed": false, "updated_at_ms": 900 }
              ],
              "lists": [],
              "list_items": []
            }
            """
            return (200, Data(body.utf8))
        }
        if path == "/v1/sync/push" {
            let body = """
            {
              "cursor": 9,
              "applied_progress": 0,
              "applied_library": 0,
              "applied_lists": 0,
              "applied_list_items": 2
            }
            """
            return (200, Data(body.utf8))
        }
        if path == "/v1/sync/history/clear" {
            let body = """
            { "ok": true, "cleared": 1, "cursor": 10 }
            """
            return (200, Data(body.utf8))
        }
        return (404, Data("{}".utf8))
    }
}
