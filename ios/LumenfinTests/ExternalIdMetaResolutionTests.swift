import Foundation
import XCTest

final class ExternalIdMetaResolutionTests: XCTestCase {
    private func makeManifestBody() -> String {
        """
        {
          "id": "repro.tmdb",
          "name": "Repro",
          "types": ["series"],
          "idPrefixes": ["tt"],
          "resources": [
            {"name": "catalog", "types": ["series"]},
            {"name": "meta", "types": ["series"], "idPrefixes": ["tt"]}
          ],
          "catalogs": [
            {
              "type": "series",
              "id": "tmdb-top",
              "name": "TMDB",
              "extra": [{"name": "search"}, {"name": "skip"}]
            },
            {
              "type": "series",
              "id": "imdb-search",
              "name": "IMDb",
              "extra": [{"name": "search"}, {"name": "skip"}]
            }
          ]
        }
        """
    }

    private func makeReproClient(
        paths: LockedBox<[String]>
    ) -> AddonClient {
        let manifestBody = makeManifestBody()
        let session = StubURLProtocol.jsonSession { request in
            let path = request.url?.path(percentEncoded: true) ?? ""
            paths.withLock { $0.append(path) }
            switch path {
            case "/manifest.json":
                return (200, Data(manifestBody.utf8))
            case "/catalog/series/tmdb-top/search=The%20Pitt.json":
                let body = """
                {
                  "metas": [
                    {"id": "tmdb:999", "type": "series", "name": "The Pitt", "releaseInfo": "2003"},
                    {"id": "tmdb:250307", "type": "series", "name": "The Pitt", "releaseInfo": "2025"}
                  ]
                }
                """
                return (200, Data(body.utf8))
            case "/catalog/series/imdb-search/search=The%20Pitt.json":
                let body = """
                {
                  "metas": [
                    {"id": "tt0000001", "type": "series", "name": "The Pitts", "releaseInfo": "2025"},
                    {"id": "tt0000002", "type": "series", "name": "The Pitt", "releaseInfo": "2003"},
                    {"id": "tt31938062", "type": "series", "name": "The Pitt", "releaseInfo": "2025"}
                  ]
                }
                """
                return (200, Data(body.utf8))
            case "/meta/series/tt31938062.json":
                let body = """
                {
                  "meta": {
                    "id": "tt31938062",
                    "type": "series",
                    "name": "The Pitt",
                    "description": "Pitt description",
                    "imdb_id": "tt31938062",
                    "releaseInfo": "2025",
                    "behaviorHints": {"defaultVideoId": "tt31938062:1:1"},
                    "videos": [
                      {"id": "tt31938062:1:1", "title": "Hour 1", "season": 1, "episode": 1}
                    ]
                  }
                }
                """
                return (200, Data(body.utf8))
            default:
                return (404, Data("{}".utf8))
            }
        }
        return AddonClient(session: session)
    }

    func testResolvesExternalIdByTitleSearchAndRebasesIdentity() async throws {
        let paths = LockedBox<[String]>([])
        let client = makeReproClient(paths: paths)
        let addon = try await client.installAddon(from: "https://repro.example/manifest.json")

        let meta = try await client.fetchMetaFromAddons(
            addons: [addon],
            request: MetaRequest(
                kind: "series",
                id: "tmdb:250307",
                name: "The Pitt",
                year: "2025",
                imdbId: nil
            )
        )

        XCTAssertEqual(
            paths.value,
            [
                "/manifest.json",
                "/catalog/series/tmdb-top/search=The%20Pitt.json",
                "/catalog/series/imdb-search/search=The%20Pitt.json",
                "/meta/series/tt31938062.json",
            ]
        )
        XCTAssertEqual(meta.id, "tmdb:250307")
        XCTAssertEqual(meta.kind, "series")
        XCTAssertEqual(meta.name, "The Pitt")
        XCTAssertEqual(meta.description, "Pitt description")
        XCTAssertEqual(meta.imdbId, "tt31938062")
        XCTAssertEqual(meta.defaultVideo, "tmdb:250307:1:1")
        XCTAssertEqual(meta.videos.count, 1)
        XCTAssertEqual(meta.videos[0].id, "tmdb:250307:1:1")
        XCTAssertEqual(DetailsEnrichmentService.resolveImdbId(for: meta), "tt31938062")
    }

    func testResolvesExternalIdViaImdbHintWithoutCatalogSearch() async throws {
        let paths = LockedBox<[String]>([])
        let client = makeReproClient(paths: paths)
        let addon = try await client.installAddon(from: "https://repro.example/manifest.json")

        let meta = try await client.fetchMetaFromAddons(
            addons: [addon],
            request: MetaRequest(
                kind: "anime",
                id: "tmdb:250307",
                name: "The Pitt",
                year: "2025",
                imdbId: "tt31938062"
            )
        )

        XCTAssertEqual(
            paths.value,
            [
                "/manifest.json",
                "/meta/series/tt31938062.json",
            ]
        )
        XCTAssertEqual(meta.id, "tmdb:250307")
        XCTAssertEqual(meta.kind, "anime")
        XCTAssertEqual(meta.imdbId, "tt31938062")
        XCTAssertEqual(meta.defaultVideo, "tmdb:250307:1:1")
        XCTAssertEqual(meta.videos.first?.id, "tmdb:250307:1:1")
    }

