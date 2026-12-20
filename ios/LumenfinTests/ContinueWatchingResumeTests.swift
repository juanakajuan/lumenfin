import Foundation
import XCTest

final class ContinueWatchingResumeTests: XCTestCase {
    func testSavedStreamConvertsToPlayableStreamSource() {
        let streamURL = URL(string: "https://example.com/supernatural-s01e03.mkv")!
        let providerURL = URL(string: "https://addon.example.com/manifest.json")!
        let saved = SavedStream(
            url: streamURL,
            name: "Torrentio",
            description: "1080p BluRay",
            label: "Torrentio 1080p BluRay",
            bingeGroup: "torrentio-1080p",
            headers: ["User-Agent": "Lumenfin"],
            providerURL: providerURL
        )

        let source = saved.asStreamSource()
        XCTAssertNotNil(source)
        XCTAssertEqual(source?.url, streamURL)
        XCTAssertEqual(source?.addonName, "Torrentio")
        XCTAssertEqual(source?.name, "Torrentio")
        XCTAssertEqual(source?.description, "1080p BluRay")
        XCTAssertEqual(source?.label, "Torrentio 1080p BluRay")
        XCTAssertEqual(source?.bingeGroup, "torrentio-1080p")
        XCTAssertEqual(source?.headers, ["User-Agent": "Lumenfin"])
        XCTAssertEqual(source?.providerURL, providerURL)
        XCTAssertEqual(source?.external, false)
    }

    func testSavedStreamWithEmptyNameFallsBackToSavedStreamAddonName() {
        let streamURL = URL(string: "https://example.com/movie.mkv")!
        let saved = SavedStream(url: streamURL)

        let source = saved.asStreamSource()
        XCTAssertEqual(source?.addonName, "Saved Stream")
        XCTAssertEqual(source?.url, streamURL)
    }

    func testSavedStreamWithoutURLReturnsNil() {
        let saved = SavedStream(url: nil, name: "Torrentio", label: "1080p")
        XCTAssertNil(saved.asStreamSource())
    }

    func testResolvedEpisodeForMovieIsNil() {
        let movie = MediaMeta(id: "tt0133093", kind: "movie", name: "The Matrix")
        let entry = WatchHistoryEntry(
            meta: movie,
            videoId: "tt0133093",
            positionSeconds: 1200,
            durationSeconds: 8160
        )

        XCTAssertNil(entry.resolvedEpisode)
    }

    func testResolvedEpisodeMatchesHydratedVideo() {
        let ep = VideoEpisode(
            id: "tt0460681:1:3",
            title: "Dead in the Water",
            season: 1,
            episode: 3,
            released: "2005-09-27",
            description: "Lake mystery"
        )
        let series = MediaMeta(
            id: "tt0460681",
            kind: "series",
            name: "Supernatural",
            videos: [ep]
        )
        let entry = WatchHistoryEntry(
            meta: series,
            videoId: "tt0460681:1:3",
            positionSeconds: 600,
            durationSeconds: 2600
        )

        XCTAssertEqual(entry.resolvedEpisode, ep)
    }

    func testResolvedEpisodeReconstructsFromSlimSeriesEntry() {
        let slimSeries = MediaMeta(id: "tt0460681", kind: "series", name: "Supernatural")
        let entry = WatchHistoryEntry(
            meta: slimSeries,
            videoId: "tt0460681:1:3",
            episodeTitle: "Dead in the Water",
            season: 1,
            episode: 3,
            positionSeconds: 930,
            durationSeconds: 2600
        )

        let resolved = entry.resolvedEpisode
        XCTAssertEqual(resolved?.id, "tt0460681:1:3")
        XCTAssertEqual(resolved?.title, "Dead in the Water")
        XCTAssertEqual(resolved?.season, 1)
        XCTAssertEqual(resolved?.episode, 3)
        XCTAssertEqual(resolved?.shortCode, "S01E03")
    }

    func testResolvedEpisodeParsesSeasonAndEpisodeFromSyncedVideoId() {
        let slimSeries = MediaMeta(id: "tt0460681", kind: "series", name: "Supernatural")
        let entry = WatchHistoryEntry(
            meta: slimSeries,
            videoId: "tt0460681:15:5",
            positionSeconds: 420,
            durationSeconds: 2520
        )

        let resolved = entry.resolvedEpisode
        XCTAssertEqual(resolved?.id, "tt0460681:15:5")
        XCTAssertEqual(resolved?.season, 15)
        XCTAssertEqual(resolved?.episode, 5)
        XCTAssertEqual(resolved?.shortCode, "S15E05")
    }
}
