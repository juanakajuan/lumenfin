import Foundation
import XCTest

private final class MockEnrichmentURLProtocol: URLProtocol, @unchecked Sendable {
    typealias Handler = @Sendable (URLRequest) throws -> (HTTPURLResponse, Data)

    private static let lock = NSLock()
    private nonisolated(unsafe) static var handlersByHost: [String: Handler] = [:]

    static func register(host: String, handler: @escaping Handler) {
        lock.lock()
        handlersByHost[host.lowercased()] = handler
        lock.unlock()
    }

    static func unregister(host: String) {
        lock.lock()
        handlersByHost.removeValue(forKey: host.lowercased())
        lock.unlock()
    }

    override class func canInit(with request: URLRequest) -> Bool {
        true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        let host = request.url?.host?.lowercased() ?? ""
        let handler: Handler? = {
            Self.lock.lock()
            defer { Self.lock.unlock() }
            return Self.handlersByHost[host]
        }()

        guard let handler else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        do {
            let (response, data) = try handler(request)
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}

private final class LockedBox<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var storage: Value

    init(_ value: Value) {
        self.storage = value
    }

    func withLock<R>(_ body: (inout Value) -> R) -> R {
        lock.lock()
        defer { lock.unlock() }
        return body(&storage)
    }
}

final class DetailsEnrichmentTests: XCTestCase {
    private func makeMockSession() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [MockEnrichmentURLProtocol.self]
        return URLSession(configuration: config)
    }

    private static func makeHTTPResponse(url: URL, statusCode: Int) -> HTTPURLResponse {
        HTTPURLResponse(
            url: url,
            statusCode: statusCode,
            httpVersion: "HTTP/1.1",
            headerFields: ["Content-Type": "application/json"]
        )!
    }

    private static func readRequestBody(_ request: URLRequest) -> Data {
        if let body = request.httpBody {
            return body
        }
        guard let stream = request.httpBodyStream else {
            return Data()
        }
        stream.open()
        defer { stream.close() }
        var data = Data()
        var buffer = [UInt8](repeating: 0, count: 4096)
        while stream.hasBytesAvailable {
            let count = stream.read(&buffer, maxLength: buffer.count)
            if count > 0 {
                data.append(buffer, count: count)
            } else {
                break
            }
        }
        return data
    }

    func testResolveImdbIdExtractsValidIdsAndStripsEpisodeSuffix() {
        let directMovie = MediaMeta(id: "tt0137523", kind: "movie", name: "Fight Club")
        XCTAssertEqual(DetailsEnrichmentService.resolveImdbId(for: directMovie), "tt0137523")

        let episodeSuffixed = MediaMeta(id: "tt0903747:2:5", kind: "series", name: "Breaking Bad")
        XCTAssertEqual(DetailsEnrichmentService.resolveImdbId(for: episodeSuffixed), "tt0903747")

        let whitespaceWrapped = MediaMeta(id: "  tt15239678 : 1 : 2 ", kind: "series", name: "Show")
        XCTAssertEqual(DetailsEnrichmentService.resolveImdbId(for: whitespaceWrapped), "tt15239678")

        let defaultVideoFallback = MediaMeta(
            id: "tmdb:550",
            kind: "movie",
            name: "Fight Club",
            defaultVideo: "tt0137523"
        )
        XCTAssertEqual(DetailsEnrichmentService.resolveImdbId(for: defaultVideoFallback), "tt0137523")

        let invalidKitsu = MediaMeta(id: "kitsu:12345", kind: "series", name: "Anime")
        XCTAssertNil(DetailsEnrichmentService.resolveImdbId(for: invalidKitsu))

        let invalidPrefixOnly = MediaMeta(id: "tt", kind: "movie", name: "Empty")
        XCTAssertNil(DetailsEnrichmentService.resolveImdbId(for: invalidPrefixOnly))

        let invalidNonDigits = MediaMeta(id: "tt123abc", kind: "movie", name: "Invalid")
        XCTAssertNil(DetailsEnrichmentService.resolveImdbId(for: invalidNonDigits))

        let leadingColon = MediaMeta(id: ":tt12345", kind: "movie", name: "Leading Colon")
        XCTAssertNil(DetailsEnrichmentService.resolveImdbId(for: leadingColon))
    }

