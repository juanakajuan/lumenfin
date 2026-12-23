import Foundation
import XCTest

final class MetaDetailsParsingTests: XCTestCase {
    func testParseRichAddonMetaPopulatesCastTrailersAndDetails() throws {
        let json = """
        {
          "id": "tt1234567",
          "type": "movie",
          "name": "Avengers: Doomsday",
          "releaseInfo": "2026",
          "released": "2026-05-01T00:00:00.000Z",
          "runtime": "152 min",
          "imdbRating": "7.0",
          "certification": "PG-13",
          "status": "Released",
          "country": "US",
          "originalLanguage": "en",
          "genres": ["Science Fiction", "Action", "Adventure"],
          "director": ["Joe Russo", "Anthony Russo"],
          "writer": ["Stephen McFeely", "Michael Waldron", "Chris McKenna"],
          "description": "Beloved heroes from three distinct universes collide.",
          "app_extras": {
            "cast": [
              {
                "name": "Robert Downey Jr.",
                "character": "Victor von Doom",
                "photo": "https://image.tmdb.org/t/p/w300/rdj.jpg"
              },
              {
                "name": "Chris Evans",
                "character": "Steve Rogers",
                "profile_path": "/evans.jpg"
              }
            ]
          },
          "cast": ["Robert Downey Jr.", "Chris Evans", "Chris Hemsworth"],
          "trailers": [
            { "source": "U2Qp5pL3ovA", "type": "Trailer", "name": "Final Trailer" },
            { "source": "_YUzQa_1RCE", "type": "Teaser", "name": "Special Look" }
          ],
          "trailerStreams": [
            { "title": "Avengers: Doomsday", "ytId": "U2Qp5pL3ovA" },
            { "title": "Official Clip", "ytId": "Way9Dexny3w" }
          ]
        }
        """

        let value = try JSONValue.parse(from: Data(json.utf8))
        let client = AddonClient()
        let meta = try XCTUnwrap(client.parseMeta(value, fallbackKind: "movie"))

        XCTAssertEqual(meta.formattedRuntime, "2h 32m")
        XCTAssertEqual(meta.certification, "PG-13")
        XCTAssertEqual(meta.resolvedStatus, "Released")
        XCTAssertEqual(meta.country, "US")
        XCTAssertEqual(meta.formattedOriginalLanguage, "EN")
        XCTAssertEqual(meta.directors, ["Joe Russo", "Anthony Russo"])
        XCTAssertEqual(meta.writers, ["Stephen McFeely", "Michael Waldron", "Chris McKenna"])

        XCTAssertEqual(meta.resolvedCastMembers.count, 3)
        XCTAssertEqual(meta.resolvedCastMembers[0].name, "Robert Downey Jr.")
        XCTAssertEqual(meta.resolvedCastMembers[0].character, "Victor von Doom")
        XCTAssertEqual(meta.resolvedCastMembers[0].photo?.absoluteString, "https://image.tmdb.org/t/p/w300/rdj.jpg")
        XCTAssertEqual(meta.resolvedCastMembers[1].photo?.absoluteString, "https://image.tmdb.org/t/p/w300/evans.jpg")
        XCTAssertEqual(meta.resolvedCastMembers[2].name, "Chris Hemsworth")
        XCTAssertNil(meta.resolvedCastMembers[2].photo)
        XCTAssertEqual(meta.resolvedCastMembers[2].initials, "CH")

        XCTAssertEqual(meta.resolvedTrailers.count, 3)
        XCTAssertEqual(meta.resolvedTrailers[0].title, "Final Trailer")
        XCTAssertEqual(meta.resolvedTrailers[0].type, "Trailer")
        XCTAssertEqual(meta.resolvedTrailers[0].ytId, "U2Qp5pL3ovA")
        XCTAssertEqual(meta.resolvedTrailers[0].thumbnailURLs.first?.absoluteString, "https://img.youtube.com/vi/U2Qp5pL3ovA/maxresdefault.jpg")
        XCTAssertEqual(meta.resolvedTrailers[1].type, "Teaser")
        XCTAssertEqual(meta.resolvedTrailers[1].title, "Special Look")
        XCTAssertEqual(meta.resolvedTrailers[2].title, "Official Clip")
    }

