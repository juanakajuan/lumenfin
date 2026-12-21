import Foundation
import XCTest

final class WatchedEpisodesTests: XCTestCase {
    private func makeTempProfileURL() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-watched-tests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
    }

    private func makeSampleSeries() -> MediaMeta {
        MediaMeta(
            id: "tt0460681",
            kind: "series",
            name: "Supernatural",
            videos: [
                VideoEpisode(id: "tt0460681:1:1", title: "Pilot", season: 1, episode: 1, released: "2005-09-13"),
                VideoEpisode(id: "tt0460681:1:2", title: "Wendigo", season: 1, episode: 2, released: "2005-09-20"),
                VideoEpisode(id: "tt0460681:1:3", title: "Dead in the Water", season: 1, episode: 3, released: "2005-09-27"),
                VideoEpisode(id: "tt0460681:2:1", title: "In My Time of Dying", season: 2, episode: 1, released: "2006-09-28"),
                VideoEpisode(id: "tt0460681:2:2", title: "Everybody Loves a Clown", season: 2, episode: 2, released: "2006-10-05"),
                VideoEpisode(id: "tt0460681:2:3", title: "Future Episode", season: 2, episode: 3, released: "2099-01-01"),
            ]
        )
    }

    func testWatchCompletionPolicyForEpisodes() {
        XCTAssertFalse(
            WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: 2100,
                durationSeconds: 2640,
                isSeriesEpisode: true,
                ended: false
            )
        )
        XCTAssertTrue(
            WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: 2380,
                durationSeconds: 2640,
                isSeriesEpisode: true,
                ended: false
            )
        )

        XCTAssertTrue(
            WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: 1188,
                durationSeconds: 1320,
                isSeriesEpisode: true,
                ended: false
            )
        )

        XCTAssertFalse(
            WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: 3240,
                durationSeconds: 3600,
                isSeriesEpisode: true,
                ended: false
            )
        )
        XCTAssertTrue(
            WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: 3320,
                durationSeconds: 3600,
                isSeriesEpisode: true,
                ended: false
            )
        )

        XCTAssertFalse(
            WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: 11,
                durationSeconds: 12,
                isSeriesEpisode: true,
                ended: false
            )
        )
        XCTAssertTrue(
            WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: 12,
                durationSeconds: 12,
                isSeriesEpisode: true,
                ended: true
            )
        )
    }

    func testWatchCompletionPolicyForMoviesAndNextEpisodeAdvance() {
        XCTAssertFalse(
            WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: 6480,
                durationSeconds: 7200,
                isSeriesEpisode: false,
                ended: false
            )
        )
        XCTAssertTrue(
            WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: 6720,
                durationSeconds: 7200,
                isSeriesEpisode: false,
                ended: false
            )
        )

        XCTAssertFalse(
            WatchCompletionPolicy.shouldMarkWatchedWhenAdvancingNext(
                positionSeconds: 1000,
                durationSeconds: 2640,
                ended: false
            )
        )
        XCTAssertTrue(
            WatchCompletionPolicy.shouldMarkWatchedWhenAdvancingNext(
                positionSeconds: 2260,
                durationSeconds: 2640,
                ended: false
            )
        )
    }

    @MainActor
    func testMarkUnwatchedResetsStalePositionAndRemovesFromContinueWatching() {
        let store = AppStore(profileURL: makeTempProfileURL())
        let series = makeSampleSeries()
        let ep1 = series.videos[0]
        let stream = StreamSource(
            addonName: "Test",
            name: "1080p",
            description: "Test stream",
            label: "1080p",
            url: URL(string: "https://example.com/s01e01.mkv")!
        )

        store.recordProgress(
            meta: series,
            episode: ep1,
            stream: stream,
            positionSeconds: 2500,
            durationSeconds: 2640,
            watched: true
        )
        XCTAssertTrue(store.isEpisodeWatched(for: series, episode: ep1))
        XCTAssertTrue(store.continueWatchingEntries.isEmpty)

        store.markWatched(meta: series, episode: ep1, watched: false)
        XCTAssertFalse(store.isEpisodeWatched(for: series, episode: ep1))
        let entry = store.historyEntry(for: series, episode: ep1)
        XCTAssertEqual(entry?.positionSeconds ?? -1, 0, accuracy: 0.001)
        XCTAssertEqual(entry?.progress ?? -1, 0, accuracy: 0.001)
    }

    @MainActor
    func testMarkSeasonWatchedAndStats() {
        let store = AppStore(profileURL: makeTempProfileURL())
        let series = makeSampleSeries()

        let initialS1 = store.seasonWatchStats(for: series, season: 1)
        XCTAssertEqual(initialS1.watched, 0)
        XCTAssertEqual(initialS1.total, 3)
        XCTAssertFalse(initialS1.allReleasedWatched)

        store.markSeasonWatched(meta: series, season: 1, watched: true)
        let afterS1 = store.seasonWatchStats(for: series, season: 1)
        XCTAssertEqual(afterS1.watched, 3)
        XCTAssertEqual(afterS1.total, 3)
        XCTAssertTrue(afterS1.allReleasedWatched)

        let s2Stats = store.seasonWatchStats(for: series, season: 2)
        XCTAssertEqual(s2Stats.watched, 0)
        XCTAssertEqual(s2Stats.total, 3)
        XCTAssertFalse(s2Stats.allReleasedWatched)

        store.markSeasonWatched(meta: series, season: 2, watched: true)
        let afterS2 = store.seasonWatchStats(for: series, season: 2)
        XCTAssertEqual(afterS2.watched, 2)
        XCTAssertEqual(afterS2.total, 3)
        XCTAssertTrue(afterS2.allReleasedWatched)
        XCTAssertTrue(store.isMediaWatched(series))

        store.markSeasonWatched(meta: series, season: 1, watched: false)
        XCTAssertEqual(store.seasonWatchStats(for: series, season: 1).watched, 0)
        XCTAssertEqual(store.seasonWatchStats(for: series, season: 2).watched, 2)
        XCTAssertFalse(store.isMediaWatched(series))
    }

    @MainActor
    func testMarkEpisodesWatchedUpToAndNextUnwatchedAdvancement() {
        let store = AppStore(profileURL: makeTempProfileURL())
        let series = makeSampleSeries()
        let ep1 = series.videos[0]
        let ep2 = series.videos[1]
        let ep3 = series.videos[2]
        let s2ep1 = series.videos[3]
        let s2ep2 = series.videos[4]

        XCTAssertFalse(store.hasUnwatchedEpisodesBefore(meta: series, episode: ep1))
        XCTAssertTrue(store.hasUnwatchedEpisodesBefore(meta: series, episode: s2ep1))

        store.markEpisodesWatchedUpTo(meta: series, episode: s2ep1)
        XCTAssertTrue(store.isEpisodeWatched(for: series, episode: ep1))
        XCTAssertTrue(store.isEpisodeWatched(for: series, episode: ep2))
        XCTAssertTrue(store.isEpisodeWatched(for: series, episode: ep3))
        XCTAssertTrue(store.isEpisodeWatched(for: series, episode: s2ep1))
        XCTAssertFalse(store.isEpisodeWatched(for: series, episode: s2ep2))
        XCTAssertFalse(store.hasUnwatchedEpisodesBefore(meta: series, episode: s2ep1))

        let next = store.nextUnwatchedEpisode(for: series, after: s2ep1)
        XCTAssertEqual(next?.id, s2ep2.id)
    }

    @MainActor
    func testEpisodeLookupMatchesAcrossProviderVideoIdsBySeasonAndEpisode() {
        let store = AppStore(profileURL: makeTempProfileURL())
        let series = makeSampleSeries()
        let stream = StreamSource(
            addonName: "Test",
            name: "1080p",
            description: "",
            label: "1080p",
            url: URL(string: "https://example.com/s01e02.mkv")!
        )

        let alternateEpisode = VideoEpisode(
            id: "alt-provider:1:2",
            title: "Wendigo",
            season: 1,
            episode: 2
        )
        store.recordProgress(
            meta: series,
            episode: alternateEpisode,
            stream: stream,
            positionSeconds: 2600,
            durationSeconds: 2640,
            watched: true
        )

        let canonicalEp2 = series.videos[1]
        XCTAssertTrue(store.isEpisodeWatched(for: series, episode: canonicalEp2))
        XCTAssertEqual(store.historyEntry(for: series, episode: canonicalEp2)?.watched, true)
    }

    @MainActor
    func testLegacyNearCompleteHistoryPromotedToWatchedOnProfileLoad() throws {
        let profileURL = makeTempProfileURL()
        let series = makeSampleSeries()
        let finishedEntry = WatchHistoryEntry(
            meta: series.slimSummary(),
            videoId: "tt0460681:1:1",
            episodeTitle: "Pilot",
            season: 1,
            episode: 1,
            positionSeconds: 2500,
            durationSeconds: 2640,
            watched: false,
            timesWatched: 0,
            updatedAt: Date()
        )
        let inProgressEntry = WatchHistoryEntry(
            meta: series.slimSummary(),
            videoId: "tt0460681:1:2",
            episodeTitle: "Wendigo",
            season: 1,
            episode: 2,
            positionSeconds: 900,
            durationSeconds: 2640,
            watched: false,
            timesWatched: 0,
            updatedAt: Date()
        )
        let profileData = ProfileData(history: [finishedEntry, inProgressEntry])
        let multi = MultiProfileStoreData(
            activeProfileId: .main,
            profiles: [StoredProfile(meta: .mainDefault(), data: profileData)]
        )
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        let data = try encoder.encode(multi)
        try FileManager.default.createDirectory(
            at: profileURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try data.write(to: profileURL, options: .atomic)

        let loadedStore = AppStore(profileURL: profileURL)
        XCTAssertTrue(loadedStore.isEpisodeWatched(for: series, episode: series.videos[0]))
        XCTAssertFalse(loadedStore.isEpisodeWatched(for: series, episode: series.videos[1]))
        XCTAssertEqual(loadedStore.continueWatchingEntries.map(\.videoId), ["tt0460681:1:2"])
    }
}