    func testTitleSearchPrefersExactYearOverMissingYearAndPopulatesImdbId() async throws {
        let paths = LockedBox<[String]>([])
        let session = StubURLProtocol.jsonSession { request in
            let path = request.url?.path(percentEncoded: true) ?? ""
            paths.withLock { $0.append(path) }
            switch path {
            case "/catalog/series/search/search=Severance.json":
                let body = """
                {
                  "metas": [
                    {"id": "tt1111111", "type": "series", "name": "Severance"},
                    {"id": "tt11280740", "type": "series", "name": "Severance", "releaseInfo": "2022-"}
                  ]
                }
                """
                return (200, Data(body.utf8))
            case "/meta/series/tt11280740.json":
                let body = """
                {
                  "meta": {
                    "id": "tt11280740",
                    "type": "series",
                    "name": "Severance",
                    "description": "Lumon Industries",
                    "videos": [
                      {"id": "tt11280740", "title": "Pilot", "season": 1, "episode": 1}
                    ]
                  }
                }
                """
                return (200, Data(body.utf8))
            default:
                return (404, Data("{}".utf8))
            }
        }
        let client = AddonClient(session: session)
        let addon = Addon(
            manifestId: "org.example.search",
            name: "Search",
            url: URL(string: "https://search.example/manifest.json")!,
            types: ["series"],
            catalogs: [
                AddonCatalog(id: "search", kind: "series", name: "Search", search: true)
            ],
            resources: [
                AddonResource(name: "meta", types: ["series"], prefixes: ["tt"])
            ]
        )

        let meta = try await client.fetchMetaFromAddons(
            addons: [addon],
            request: MetaRequest(
                kind: "series",
                id: "tmdb:95396",
                name: "Severance",
                year: "2022"
            )
        )

        XCTAssertEqual(
            paths.value,
            [
                "/catalog/series/search/search=Severance.json",
                "/meta/series/tt11280740.json",
            ]
        )
        XCTAssertEqual(meta.id, "tmdb:95396")
        XCTAssertEqual(meta.imdbId, "tt11280740")
        XCTAssertEqual(meta.videos.first?.id, "tmdb:95396")
    }

    func testCanLookupMetaGatesOnProviderOrSearchPath() {
        let metaOnlyAddon = Addon(
            manifestId: "org.example.meta",
            name: "Meta",
            url: URL(string: "https://meta.example/manifest.json")!,
            types: ["series"],
            catalogs: [],
            resources: [AddonResource(name: "meta", types: ["series"], prefixes: ["tt"])]
        )
        let searchableAddon = Addon(
            manifestId: "org.example.search",
            name: "Search",
            url: URL(string: "https://search.example/manifest.json")!,
            types: ["series"],
            catalogs: [AddonCatalog(id: "top", kind: "series", name: "Top", search: true)],
            resources: [AddonResource(name: "meta", types: ["series"], prefixes: ["tt"])]
        )

        let tmdbRequest = MetaRequest(kind: "series", id: "tmdb:250307", name: "The Pitt", year: "2025")
        let tmdbWithImdb = MetaRequest(
            kind: "series",
            id: "tmdb:250307",
            name: "",
            year: "2025",
            imdbId: "tt31938062"
        )
        let namelessTmdb = MetaRequest(kind: "series", id: "tmdb:250307", name: "   ")

        XCTAssertFalse(AddonClient.canLookupMeta(addons: [metaOnlyAddon], request: tmdbRequest))
        XCTAssertTrue(AddonClient.canLookupMeta(addons: [metaOnlyAddon], request: tmdbWithImdb))
        XCTAssertTrue(AddonClient.canLookupMeta(addons: [searchableAddon], request: tmdbRequest))
        XCTAssertFalse(AddonClient.canLookupMeta(addons: [searchableAddon], request: namelessTmdb))
    }

    @MainActor
    func testAppStoreAndCalendarResolveExternalIdMeta() async throws {
        let paths = LockedBox<[String]>([])
        let client = makeReproClient(paths: paths)
        let addon = try await client.installAddon(from: "https://repro.example/manifest.json")

        let profileURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-external-id-tests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
        let dir = profileURL.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }

        let seedMeta = MediaMeta(
            id: "tmdb:250307",
            kind: "series",
            name: "The Pitt",
            year: "2025"
        )
        let profile = ProfileData(
            addons: [addon],
            history: [
                WatchHistoryEntry(
                    meta: seedMeta,
                    videoId: "tmdb:250307:1:1",
                    positionSeconds: 120,
                    durationSeconds: 1800,
                    watched: false,
                    timesWatched: 0,
                    updatedAt: Date(timeIntervalSince1970: 1_000)
                )
            ],
            libraryMigratedV2: true
        )
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        try encoder.encode(profile).write(to: profileURL, options: .atomic)

        let store = AppStore(profileURL: profileURL, addonClient: client)
        let loaded = try await store.fetchFullMeta(for: seedMeta)
        XCTAssertEqual(loaded.id, "tmdb:250307")
        XCTAssertEqual(loaded.description, "Pitt description")
        XCTAssertEqual(loaded.imdbId, "tt31938062")
        XCTAssertEqual(loaded.videos.first?.id, "tmdb:250307:1:1")

        let calendarReport = await CalendarEngine.fetchLibrarySeriesMetas(
            library: [seedMeta],
            addons: [addon],
            client: client,
            forceRefresh: true
        )
        XCTAssertEqual(calendarReport.attempted, 1)
        XCTAssertEqual(calendarReport.failed, 0)
        XCTAssertEqual(calendarReport.updated.first?.id, "tmdb:250307")
        XCTAssertEqual(calendarReport.updated.first?.videos.first?.id, "tmdb:250307:1:1")
    }
}
