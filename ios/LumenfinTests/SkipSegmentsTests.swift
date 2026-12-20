import XCTest

final class SkipSegmentsTests: XCTestCase {
    func testParseStremioIdentifiers() {
        let imdbEp = SkipLookupQuery.parse(
            metaId: "tt0903747",
            metaKind: "series",
            videoId: "tt0903747:2:1",
            season: 2,
            episode: 1
        )
        XCTAssertEqual(imdbEp.imdbId, "tt0903747")
        XCTAssertEqual(imdbEp.season, 2)
        XCTAssertEqual(imdbEp.episode, 1)
        XCTAssertTrue(imdbEp.hasRemoteLookupKey)
        XCTAssertFalse(imdbEp.isMovie)

        let tmdbEp = SkipLookupQuery.parse(
            metaId: "tmdb:1396",
            metaKind: "series",
            videoId: "tmdb:1396:1:3",
            season: nil,
            episode: nil
        )
        XCTAssertEqual(tmdbEp.tmdbId, 1396)
        XCTAssertEqual(tmdbEp.season, 1)
        XCTAssertEqual(tmdbEp.episode, 3)
        XCTAssertTrue(tmdbEp.hasRemoteLookupKey)

        let kitsuEp = SkipLookupQuery.parse(
            metaId: "kitsu:7442",
            metaKind: "series",
            videoId: "kitsu:7442:5",
            season: nil,
            episode: nil
        )
        XCTAssertEqual(kitsuEp.kitsuId, 7442)
        XCTAssertEqual(kitsuEp.episode, 5)
        XCTAssertTrue(kitsuEp.hasRemoteLookupKey)

        let malEp = SkipLookupQuery.parse(
            metaId: "mal:16498",
            metaKind: "series",
            videoId: "mal:16498:1",
            season: nil,
            episode: 1
        )
        XCTAssertEqual(malEp.malId, 16498)
        XCTAssertEqual(malEp.episode, 1)
        XCTAssertTrue(malEp.hasRemoteLookupKey)

        let movie = SkipLookupQuery.parse(
            metaId: "tt0133093",
            metaKind: "movie",
            videoId: "tt0133093",
            season: nil,
            episode: nil
        )
        XCTAssertTrue(movie.isMovie)
        XCTAssertFalse(movie.hasRemoteLookupKey)

        let invalid = SkipLookupQuery.parse(
            metaId: "verify::http://127.0.0.1/clip.mkv",
            metaKind: "movie",
            videoId: nil,
            season: nil,
            episode: nil
        )
        XCTAssertNil(invalid.imdbId)
        XCTAssertFalse(invalid.hasRemoteLookupKey)
    }

    func testParseIntroDBResponse() {
        let json = """
        {
          "imdb_id": "tt0903747",
          "media_type": "tv",
          "season": 2,
          "episode": 1,
          "intro": { "start_sec": 77, "end_sec": 94, "start_ms": 77000, "end_ms": 94000, "confidence": 1 },
          "recap": { "start_sec": 95, "end_sec": 259, "start_ms": 95000, "end_ms": 259000, "confidence": 1 },
          "outro": { "start_sec": 2791, "end_sec": 2843 }
        }
        """.data(using: .utf8)!

        let segments = SkipSegmentResolver.parseIntroDB(data: json)
        XCTAssertEqual(segments.count, 2)
        XCTAssertEqual(segments[0].kind, .recap)
        XCTAssertEqual(segments[0].startTime, 95, accuracy: 0.01)
        XCTAssertEqual(segments[0].endTime, 259, accuracy: 0.01)
        XCTAssertEqual(segments[0].source, .introDB)

        XCTAssertEqual(segments[1].kind, .intro)
        XCTAssertEqual(segments[1].startTime, 77, accuracy: 0.01)
        XCTAssertEqual(segments[1].endTime, 94, accuracy: 0.01)
        XCTAssertEqual(segments[1].source, .introDB)
    }

    func testParseTheIntroDBResponseHandlesNullStart() {
        let json = """
        {
          "tmdb_id": 1399,
          "type": "tv",
          "season": 2,
          "episode": 1,
          "intro": [{ "start_ms": null, "end_ms": 113463 }],
          "recap": [{ "start_ms": 2000, "end_ms": 48000 }],
          "credits": [{ "start_ms": 3081419, "end_ms": null }]
        }
        """.data(using: .utf8)!

        let segments = SkipSegmentResolver.parseTheIntroDB(data: json)
        XCTAssertEqual(segments.count, 2)
        XCTAssertEqual(segments[0].kind, .recap)
        XCTAssertEqual(segments[0].startTime, 2.0, accuracy: 0.01)
        XCTAssertEqual(segments[0].endTime, 48.0, accuracy: 0.01)
        XCTAssertEqual(segments[1].kind, .intro)
        XCTAssertEqual(segments[1].startTime, 0.0, accuracy: 0.01)
        XCTAssertEqual(segments[1].endTime, 113.463, accuracy: 0.01)
    }