    func testNormalizePersonNameFoldsLatinDiacriticsLigaturesAndPunctuation() {
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("Toshirō Mifune"), "toshiro mifune")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("Toshiro\u{0304} Mifune"), "toshiro mifune")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("Penélope Cruz"), "penelope cruz")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("J.K. Simmons"), "j k simmons")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("J. K. Simmons"), "j k simmons")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("Conan O'Brien"), "conan obrien")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("Conan O’Brien"), "conan obrien")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("Søren Ærø-Straße"), "soren aero strasse")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("Björk Guðmundsdóttir"), "bjork gudmundsdottir")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("François Cœur"), "francois coeur")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("50 Cent"), "50 cent")
        XCTAssertEqual(DetailsEnrichmentService.normalizePersonName("  ---  "), "")
    }

    func testParseImdbPersonPhotoMatchesNmEntriesFoldsDiacriticsAndResizesAmazonURLs() {
        let payload = """
        {
          "d": [
            {
              "id": "tt0372784",
              "l": "Christian Bale",
              "i": { "imageUrl": "https://m.media-amazon.com/images/M/wrong_title._V1_.jpg" }
            },
            {
              "id": "nm0000288",
              "l": "Christian Bale",
              "i": { "imageUrl": "https://m.media-amazon.com/images/M/cbale._V1_.jpg" }
            },
            {
              "id": "nm0001536",
              "l": "Toshirō Mifune",
              "i": { "imageUrl": "https://images-na.ssl-images-amazon.com/images/M/mifune._V1_.jpg" }
            },
            {
              "id": "nm0799777",
              "l": "J.K. Simmons",
              "i": { "imageUrl": "https://m.media-amazon.com/images/M/jks._V1_.jpg" }
            },
            {
              "id": "nm9999999",
              "l": "External Host Actor",
              "i": { "imageUrl": "https://cdn.example.com/actor._V1_.jpg" }
            }
          ]
        }
        """.data(using: .utf8)!

        XCTAssertEqual(
            DetailsEnrichmentService.parseImdbPersonPhoto(from: payload, actorName: "Christian Bale")?.absoluteString,
            "https://m.media-amazon.com/images/M/cbale._V1_UX300_.jpg"
        )
        XCTAssertEqual(
            DetailsEnrichmentService.parseImdbPersonPhoto(from: payload, actorName: "Toshiro Mifune")?.absoluteString,
            "https://images-na.ssl-images-amazon.com/images/M/mifune._V1_UX300_.jpg"
        )
        XCTAssertEqual(
            DetailsEnrichmentService.parseImdbPersonPhoto(from: payload, actorName: "J. K. Simmons")?.absoluteString,
            "https://m.media-amazon.com/images/M/jks._V1_UX300_.jpg"
        )
        XCTAssertEqual(
            DetailsEnrichmentService.parseImdbPersonPhoto(from: payload, actorName: "External Host Actor")?.absoluteString,
            "https://cdn.example.com/actor._V1_.jpg"
        )
        XCTAssertNil(
            DetailsEnrichmentService.parseImdbPersonPhoto(from: payload, actorName: "Unknown Actor")
        )
    }

    func testParseTVMazePersonPhotoMatchesNormalizedNameAndPrefersMedium() {
        let payload = """
        [
          {
            "person": {
              "name": "Penélope Cruz",
              "image": {
                "medium": "https://static.tvmaze.com/penelope-med.jpg",
                "original": "https://static.tvmaze.com/penelope-orig.jpg"
              }
            }
          },
          {
            "person": {
              "name": "Fallback Original",
              "image": {
                "original": "https://static.tvmaze.com/orig-only.jpg"
              }
            }
          }
        ]
        """.data(using: .utf8)!

        XCTAssertEqual(
            DetailsEnrichmentService.parseTVMazePersonPhoto(from: payload, actorName: "Penelope Cruz")?.absoluteString,
            "https://static.tvmaze.com/penelope-med.jpg"
        )
        XCTAssertEqual(
            DetailsEnrichmentService.parseTVMazePersonPhoto(from: payload, actorName: "Fallback Original")?.absoluteString,
            "https://static.tvmaze.com/orig-only.jpg"
        )
        XCTAssertNil(
            DetailsEnrichmentService.parseTVMazePersonPhoto(from: payload, actorName: "Other Name")
        )
    }

    func testParseTVMazeShowExtractsSeasonsCastEpisodesAndMetadata() {
        let payload = """
        {
          "status": "Running",
          "language": "English",
          "network": {
            "country": {
              "code": "US",
              "name": "United States"
            }
          },
          "_embedded": {
            "seasons": [
              {
                "number": 1,
                "image": {
                  "medium": "https://static.tvmaze.com/s1-med.jpg",
                  "original": "https://static.tvmaze.com/s1-orig.jpg"
                }
              },
              {
                "number": 2,
                "image": {
                  "original": "https://static.tvmaze.com/s2-orig.jpg"
                }
              }
            ],
            "cast": [
              {
                "person": {
                  "name": "Michael C. Hall",
                  "image": {
                    "medium": "https://static.tvmaze.com/mch.jpg"
                  }
                },
                "character": {
                  "name": "Dexter Morgan"
                }
              },
              {
                "person": {
                  "name": "michael c. hall"
                },
                "character": {
                  "name": "Duplicate Entry"
                }
              },
              {
                "person": {
                  "name": "Uma Thurman",
                  "image": null
                },
                "character": {
                  "name": "Charley"
                }
              }
            ],
            "episodes": [
              {
                "season": 2,
                "number": 7,
                "runtime": 54,
                "rating": { "average": 9.4 }
              },
              {
                "season": 2,
                "number": 8,
                "runtime": 72,
                "rating": { "average": 9.34 }
              },
              {
                "season": 2,
                "number": 9,
                "runtime": 60,
                "rating": { "average": null }
              }
            ]
          }
        }
        """.data(using: .utf8)!

        let enriched = DetailsEnrichmentService.parseTVMazeShow(from: payload)
        XCTAssertEqual(enriched.status, "Running")
        XCTAssertEqual(enriched.country, "United States")
        XCTAssertEqual(enriched.language, "English")
        XCTAssertEqual(enriched.seasonPosters[1]?.absoluteString, "https://static.tvmaze.com/s1-med.jpg")
        XCTAssertEqual(enriched.seasonPosters[2]?.absoluteString, "https://static.tvmaze.com/s2-orig.jpg")

        XCTAssertEqual(enriched.cast.count, 2)
        XCTAssertEqual(enriched.cast[0].name, "Michael C. Hall")
        XCTAssertEqual(enriched.cast[0].character, "Dexter Morgan")
        XCTAssertEqual(enriched.cast[0].photo?.absoluteString, "https://static.tvmaze.com/mch.jpg")
        XCTAssertEqual(enriched.cast[1].name, "Uma Thurman")
        XCTAssertEqual(enriched.cast[1].character, "Charley")
        XCTAssertNil(enriched.cast[1].photo)

        XCTAssertEqual(enriched.episodeRuntimes[EpisodeKey(season: 2, episode: 7)], "54m")
        XCTAssertEqual(enriched.episodeRatings[EpisodeKey(season: 2, episode: 7)], "9.4")
        XCTAssertEqual(enriched.episodeRuntimes[EpisodeKey(season: 2, episode: 8)], "1h 12m")
        XCTAssertEqual(enriched.episodeRatings[EpisodeKey(season: 2, episode: 8)], "9.3")
        XCTAssertEqual(enriched.episodeRuntimes[EpisodeKey(season: 2, episode: 9)], "1h")
        XCTAssertNil(enriched.episodeRatings[EpisodeKey(season: 2, episode: 9)])
    }

    func testParseTVMazeShowUsesWebChannelCountryFallback() {
        let payload = """
        {
          "status": "Ended",
          "language": "Korean",
          "network": null,
          "webChannel": {
            "country": {
              "code": "KR",
              "name": "South Korea"
            }
          }
        }
        """.data(using: .utf8)!

        let enriched = DetailsEnrichmentService.parseTVMazeShow(from: payload)
        XCTAssertEqual(enriched.status, "Ended")
        XCTAssertEqual(enriched.country, "South Korea")
        XCTAssertEqual(enriched.language, "Korean")
    }

    func testDetailsEnrichmentMergePreservesRolesAndBackfillsPhotos() {
        let mchPhoto = URL(string: "https://static.tvmaze.com/mch.jpg")!
        let umaPhoto = URL(string: "https://m.media-amazon.com/images/M/uma._V1_UX300_.jpg")!
        let balePhoto = URL(string: "https://m.media-amazon.com/images/M/cb._V1_UX300_.jpg")!

        let base = DetailsEnrichment(
            cast: [
                CastMember(name: "Michael C. Hall", character: "Dexter Morgan", photo: mchPhoto),
                CastMember(name: "Uma Thurman", character: "Charley", photo: nil),
            ],
            status: "Running"
        )

        let incoming = DetailsEnrichment(
            cast: [
                CastMember(name: "uma thurman", character: nil, photo: umaPhoto),
                CastMember(name: "Christian Bale", character: nil, photo: balePhoto),
            ],
            status: "Ended",
            country: "United States"
        )

        let merged = base.merged(with: incoming)
        XCTAssertEqual(merged.status, "Running")
        XCTAssertEqual(merged.country, "United States")
        XCTAssertEqual(merged.cast.count, 3)
        XCTAssertEqual(merged.cast[1].name, "Uma Thurman")
        XCTAssertEqual(merged.cast[1].character, "Charley")
        XCTAssertEqual(merged.cast[1].photo, umaPhoto)
        XCTAssertEqual(merged.cast[2].name, "Christian Bale")
        XCTAssertEqual(merged.cast[2].photo, balePhoto)
    }

    func testMergedCastPreservesBillingOrderFillsMissingFieldsAndAppendsExtras() {
        let balePhoto = URL(string: "https://m.media-amazon.com/images/M/cb._V1_UX300_.jpg")!
        let cainePhoto = URL(string: "https://m.media-amazon.com/images/M/mc._V1_UX300_.jpg")!
        let extraPhoto = URL(string: "https://static.tvmaze.com/extra.jpg")!

        let meta = MediaMeta(
            id: "tt0372784",
            kind: "movie",
            name: "Batman Begins",
            castMembers: [
                CastMember(name: "Christian Bale", character: "Bruce Wayne", photo: nil),
                CastMember(name: "Michael Caine", character: nil, photo: nil),
                CastMember(name: "Liam Neeson", character: "Henri Ducard", photo: nil),
            ]
        )

        let enrichment = DetailsEnrichment(
            cast: [
                CastMember(name: "MICHAEL CAINE", character: "Alfred Pennyworth", photo: cainePhoto),
                CastMember(name: "Christian Bale", character: "Ignored Role", photo: balePhoto),
                CastMember(name: "Katie Holmes", character: "Rachel Dawes", photo: extraPhoto),
            ]
        )

        let merged = enrichment.mergedCast(for: meta)
        XCTAssertEqual(
            merged.map(\.name),
            ["Christian Bale", "Michael Caine", "Liam Neeson", "Katie Holmes"]
        )
        XCTAssertEqual(merged[0].character, "Bruce Wayne")
        XCTAssertEqual(merged[0].photo, balePhoto)
        XCTAssertEqual(merged[1].character, "Alfred Pennyworth")
        XCTAssertEqual(merged[1].photo, cainePhoto)
        XCTAssertEqual(merged[2].character, "Henri Ducard")
        XCTAssertNil(merged[2].photo)
        XCTAssertEqual(merged[3].character, "Rachel Dawes")
        XCTAssertEqual(merged[3].photo, extraPhoto)
    }

    func testMissingCastPhotoNamesSkipsPhotographedRequestedAndCapsAt16() {
        let cainePhoto = URL(string: "https://img.example/caine.jpg")!
        let meta = MediaMeta(
            id: "tt0372784",
            kind: "movie",
            name: "Batman Begins",
            cast: ["Christian Bale", "Michael Caine", "Ken Watanabe", "Gary Oldman"],
            castMembers: [
                CastMember(name: "Michael Caine", character: "Alfred", photo: cainePhoto),
            ]
        )
        let enrichment = DetailsEnrichment(
            cast: [
                CastMember(name: "Gary Oldman", character: "Gordon", photo: cainePhoto),
            ]
        )

        let missing = DetailsEnrichmentService.missingCastPhotoNames(
            meta: meta,
            enrichment: enrichment,
            alreadyRequested: ["Ken Watanabe"]
        )
        XCTAssertEqual(missing, ["Christian Bale"])

        let largeCast = (1...25).map { "Actor \($0)" }
        let largeMeta = MediaMeta(id: "tt9999999", kind: "movie", name: "Ensemble", cast: largeCast)
        let capped = DetailsEnrichmentService.missingCastPhotoNames(meta: largeMeta, enrichment: nil)
        XCTAssertEqual(capped.count, 16)
        XCTAssertEqual(capped.first, "Actor 1")
        XCTAssertEqual(capped.last, "Actor 16")
    }

    func testFetchCastPhotosUsesImdbThenTVMazeFallbackAndCachesHitsAndMisses() async {
        let host = "cast-\(UUID().uuidString.lowercased()).test"
        let requestLog = LockedBox<[String]>([])

        MockEnrichmentURLProtocol.register(host: host) { request in
            let url = request.url!
            let pathAndQuery = url.path(percentEncoded: true) + (url.query.map { "?\($0)" } ?? "")
            requestLog.withLock { $0.append(pathAndQuery) }

            if pathAndQuery == "/suggestion/c/christian%20bale.json" {
                let body = """
                {
                  "d": [{
                    "id": "nm0000288",
                    "l": "Christian Bale",
                    "i": { "imageUrl": "https://m.media-amazon.com/images/M/cb._V1_.jpg" }
                  }]
                }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            }
            if pathAndQuery == "/suggestion/m/michael%20caine.json" {
                return (Self.makeHTTPResponse(url: url, statusCode: 404), Data("{}".utf8))
            }
            if pathAndQuery.hasPrefix("/search/people"),
               let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems,
               items.first(where: { $0.name == "q" })?.value == "Michael Caine"
            {
                let body = """
                [{
                  "person": {
                    "name": "Michael Caine",
                    "image": { "medium": "https://static.tvmaze.com/mc.jpg" }
                  }
                }]
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            }
            return (Self.makeHTTPResponse(url: url, statusCode: 404), Data("[]".utf8))
        }
        defer { MockEnrichmentURLProtocol.unregister(host: host) }

        let service = DetailsEnrichmentService(
            session: makeMockSession(),
            imdbSuggestionBaseURL: URL(string: "https://\(host)/suggestion")!,
            tvmazeBaseURL: URL(string: "https://\(host)")!
        )

        let names = ["Christian Bale", "Michael Caine", "Nobody Found"]
        let firstPass = await service.fetchCastPhotos(names: names)
        XCTAssertEqual(firstPass.count, 3)
        XCTAssertEqual(firstPass[0].name, "Christian Bale")
        XCTAssertEqual(firstPass[0].photo?.absoluteString, "https://m.media-amazon.com/images/M/cb._V1_UX300_.jpg")
        XCTAssertEqual(firstPass[1].name, "Michael Caine")
        XCTAssertEqual(firstPass[1].photo?.absoluteString, "https://static.tvmaze.com/mc.jpg")
        XCTAssertEqual(firstPass[2].name, "Nobody Found")
        XCTAssertNil(firstPass[2].photo)

        let countAfterFirst = requestLog.withLock { $0.count }
        XCTAssertEqual(countAfterFirst, 5)

        let secondPass = await service.fetchCastPhotos(names: names)
        XCTAssertEqual(secondPass, firstPass)
        let countAfterSecond = requestLog.withLock { $0.count }
        XCTAssertEqual(countAfterSecond, countAfterFirst)
    }

    func testEnrichSeriesFetchesTVMazeAndMissingCastPhotosWithCaching() async {
        let host = "series-\(UUID().uuidString.lowercased()).test"
        let requestCount = LockedBox<Int>(0)

        MockEnrichmentURLProtocol.register(host: host) { request in
            let url = request.url!
            requestCount.withLock { $0 += 1 }
            let path = url.path(percentEncoded: true)

            if path == "/lookup/shows" {
                let body = """
                { "id": 169 }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            }
            if path == "/shows/169" {
                let body = """
                {
                  "status": "Ended",
                  "language": "English",
                  "network": { "country": { "name": "United States" } },
                  "_embedded": {
                    "seasons": [
                      { "number": 1, "image": { "medium": "https://static.tvmaze.com/bb-s1.jpg" } }
                    ],
                    "cast": [
                      {
                        "person": {
                          "name": "Bryan Cranston",
                          "image": { "medium": "https://static.tvmaze.com/cranston.jpg" }
                        },
                        "character": { "name": "Walter White" }
                      },
                      {
                        "person": { "name": "Aaron Paul", "image": null },
                        "character": { "name": "Jesse Pinkman" }
                      }
                    ],
                    "episodes": [
                      { "season": 1, "number": 1, "runtime": 58, "rating": { "average": 9.1 } }
                    ]
                  }
                }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            }
            if path == "/suggestion/a/aaron%20paul.json" {
                let body = """
                {
                  "d": [{
                    "id": "nm0666739",
                    "l": "Aaron Paul",
                    "i": { "imageUrl": "https://m.media-amazon.com/images/M/apaul._V1_.jpg" }
                  }]
                }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            }
            return (Self.makeHTTPResponse(url: url, statusCode: 404), Data("{}".utf8))
        }
        defer { MockEnrichmentURLProtocol.unregister(host: host) }

        let service = DetailsEnrichmentService(
            session: makeMockSession(),
            imdbSuggestionBaseURL: URL(string: "https://\(host)/suggestion")!,
            tvmazeBaseURL: URL(string: "https://\(host)")!
        )

        let seriesMeta = MediaMeta(
            id: "tt0903747",
            kind: "series",
            name: "Breaking Bad",
            cast: ["Bryan Cranston", "Aaron Paul"]
        )

        let enrichment = await service.enrich(meta: seriesMeta)
        XCTAssertEqual(enrichment.status, "Ended")
        XCTAssertEqual(enrichment.country, "United States")
        XCTAssertEqual(enrichment.language, "English")
        XCTAssertEqual(enrichment.seasonPosters[1]?.absoluteString, "https://static.tvmaze.com/bb-s1.jpg")
        XCTAssertEqual(enrichment.episodeRuntimes[EpisodeKey(season: 1, episode: 1)], "58m")
        XCTAssertEqual(enrichment.episodeRatings[EpisodeKey(season: 1, episode: 1)], "9.1")

        let merged = enrichment.mergedCast(for: seriesMeta)
        XCTAssertEqual(merged.count, 2)
        XCTAssertEqual(merged[0].name, "Bryan Cranston")
        XCTAssertEqual(merged[0].character, "Walter White")
        XCTAssertEqual(merged[0].photo?.absoluteString, "https://static.tvmaze.com/cranston.jpg")
        XCTAssertEqual(merged[1].name, "Aaron Paul")
        XCTAssertEqual(merged[1].character, "Jesse Pinkman")
        XCTAssertEqual(merged[1].photo?.absoluteString, "https://m.media-amazon.com/images/M/apaul._V1_UX300_.jpg")

        let requestsAfterFirst = requestCount.withLock { $0 }
        XCTAssertEqual(requestsAfterFirst, 3)

        let cachedEnrichment = await service.enrich(meta: seriesMeta)
        XCTAssertEqual(cachedEnrichment, enrichment)
        XCTAssertEqual(requestCount.withLock { $0 }, requestsAfterFirst)
    }

    func testCertificationQueryFromMetaParsesMovieSeriesRangesAndRejectsBlank() {
        let blank = MediaMeta(id: "tt1", kind: "movie", name: "   ")
        XCTAssertNil(CertificationQuery.from(meta: blank))

        let movie = MediaMeta(
            id: "tmdb:550",
            kind: "movie",
            name: " Fight Club ",
            year: "1999",
            defaultVideo: "tt0137523"
        )
        XCTAssertEqual(
            CertificationQuery.from(meta: movie),
            CertificationQuery(
                title: "Fight Club",
                isSeries: false,
                imdbId: "tt0137523",
                releaseYear: 1999
            )
        )

        let series = MediaMeta(
            id: "tt0903747",
            kind: "series",
            name: "Breaking Bad",
            year: "2008–2013"
        )
        XCTAssertEqual(
            CertificationQuery.from(meta: series),
            CertificationQuery(
                title: "Breaking Bad",
                isSeries: true,
                imdbId: "tt0903747",
                releaseYear: 2008
            )
        )

        let seriesFromVideos = MediaMeta(
            id: "tt1234567",
            kind: "anime",
            name: "Mini Show",
            year: "2024-",
            videos: [
                VideoEpisode(id: "tt1234567:1:1", title: "Ep 1", season: 1, episode: 1)
            ]
        )
        XCTAssertEqual(
            CertificationQuery.from(meta: seriesFromVideos),
            CertificationQuery(
                title: "Mini Show",
                isSeries: true,
                imdbId: "tt1234567",
                releaseYear: 2024
            )
        )

        XCTAssertEqual(DetailsEnrichmentService.parseReleaseYear("1879-2020"), 2020)
        XCTAssertNil(DetailsEnrichmentService.parseReleaseYear("12345"))
    }

    func testParseJustWatchCertificationHandlesExactImdbEmptyCertObjectTypeAndFallback() {
        let remakesPayload = """
        {
          "data": {
            "popularTitles": {
              "edges": [
                {
                  "node": {
                    "objectType": "SHOW",
                    "content": {
                      "title": "Sense and Sensibility",
                      "originalReleaseYear": 2008,
                      "ageCertification": "TV-PG",
                      "externalIds": { "imdbId": "tt0847150" }
                    }
                  }
                },
                {
                  "node": {
                    "objectType": "MOVIE",
                    "content": {
                      "title": "Sense and Sensibility",
                      "originalReleaseYear": 1995,
                      "ageCertification": "PG-13",
                      "externalIds": { "imdbId": "tt0114388" }
                    }
                  }
                },
                {
                  "node": {
                    "objectType": "MOVIE",
                    "content": {
                      "title": "Sense and Sensibility",
                      "originalReleaseYear": 2026,
                      "ageCertification": "PG",
                      "externalIds": { "imdbId": "tt2800001" }
                    }
                  }
                }
              ]
            }
          }
        }
        """.data(using: .utf8)!

        let query2026 = CertificationQuery(
            title: "Sense and Sensibility",
            isSeries: false,
            imdbId: "tt2800001",
            releaseYear: 2026
        )
        XCTAssertEqual(
            DetailsEnrichmentService.parseJustWatchCertification(from: remakesPayload, query: query2026),
            "PG"
        )

        let showQueryAsMovie = CertificationQuery(
            title: "Sense and Sensibility",
            isSeries: false,
            imdbId: "tt0847150",
            releaseYear: 2008
        )
        XCTAssertNil(
            DetailsEnrichmentService.parseJustWatchCertification(from: remakesPayload, query: showQueryAsMovie)
        )

        let emptyExactPayload = """
        {
          "data": {
            "popularTitles": {
              "edges": [
                {
                  "node": {
                    "objectType": "MOVIE",
                    "content": {
                      "title": "Sense and Sensibility",
                      "originalReleaseYear": 2026,
                      "ageCertification": "",
                      "externalIds": { "imdbId": "tt2800001" }
                    }
                  }
                },
                {
                  "node": {
                    "objectType": "MOVIE",
                    "content": {
                      "title": "Sense and Sensibility",
                      "originalReleaseYear": 2026,
                      "ageCertification": "R",
                      "externalIds": { "imdbId": null }
                    }
                  }
                }
              ]
            }
          }
        }
        """.data(using: .utf8)!

        XCTAssertEqual(
            DetailsEnrichmentService.matchJustWatchCertification(from: emptyExactPayload, query: query2026),
            .matched(nil)
        )
        XCTAssertNil(
            DetailsEnrichmentService.parseJustWatchCertification(from: emptyExactPayload, query: query2026)
        )

        let noImdbQuery = CertificationQuery(
            title: "Sense and Sensibility",
            isSeries: false,
            imdbId: nil,
            releaseYear: 2025
        )
        XCTAssertEqual(
            DetailsEnrichmentService.parseJustWatchCertification(from: remakesPayload, query: noImdbQuery),
            "PG"
        )

        let mismatchedImdbQuery = CertificationQuery(
            title: "Sense and Sensibility",
            isSeries: false,
            imdbId: "tt9999999",
            releaseYear: 2026
        )
        XCTAssertNil(
            DetailsEnrichmentService.parseJustWatchCertification(from: remakesPayload, query: mismatchedImdbQuery)
        )
    }

    func testFetchCertificationHandlesDirectHitRetryWithoutYearAndSkipsCachingErrors() async {
        let host = "justwatch-\(UUID().uuidString.lowercased()).test"
        let callIndex = LockedBox<Int>(0)
        let observedHasYear = LockedBox<[Bool]>([])

        MockEnrichmentURLProtocol.register(host: host) { request in
            let url = request.url!
            let bodyData = Self.readRequestBody(request)
            let bodyJSON = try? JSONValue.parse(from: bodyData)
            let hasYear = bodyJSON?["variables"]?["filter"]?["releaseYear"] != nil
            let idx = callIndex.withLock { current -> Int in
                let next = current
                current += 1
                return next
            }
            observedHasYear.withLock { $0.append(hasYear) }

            switch idx {
            case 0:
                let body = """
                {
                  "data": {
                    "popularTitles": {
                      "edges": [{
                        "node": {
                          "objectType": "MOVIE",
                          "content": {
                            "title": "Dune",
                            "originalReleaseYear": 2021,
                            "ageCertification": "PG-13",
                            "externalIds": { "imdbId": "tt1160419" }
                          }
                        }
                      }]
                    }
                  }
                }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            case 1:
                let body = """
                { "data": { "popularTitles": { "edges": [] } } }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            case 2:
                let body = """
                {
                  "data": {
                    "popularTitles": {
                      "edges": [{
                        "node": {
                          "objectType": "MOVIE",
                          "content": {
                            "title": "Festival Film",
                            "originalReleaseYear": 2022,
                            "ageCertification": "R",
                            "externalIds": { "imdbId": "tt7777777" }
                          }
                        }
                      }]
                    }
                  }
                }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            case 3:
                return (Self.makeHTTPResponse(url: url, statusCode: 500), Data("{}".utf8))
            case 4:
                let body = """
                { "data": { "popularTitles": { "edges": null } }, "errors": [{ "message": "rate limited" }] }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            default:
                let body = """
                {
                  "data": {
                    "popularTitles": {
                      "edges": [{
                        "node": {
                          "objectType": "MOVIE",
                          "content": {
                            "title": "Recovered Film",
                            "originalReleaseYear": 2024,
                            "ageCertification": "PG",
                            "externalIds": { "imdbId": "tt8888888" }
                          }
                        }
                      }]
                    }
                  }
                }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            }
        }
        defer { MockEnrichmentURLProtocol.unregister(host: host) }

        let service = DetailsEnrichmentService(
            session: makeMockSession(),
            imdbSuggestionBaseURL: URL(string: "https://\(host)/suggestion")!,
            tvmazeBaseURL: URL(string: "https://\(host)")!,
            justWatchGraphQLURL: URL(string: "https://\(host)/graphql")!
        )

        let directQuery = CertificationQuery(
            title: "Dune",
            isSeries: false,
            imdbId: "tt1160419",
            releaseYear: 2021
        )
        let firstDirect = await service.fetchCertification(for: directQuery)
        XCTAssertEqual(firstDirect, "PG-13")
        let cachedDirect = await service.fetchCertification(for: directQuery)
        XCTAssertEqual(cachedDirect, "PG-13")

        let retryQuery = CertificationQuery(
            title: "Festival Film",
            isSeries: false,
            imdbId: "tt7777777",
            releaseYear: 2025
        )
        let retried = await service.fetchCertification(for: retryQuery)
        XCTAssertEqual(retried, "R")

        let transientQuery = CertificationQuery(
            title: "Recovered Film",
            isSeries: false,
            imdbId: "tt8888888",
            releaseYear: nil
        )
        let afterHttp500 = await service.fetchCertification(for: transientQuery)
        XCTAssertNil(afterHttp500)
        let afterGraphQLError = await service.fetchCertification(for: transientQuery)
        XCTAssertNil(afterGraphQLError)
        let recovered = await service.fetchCertification(for: transientQuery)
        XCTAssertEqual(recovered, "PG")
        let cachedRecovered = await service.fetchCertification(for: transientQuery)
        XCTAssertEqual(cachedRecovered, "PG")

        XCTAssertEqual(callIndex.withLock { $0 }, 6)
        XCTAssertEqual(observedHasYear.withLock { $0 }, [true, true, false, false, false, false])
    }

    func testEnrichMovieFetchesCertificationWhenMissingAndSkipsWhenExplicit() async {
        let host = "movie-cert-\(UUID().uuidString.lowercased()).test"
        let graphqlRequests = LockedBox<Int>(0)

        MockEnrichmentURLProtocol.register(host: host) { request in
            let url = request.url!
            if url.path(percentEncoded: true) == "/graphql" {
                graphqlRequests.withLock { $0 += 1 }
                let body = """
                {
                  "data": {
                    "popularTitles": {
                      "edges": [{
                        "node": {
                          "objectType": "MOVIE",
                          "content": {
                            "title": "Sense and Sensibility",
                            "originalReleaseYear": 2026,
                            "ageCertification": "PG",
                            "externalIds": { "imdbId": "tt13609648" }
                          }
                        }
                      }]
                    }
                  }
                }
                """.data(using: .utf8)!
                return (Self.makeHTTPResponse(url: url, statusCode: 200), body)
            }
            return (Self.makeHTTPResponse(url: url, statusCode: 404), Data("{}".utf8))
        }
        defer { MockEnrichmentURLProtocol.unregister(host: host) }

        let service = DetailsEnrichmentService(
            session: makeMockSession(),
            imdbSuggestionBaseURL: URL(string: "https://\(host)/suggestion")!,
            tvmazeBaseURL: URL(string: "https://\(host)")!,
            justWatchGraphQLURL: URL(string: "https://\(host)/graphql")!
        )

        let explicitMovie = MediaMeta(
            id: "tt13609648",
            kind: "movie",
            name: "Sense and Sensibility",
            year: "2026",
            certification: "PG-13"
        )
        let skipped = await service.enrich(meta: explicitMovie)
        XCTAssertNil(skipped.certification)
        XCTAssertEqual(graphqlRequests.withLock { $0 }, 0)

        let uncertifiedMovie = MediaMeta(
            id: "tt13609648",
            kind: "movie",
            name: "Sense and Sensibility",
            year: "2026"
        )
        let enriched = await service.enrich(meta: uncertifiedMovie)
        XCTAssertFalse(enriched.isEmpty)
        XCTAssertEqual(enriched.certification, "PG")
        XCTAssertEqual(enriched.resolvedCertification(for: uncertifiedMovie), "PG")
        XCTAssertEqual(graphqlRequests.withLock { $0 }, 1)

        let secondPass = await service.enrich(meta: uncertifiedMovie)
        XCTAssertEqual(secondPass.certification, "PG")
        XCTAssertEqual(graphqlRequests.withLock { $0 }, 1)
    }

    func testDetailsEnrichmentMergeAndResolvedCertificationPrecedence() {
        var target = DetailsEnrichment.empty
        XCTAssertTrue(target.isEmpty)

        target.merge(DetailsEnrichment(certification: "PG"))
        XCTAssertFalse(target.isEmpty)
        XCTAssertEqual(target.certification, "PG")

        target.merge(DetailsEnrichment(certification: "R"))
        XCTAssertEqual(target.certification, "PG")

        let noCertMeta = MediaMeta(id: "tt2800001", kind: "movie", name: "Sense and Sensibility")
        let paddedEnrichment = DetailsEnrichment(certification: " PG ")
        XCTAssertNil(DetailsEnrichment.empty.resolvedCertification(for: noCertMeta))
        XCTAssertEqual(paddedEnrichment.resolvedCertification(for: noCertMeta), "PG")

        let blankCertMeta = MediaMeta(
            id: "tt2800001",
            kind: "movie",
            name: "Sense and Sensibility",
            certification: "   "
        )
        XCTAssertEqual(paddedEnrichment.resolvedCertification(for: blankCertMeta), "PG")
        XCTAssertNil(DetailsEnrichment(certification: "  ").resolvedCertification(for: blankCertMeta))

        let explicitCertMeta = MediaMeta(
            id: "tt2800001",
            kind: "movie",
            name: "Sense and Sensibility",
            certification: " PG-13 "
        )
        XCTAssertEqual(paddedEnrichment.resolvedCertification(for: explicitCertMeta), "PG-13")
    }
}
