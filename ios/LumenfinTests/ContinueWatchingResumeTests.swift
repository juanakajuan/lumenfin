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

    func testContinueWatchingArtworkPrefersEpisodeThumbnailOverBackdropAndPoster() {
        let epThumb = URL(string: "https://example.com/episodes/s01e03.jpg")!
        let backdrop = URL(string: "https://example.com/series/backdrop.jpg")!
        let poster = URL(string: "https://example.com/series/poster.jpg")!

        let slimSeries = MediaMeta(
            id: "tt0460681",
            kind: "series",
            name: "Supernatural",
            poster: poster,
            background: backdrop
        )
        let entry = WatchHistoryEntry(
            meta: slimSeries,
            videoId: "tt0460681:1:3",
            episodeTitle: "Dead in the Water",
            episodeThumbnail: epThumb,
            season: 1,
            episode: 3,
            positionSeconds: 930,
            durationSeconds: 2600
        )

        XCTAssertEqual(entry.resolvedEpisodeThumbnail, epThumb)
        XCTAssertEqual(entry.continueWatchingArtworkURL, epThumb)
        XCTAssertEqual(entry.continueWatchingArtworkURLs, [epThumb, backdrop, poster])
        XCTAssertEqual(entry.resolvedEpisode?.thumbnail, epThumb)
        XCTAssertFalse(entry.needsContinueWatchingMetadataHydration)
    }

    func testContinueWatchingArtworkFallsBackToMatchedVideoThenBackdropThenPoster() {
        let matchedThumb = URL(string: "https://example.com/episodes/s02e04.jpg")!
        let backdrop = URL(string: "https://example.com/series/backdrop.jpg")!
        let poster = URL(string: "https://example.com/series/poster.jpg")!

        let hydratedSeries = MediaMeta(
            id: "tt0460681",
            kind: "series",
            name: "Supernatural",
            poster: poster,
            background: backdrop,
            videos: [
                VideoEpisode(
                    id: "tt0460681:2:4",
                    title: "Children Shouldn't Play with Dead Things",
                    season: 2,
                    episode: 4,
                    thumbnail: matchedThumb
                )
            ]
        )
        let hydratedEntry = WatchHistoryEntry(
            meta: hydratedSeries,
            videoId: "tt0460681:2:4",
            positionSeconds: 400,
            durationSeconds: 2600
        )
        XCTAssertEqual(hydratedEntry.continueWatchingArtworkURL, matchedThumb)

        let movieWithBackdrop = MediaMeta(
            id: "tt0133093",
            kind: "movie",
            name: "The Matrix",
            poster: poster,
            background: backdrop
        )
        let movieBackdropEntry = WatchHistoryEntry(
            meta: movieWithBackdrop,
            videoId: "tt0133093",
            positionSeconds: 600,
            durationSeconds: 8160
        )
        XCTAssertEqual(movieBackdropEntry.continueWatchingArtworkURL, backdrop)
        XCTAssertFalse(movieBackdropEntry.needsContinueWatchingMetadataHydration)

        let moviePosterOnly = MediaMeta(
            id: "tt0133093",
            kind: "movie",
            name: "The Matrix",
            poster: poster
        )
        let moviePosterEntry = WatchHistoryEntry(
            meta: moviePosterOnly,
            videoId: "tt0133093",
            positionSeconds: 600,
            durationSeconds: 8160
        )
        XCTAssertEqual(moviePosterEntry.continueWatchingArtworkURL, poster)
        XCTAssertTrue(moviePosterEntry.needsContinueWatchingMetadataHydration)
    }

    func testEpisodeThumbnailCodableRoundTripAndLegacyDecoding() throws {
        let epThumb = URL(string: "https://example.com/episodes/s01e02.jpg")!
        let series = MediaMeta(id: "tt0460681", kind: "series", name: "Supernatural")
        let entry = WatchHistoryEntry(
            meta: series,
            videoId: "tt0460681:1:2",
            episodeTitle: "Wendigo",
            episodeThumbnail: epThumb,
            season: 1,
            episode: 2,
            positionSeconds: 500,
            durationSeconds: 2500
        )

        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        let data = try encoder.encode(entry)

        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let decoded = try decoder.decode(WatchHistoryEntry.self, from: data)
        XCTAssertEqual(decoded.episodeThumbnail, epThumb)
        XCTAssertEqual(decoded.continueWatchingArtworkURL, epThumb)

        let legacyJSON = """
        {
          "meta": { "id": "tt0460681", "kind": "series", "name": "Supernatural" },
          "videoId": "tt0460681:1:2",
          "episodeTitle": "Wendigo",
          "season": 1,
          "episode": 2,
          "positionSeconds": 500,
          "durationSeconds": 2500
        }
        """
        let legacyDecoded = try decoder.decode(WatchHistoryEntry.self, from: Data(legacyJSON.utf8))
        XCTAssertNil(legacyDecoded.episodeThumbnail)
        XCTAssertTrue(legacyDecoded.needsContinueWatchingMetadataHydration)
    }
}