    func testParseAniSkipResponseFiltersEnding() {
        let json = """
        {
          "found": true,
          "results": [
            { "interval": { "startTime": 0.0, "endTime": 42.5 }, "skipType": "recap" },
            { "interval": { "startTime": 47.365, "endTime": 137.365 }, "skipType": "op" },
            { "interval": { "startTime": 1340.0, "endTime": 1430.0 }, "skipType": "ed" }
          ]
        }
        """.data(using: .utf8)!

        let segments = SkipSegmentResolver.parseAniSkip(data: json)
        XCTAssertEqual(segments.count, 2)
        XCTAssertEqual(segments[0].kind, .recap)
        XCTAssertEqual(segments[1].kind, .intro)
        XCTAssertEqual(segments[1].startTime, 47.365, accuracy: 0.001)
        XCTAssertEqual(segments[1].endTime, 137.365, accuracy: 0.001)
    }

    func testChapterClassificationAndInference() {
        let chapters: [MediaChapter] = [
            MediaChapter(start: 0, end: 0, title: "01. Previously on Breaking Bad"),
            MediaChapter(start: 45, end: 0, title: "Chapter 2: Opening Credits"),
            MediaChapter(start: 135, end: 0, title: "Episode"),
            MediaChapter(start: 2700, end: 2800, title: "Ending Credits"),
        ]

        let segments = SkipSegmentResolver.segments(from: chapters, duration: 2800)
        XCTAssertEqual(segments.count, 2)

        XCTAssertEqual(segments[0].kind, .recap)
        XCTAssertEqual(segments[0].startTime, 0, accuracy: 0.01)
        XCTAssertEqual(segments[0].endTime, 45, accuracy: 0.01)
        XCTAssertEqual(segments[0].source, .chapter)

        XCTAssertEqual(segments[1].kind, .intro)
        XCTAssertEqual(segments[1].startTime, 45, accuracy: 0.01)
        XCTAssertEqual(segments[1].endTime, 135, accuracy: 0.01)
        XCTAssertEqual(segments[1].source, .chapter)

        XCTAssertNil(SkipSegmentResolver.classifyChapterTitle("Opening Scene", startTime: 0))
        XCTAssertNil(SkipSegmentResolver.classifyChapterTitle("Outro", startTime: 2500))
        XCTAssertNil(SkipSegmentResolver.classifyChapterTitle("Post-Credits", startTime: 2750))
        XCTAssertEqual(SkipSegmentResolver.classifyChapterTitle("[OP]", startTime: 90), .intro)
        XCTAssertEqual(SkipSegmentResolver.classifyChapterTitle("Recap", startTime: 0), .recap)
    }

    func testMergePrioritizesChaptersOverRemotePerKind() {
        let chapterIntro = SkipSegment(kind: .intro, startTime: 82, endTime: 172, source: .chapter)
        let remoteIntro = SkipSegment(kind: .intro, startTime: 80, endTime: 170, source: .introDB)
        let remoteRecap = SkipSegment(kind: .recap, startTime: 0, endTime: 40, source: .introDB)
        let fallbackRecap = SkipSegment(kind: .recap, startTime: 2, endTime: 38, source: .theIntroDB)

        let merged = SkipSegmentResolver.merge(
            chapterSegments: [chapterIntro],
            remoteSegments: [remoteIntro, remoteRecap, fallbackRecap],
            duration: 1440
        )

        XCTAssertEqual(merged.count, 2)
        XCTAssertEqual(merged[0].kind, .recap)
        XCTAssertEqual(merged[0].source, .introDB)
        XCTAssertEqual(merged[0].startTime, 0, accuracy: 0.01)

        XCTAssertEqual(merged[1].kind, .intro)
        XCTAssertEqual(merged[1].source, .chapter)
        XCTAssertEqual(merged[1].startTime, 82, accuracy: 0.01)
    }

    func testActiveSegmentLookupBoundaries() {
        let recap = SkipSegment(kind: .recap, startTime: 0, endTime: 30, source: .introDB)
        let intro = SkipSegment(kind: .intro, startTime: 60, endTime: 150, source: .chapter)
        let segments = [recap, intro]

        XCTAssertEqual(SkipSegmentResolver.activeSegment(in: segments, at: 0)?.kind, .recap)
        XCTAssertEqual(SkipSegmentResolver.activeSegment(in: segments, at: 29.5)?.kind, .recap)
        XCTAssertNil(SkipSegmentResolver.activeSegment(in: segments, at: 29.8))
        XCTAssertNil(SkipSegmentResolver.activeSegment(in: segments, at: 45))
        XCTAssertEqual(SkipSegmentResolver.activeSegment(in: segments, at: 60)?.kind, .intro)
        XCTAssertEqual(SkipSegmentResolver.activeSegment(in: segments, at: 120)?.kind, .intro)
        XCTAssertNil(SkipSegmentResolver.activeSegment(in: segments, at: 150))
    }
}
