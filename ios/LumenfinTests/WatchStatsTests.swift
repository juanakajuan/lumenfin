import Foundation
import XCTest

final class WatchStatsTests: XCTestCase {
    private let calendar: Calendar = {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(secondsFromGMT: 0)!
        return cal
    }()

    private func makeTempProfileURL() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-watch-stats-tests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
    }

    private func makeDate(year: Int, month: Int, day: Int = 5) -> Date {
        calendar.date(
            from: DateComponents(
                timeZone: calendar.timeZone,
                year: year,
                month: month,
                day: day,
                hour: 12,
                minute: 0,
                second: 0
            )
        )!
    }

    private func makeStream() -> StreamSource {
        StreamSource(
            addonName: "Test",
            name: "1080p",
            description: "Test stream",
            label: "1080p",
            url: URL(string: "https://stream.example/video.mp4")!
        )
    }

    private func makeMovieMeta(
        id: String = "m",
        name: String = "Movie",
        genres: [String] = ["Drama", " drama "],
        runtime: String? = nil
    ) -> MediaMeta {
        MediaMeta(
            id: id,
            kind: "movie",
            name: name,
            genres: genres,
            runtime: runtime
        )
    }

    private func makeMovieEntry(
        plays: Int,
        position: Double,
        duration: Double = 3600,
        watched: Bool? = nil,
        updatedAt: Date? = nil
    ) -> WatchHistoryEntry {
        let resolvedWatched = watched ?? (position == 0 && plays > 0)
        return WatchHistoryEntry(
            meta: makeMovieMeta(),
            videoId: "m",
            positionSeconds: position,
            durationSeconds: duration,
            watched: resolvedWatched,
            timesWatched: plays,
            watchPeriods: nil,
            updatedAt: updatedAt ?? makeDate(year: 2026, month: 3)
        )
    }

    func testLegacyHistoryDatesOnlyLatestPlayAndNeverCountsCreditsTwice() throws {
        var entry = makeMovieEntry(plays: 3, position: 0)
        entry.positionSeconds = 3540
        XCTAssertEqual(entry.totalMs(), 10_800_000)
        XCTAssertEqual(entry.periodsAt(now: entry.updatedAt, calendar: calendar).monthMs, 3_600_000)

        entry.timesWatched = 0
        XCTAssertEqual(entry.totalMs(), 3_600_000)

        entry.updatedAt = Date(timeIntervalSince1970: 0)
        XCTAssertEqual(
            entry.periodsAt(now: makeDate(year: 2026, month: 3), calendar: calendar),
            .zero
        )

        let replay = makeMovieEntry(plays: 1, position: 900)
        XCTAssertEqual(replay.totalMs(), 4_500_000)
        XCTAssertEqual(replay.periodsAt(now: replay.updatedAt, calendar: calendar).yearMs, 900_000)

        XCTAssertEqual(makeMovieEntry(plays: 0, position: 6000).totalMs(), 3_600_000)

        let legacyJSON = """
        {
          "meta": {
            "id": "tt_legacy",
            "kind": "movie",
            "name": "Legacy Film"
          },
          "videoId": "tt_legacy",
          "positionSeconds": 1200,
          "durationSeconds": 3600,
          "watched": true,
          "timesWatched": 2,
          "updatedAt": "2026-03-05T12:00:00Z"
        }
        """
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let decoded = try decoder.decode(WatchHistoryEntry.self, from: Data(legacyJSON.utf8))
        XCTAssertNil(decoded.watchPeriods)
        XCTAssertEqual(decoded.completions, 2)
        XCTAssertEqual(decoded.totalMs(), 7_200_000)
    }

    @MainActor
    func testRepeatedSavesAndRewatchesSpanMonthsAndYears() {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }
        let store = AppStore(profileURL: profileURL)
        let meta = makeMovieMeta()
        let stream = makeStream()

        @discardableResult
        func record(year: Int, month: Int, watched: Bool, position: Double) -> WatchPeriods {
            let now = makeDate(year: year, month: month)
            store.recordProgress(
                meta: meta,
                episode: nil,
                stream: stream,
                positionSeconds: position,
                durationSeconds: 3600,
                watched: watched,
                updatedAt: now,
                calendar: calendar
            )
            return store.history[0].periodsAt(now: now, calendar: calendar)
        }

        record(year: 2025, month: 12, watched: false, position: 600)
        record(year: 2025, month: 12, watched: false, position: 600)
        let jan = record(year: 2026, month: 1, watched: true, position: 3500)
        XCTAssertEqual(jan, WatchPeriods(monthMs: 3_000_000, yearMs: 3_000_000))
        XCTAssertEqual(record(year: 2026, month: 1, watched: true, position: 3600), jan)

        record(year: 2026, month: 1, watched: false, position: 120)
        record(year: 2026, month: 1, watched: true, position: 3600)
        let feb = record(year: 2026, month: 2, watched: false, position: 180)
        XCTAssertEqual(feb, WatchPeriods(monthMs: 180_000, yearMs: 6_780_000))

        let stats = store.watchStats(
            sort: .mostRewatched,
            now: makeDate(year: 2026, month: 3),
            calendar: calendar
        )
        XCTAssertEqual(stats.totalMs, 7_380_000)
        XCTAssertEqual(stats.periods, WatchPeriods(monthMs: 0, yearMs: 6_780_000))
        XCTAssertEqual(stats.movies, 2)
        XCTAssertEqual(stats.titles.first?.stats.rewatches, 1)

        store.recordProgress(
            meta: meta,
            episode: nil,
            stream: stream,
            positionSeconds: 3600,
            durationSeconds: 3600,
            watched: true,
            incrementCompletion: true,
            updatedAt: makeDate(year: 2026, month: 3),
            calendar: calendar
        )
        XCTAssertEqual(store.history[0].completions, 3)

        store.recordProgress(
            meta: meta,
            episode: nil,
            stream: stream,
            positionSeconds: 3600,
            durationSeconds: 3600,
            watched: true,
            incrementCompletion: false,
            updatedAt: makeDate(year: 2026, month: 3),
            calendar: calendar
        )
        XCTAssertEqual(store.history[0].completions, 3)
    }

    @MainActor
    func testRanksEpisodeReplaysSeparatelyFromFullRunsAndIgnoresUpcoming() {
        let show = MediaMeta(
            id: "m",
            kind: "series",
            name: "Show",
            genres: ["Drama", "Crime"],
            videos: (1...3).map { episode in
                VideoEpisode(
                    id: "ep\(episode)",
                    title: "Episode \(episode)",
                    season: 1,
                    episode: episode,
                    released: episode == 3 ? "2027-01-01" : "2025-01-01"
                )
            }
        )

        let now = makeDate(year: 2026, month: 3)
        let history: [WatchHistoryEntry] = [
            makeMovieEntry(plays: 2, position: 0, duration: 3600, watched: true, updatedAt: now),
            WatchHistoryEntry(
                meta: show,
                videoId: "ep1",
                season: 1,
                episode: 1,
                positionSeconds: 0,
                durationSeconds: 600,
                watched: true,
                timesWatched: 3,
                updatedAt: now
            ),
            WatchHistoryEntry(
                meta: show,
                videoId: "ep2",
                season: 1,
                episode: 2,
                positionSeconds: 0,
                durationSeconds: 600,
                watched: true,
                timesWatched: 2,
                updatedAt: now
            ),
        ]

        let byRewatch = WatchStats.build(
            history: history,
            now: now,
            calendar: calendar,
            sort: .mostRewatched
        )
        XCTAssertEqual(byRewatch.titles.count, 2)
        XCTAssertEqual(byRewatch.episodes, 5)
        XCTAssertEqual(byRewatch.titles[0].meta.name, "Show")
        XCTAssertEqual(byRewatch.titles[0].stats.rewatches, 3)
        XCTAssertEqual(byRewatch.titles[0].stats.seriesRuns, 2)
        XCTAssertEqual(
            byRewatch.genres,
            [
                WatchStatsBreakdownItem(label: "Drama", timeMs: 10_200_000),
                WatchStatsBreakdownItem(label: "Crime", timeMs: 3_000_000),
            ]
        )
        XCTAssertEqual(
            byRewatch.kinds,
            [
                WatchStatsBreakdownItem(label: "Movies", timeMs: 7_200_000),
                WatchStatsBreakdownItem(label: "Series", timeMs: 3_000_000),
                WatchStatsBreakdownItem(label: "Anime", timeMs: 0),
            ]
        )

        let byTime = WatchStats.build(
            history: history,
            now: now,
            calendar: calendar,
            sort: .mostTimeWatched
        )
        XCTAssertEqual(byTime.titles[0].meta.name, "Movie")

        let later = WatchStats.titleStats(
            for: show,
            history: history,
            today: CalendarYMD(year: 2027, month: 3, day: 5)
        )
        XCTAssertEqual(later?.seriesRuns, 0)

        XCTAssertEqual(
            LibrarySort.availableOptions(for: .watchLater),
            [.lastAdded, .name, .nameReverse]
        )
        XCTAssertEqual(
            LibrarySort.availableOptions(for: .watched),
            [.lastWatched, .name, .nameReverse]
        )
    }

    @MainActor
    func testManualCompletionPreservesDurationAndUsesKnownRuntime() {
        let profileURL = makeTempProfileURL()
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }
        let store = AppStore(profileURL: profileURL)

        let movie = makeMovieMeta(runtime: "1h 15m")
        let stream = makeStream()
        let now = makeDate(year: 2026, month: 3)

        store.recordProgress(
            meta: movie,
            episode: nil,
            stream: stream,
            positionSeconds: 120,
            durationSeconds: 3600,
            watched: false,
            updatedAt: now,
            calendar: calendar
        )
        store.markWatched(meta: movie, episode: nil, watched: true, updatedAt: now, calendar: calendar)
        XCTAssertEqual(store.history[0].totalMs(), 3_600_000)

        store.clearHistory()
        store.markWatched(meta: movie, episode: nil, watched: true, updatedAt: now, calendar: calendar)
        XCTAssertEqual(store.history[0].totalMs(), 4_500_000)

        let payload = store.buildPushPayload()
        XCTAssertEqual(payload.progress.first?.durationMs, 4_500_000)

        let ep = VideoEpisode(
            id: "tt_show:1:1",
            title: "Pilot",
            season: 1,
            episode: 1,
            released: "2025-01-01",
            runtime: "47 min"
        )
        let series = MediaMeta(id: "tt_show", kind: "series", name: "Runtime Show", videos: [ep])
        store.markWatched(meta: series, episode: ep, watched: true, updatedAt: now, calendar: calendar)
        XCTAssertEqual(store.history[0].totalMs(), 2_820_000)

        XCTAssertEqual(WatchStats.runtimeMs(raw: "47 min"), 2_820_000)
        XCTAssertEqual(WatchStats.runtimeMs(raw: "1h 15m"), 4_500_000)
        XCTAssertNil(WatchStats.runtimeMs(raw: "unknown"))
    }

    @MainActor
    func testPeriodsRoundTripWithProgressAndObeyLWWTombstonesClearAndProfileSwitches() throws {
        let now = makeDate(year: 2026, month: 3)
        let sourceURL = makeTempProfileURL()
        let targetURL = makeTempProfileURL()
        defer {
            try? FileManager.default.removeItem(at: sourceURL.deletingLastPathComponent())
            try? FileManager.default.removeItem(at: targetURL.deletingLastPathComponent())
        }

        let source = AppStore(profileURL: sourceURL)
        let movie = makeMovieMeta()
        let stream = makeStream()

        source.recordProgress(
            meta: movie,
            episode: nil,
            stream: stream,
            positionSeconds: 0,
            durationSeconds: 3600,
            watched: true,
            updatedAt: now,
            calendar: calendar
        )
        source.recordProgress(
            meta: movie,
            episode: nil,
            stream: stream,
            positionSeconds: 600,
            durationSeconds: 3600,
            watched: false,
            updatedAt: now,
            calendar: calendar
        )

        let pushed = try XCTUnwrap(source.buildPushPayload().progress.first)
        XCTAssertEqual(pushed.watchPeriods, WatchPeriods(monthMs: 4_200_000, yearMs: 4_200_000))

        let encoded = try JSONEncoder().encode(pushed)
        let jsonObject = try XCTUnwrap(JSONSerialization.jsonObject(with: encoded) as? [String: Any])
        let periodsDict = try XCTUnwrap(jsonObject["watch_periods"] as? [String: Any])
        XCTAssertEqual(periodsDict["month_ms"] as? Int64, 4_200_000)
        XCTAssertEqual(periodsDict["year_ms"] as? Int64, 4_200_000)

        let decodedRecord = try JSONDecoder().decode(SyncProgressRecord.self, from: encoded)
        XCTAssertEqual(decodedRecord.watchPeriods, WatchPeriods(monthMs: 4_200_000, yearMs: 4_200_000))

        let legacyWireRecord = SyncProgressRecord(
            kind: "movie",
            metaId: "m2",
            videoId: "m2",
            title: "Legacy Wire",
            positionMs: 1000,
            durationMs: 3600_000,
            watched: false,
            timesWatched: 0,
            watchPeriods: nil,
            updatedAtMs: 5000,
            removed: false
        )
        let legacyEncoded = try JSONEncoder().encode(legacyWireRecord)
        let legacyDict = try XCTUnwrap(JSONSerialization.jsonObject(with: legacyEncoded) as? [String: Any])
        XCTAssertNil(legacyDict["watch_periods"])

        let tombstoneWire = SyncProgressRecord(
            kind: pushed.kind,
            metaId: pushed.metaId,
            videoId: pushed.videoId,
            title: pushed.title,
            poster: pushed.poster,
            positionMs: pushed.positionMs,
            durationMs: pushed.durationMs,
            watched: pushed.watched,
            timesWatched: pushed.timesWatched,
            watchPeriods: WatchPeriods(monthMs: 100, yearMs: 200),
            updatedAtMs: pushed.updatedAtMs + 1,
            removed: true
        )
        XCTAssertNil(tombstoneWire.watchPeriods)
        let tombstoneEncoded = try JSONEncoder().encode(tombstoneWire)
        let tombstoneDict = try XCTUnwrap(JSONSerialization.jsonObject(with: tombstoneEncoded) as? [String: Any])
        XCTAssertNil(tombstoneDict["watch_periods"])

        let target = AppStore(profileURL: targetURL)
        target.applySyncPull(SyncPullResponse(cursor: 5, progress: [decodedRecord]))
        XCTAssertEqual(target.currentSyncCursorForTesting, 5)

        let mainProfileId = target.activeProfileId
        let guest = try target.createProfile(name: "Guest", color: .ocean, copyAddons: false)
        target.switchProfile(to: guest.id)
        XCTAssertTrue(target.watchStats(sort: .mostRewatched, now: now, calendar: calendar).titles.isEmpty)

        target.switchProfile(to: mainProfileId)
        let stale = SyncProgressRecord(
            kind: decodedRecord.kind,
            metaId: decodedRecord.metaId,
            videoId: decodedRecord.videoId,
            title: decodedRecord.title,
            poster: decodedRecord.poster,
            positionMs: decodedRecord.positionMs,
            durationMs: decodedRecord.durationMs,
            watched: decodedRecord.watched,
            timesWatched: decodedRecord.timesWatched,
            watchPeriods: nil,
            updatedAtMs: decodedRecord.updatedAtMs - 1,
            removed: false
        )
        target.applySyncPull(SyncPullResponse(cursor: 4, progress: [stale]))
        XCTAssertEqual(target.currentSyncCursorForTesting, 5)
        let statsAfterStale = target.watchStats(sort: .mostRewatched, now: now, calendar: calendar)
        XCTAssertEqual(statsAfterStale.periods.monthMs, 4_200_000)

        target.applySyncPull(SyncPullResponse(cursor: 6, progress: [tombstoneWire]))
        XCTAssertEqual(target.currentSyncCursorForTesting, 6)
        XCTAssertEqual(target.watchStats(sort: .mostRewatched, now: now, calendar: calendar).totalMs, 0)
    }

    func testFormatterMatchesDesktopSummaryConventions() {
        XCTAssertEqual(WatchStatsFormatter.watchTime(ms: 0), "0m")
        XCTAssertEqual(WatchStatsFormatter.watchTime(ms: 15_000), "<1m")
        XCTAssertEqual(WatchStatsFormatter.watchTime(ms: 45 * 60_000), "45m")
        XCTAssertEqual(WatchStatsFormatter.watchTime(ms: 120 * 60_000), "2h")
        XCTAssertEqual(WatchStatsFormatter.watchTime(ms: 125 * 60_000), "2h 5m")

        let inProgress = TitleStats(timeMs: 20 * 60_000, completions: 0, rewatches: 0, seriesRuns: nil, episodic: false)
        XCTAssertEqual(WatchStatsFormatter.detailSummary(inProgress), "In progress  ·  20m watched")

        let movieRewatched = TitleStats(timeMs: 4 * 3_600_000, completions: 2, rewatches: 1, seriesRuns: nil, episodic: false)
        XCTAssertEqual(WatchStatsFormatter.detailSummary(movieRewatched), "Watched 2×  ·  1 rewatch  ·  4h watched")

        let seriesRuns = TitleStats(timeMs: 50 * 60_000, completions: 5, rewatches: 3, seriesRuns: 2, episodic: true)
        XCTAssertEqual(
            WatchStatsFormatter.detailSummary(seriesRuns),
            "5 episode plays  ·  3 episode rewatches  ·  2 full runs  ·  50m watched"
        )
    }
}