    func testCinemetaDuplicateMovieTitleFallsBackToTrailerType() throws {
        let json = """
        {
          "id": "tt15239678",
          "type": "movie",
          "name": "Dune: Part Two",
          "releaseInfo": "2024",
          "released": "2024-03-01T00:00:00.000Z",
          "runtime": "167 min",
          "trailers": [
            { "source": "U2Qp5pL3ovA", "type": "Trailer" }
          ],
          "trailerStreams": [
            { "title": "Dune: Part Two", "ytId": "U2Qp5pL3ovA" }
          ]
        }
        """

        let value = try JSONValue.parse(from: Data(json.utf8))
        let meta = try XCTUnwrap(AddonClient().parseMeta(value, fallbackKind: "movie"))

        XCTAssertEqual(meta.formattedRuntime, "2h 47m")
        XCTAssertEqual(meta.resolvedStatus, "Released")
        XCTAssertEqual(meta.resolvedTrailers.count, 1)
        XCTAssertEqual(meta.resolvedTrailers[0].title, "Trailer")
    }

    func testRuntimeFormattingEdgeCases() {
        XCTAssertEqual(MediaMeta(id: "1", kind: "movie", name: "A", runtime: "152 min").formattedRuntime, "2h 32m")
        XCTAssertEqual(MediaMeta(id: "2", kind: "movie", name: "B", runtime: "120 min").formattedRuntime, "2h")
        XCTAssertEqual(MediaMeta(id: "3", kind: "series", name: "C", runtime: "57 min").formattedRuntime, "57m")
        XCTAssertEqual(MediaMeta(id: "4", kind: "movie", name: "D", runtime: "2h 10m").formattedRuntime, "2h 10m")
        XCTAssertNil(MediaMeta(id: "5", kind: "movie", name: "E", runtime: "   ").formattedRuntime)
    }

    func testLegacyMediaMetaDecodingRemainsBackwardsCompatible() throws {
        let legacyJSON = """
        {
          "id": "tt0133093",
          "kind": "movie",
          "name": "The Matrix",
          "cast": ["Keanu Reeves", "Laurence Fishburne"],
          "trailer": "https://www.youtube.com/watch?v=vKQi3bBA1y8"
        }
        """

        let decoded = try JSONDecoder().decode(MediaMeta.self, from: Data(legacyJSON.utf8))
        XCTAssertEqual(decoded.resolvedCastMembers.map(\.name), ["Keanu Reeves", "Laurence Fishburne"])
        XCTAssertEqual(decoded.resolvedTrailers.count, 1)
        XCTAssertEqual(decoded.resolvedTrailers[0].ytId, "vKQi3bBA1y8")
    }

    func testParseAppExtrasCertificationFallbackAndTopLevelPrecedence() throws {
        let fallbackJSON = """
        {
          "id": "tt0114388",
          "type": "movie",
          "name": "Sense and Sensibility",
          "app_extras": {
            "certification": "PG"
          }
        }
        """
        let client = AddonClient()
        let fallbackMeta = try XCTUnwrap(
            client.parseMeta(try JSONValue.parse(from: Data(fallbackJSON.utf8)), fallbackKind: "movie")
        )
        XCTAssertEqual(fallbackMeta.certification, "PG")

        let topLevelWinsJSON = """
        {
          "id": "tt0114388",
          "type": "movie",
          "name": "Sense and Sensibility",
          "certification": "PG-13",
          "app_extras": {
            "certification": "PG"
          }
        }
        """
        let topLevelMeta = try XCTUnwrap(
            client.parseMeta(try JSONValue.parse(from: Data(topLevelWinsJSON.utf8)), fallbackKind: "movie")
        )
        XCTAssertEqual(topLevelMeta.certification, "PG-13")
    }
}
