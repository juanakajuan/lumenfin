import Foundation
import XCTest

final class DigitalReleaseNotificationTests: XCTestCase {
    private func makeAddon(
        manifestId: String,
        name: String,
        urlString: String,
        resources: [AddonResource] = [
            AddonResource(name: "stream", types: ["movie", "series"], prefixes: ["tt"]),
        ]
    ) -> Addon {
        Addon(
            manifestId: manifestId,
            name: name,
            url: URL(string: urlString)!,
            types: ["movie", "series"],
            resources: resources
        )
    }

    private func makeMovie(
        id: String,
        name: String,
        kind: String = "movie",
        defaultVideo: String? = nil
    ) -> MediaMeta {
        MediaMeta(
            id: id,
            kind: kind,
            name: name,
            defaultVideo: defaultVideo
        )
    }

    private func makeStream(
        addonName: String = "AIOStreams",
        name: String,
        description: String = "",
        urlString: String = "https://cdn.torbox.app/stream/video.mkv",
        external: Bool = false,
        informational: Bool = false
    ) -> StreamSource {
        let label = description.isEmpty ? name : "\(name)  ·  \(description)"
        return StreamSource(
            addonName: addonName,
            name: name,
            description: description,
            label: label,
            url: URL(string: urlString)!,
            external: external,
            informational: informational
        )
    }

    private func makeHistoryEntry(
        meta: MediaMeta,
        videoId: String,
        watched: Bool
    ) -> WatchHistoryEntry {
        WatchHistoryEntry(
            meta: meta,
            videoId: videoId,
            positionSeconds: watched ? 6400 : 1200,
            durationSeconds: 6400,
            watched: watched,
            timesWatched: watched ? 1 : 0,
            updatedAt: Date()
        )
    }

    func testAddonIsAIOStreamsMatchesNameHostAndPathCaseInsensitively() {
        let byName = makeAddon(
            manifestId: "custom.aio",
            name: "My AIOStreams Instance",
            urlString: "https://streams.example.com/cfg/manifest.json"
        )
        let byHost = makeAddon(
            manifestId: "custom.host",
            name: "Personal Streams",
            urlString: "https://aiostreams.elfhosted.com/abc/manifest.json"
        )
        let byPath = makeAddon(
            manifestId: "custom.path",
            name: "Selfhosted",
            urlString: "https://media.example.com/AIOStreams/v2/manifest.json"
        )
        let unrelated = makeAddon(
            manifestId: "com.torrentio",
            name: "Torrentio",
            urlString: "https://torrentio.strem.fun/manifest.json"
        )

        XCTAssertTrue(byName.isAIOStreams)
        XCTAssertTrue(byHost.isAIOStreams)
        XCTAssertTrue(byPath.isAIOStreams)
        XCTAssertFalse(unrelated.isAIOStreams)
    }

    func testSelectCheckAddonsPrefersAIOStreamsAndFallsBackWhenAbsent() {
        let aioStreams = makeAddon(
            manifestId: "com.viren070.aiostreams",
            name: "AIOStreams",
            urlString: "https://aiostreams.elfhosted.com/cfg/manifest.json"
        )
        let torrentio = makeAddon(
            manifestId: "com.stremio.torrentio",
            name: "Torrentio",
            urlString: "https://torrentio.strem.fun/manifest.json"
        )
        let cinemeta = makeAddon(
            manifestId: "com.linvo.cinemeta",
            name: "Cinemeta",
            urlString: "https://v3-cinemeta.strem.io/manifest.json",
            resources: [AddonResource(name: "meta", types: ["movie", "series"], prefixes: ["tt"])]
        )

        let withAIO = DigitalReleaseNotificationEngine.selectCheckAddons(
            from: [cinemeta, torrentio, aioStreams],
            kind: "movie",
            videoId: "tt1234567"
        )
        XCTAssertEqual(withAIO.map(\.manifestId), ["com.viren070.aiostreams"])

        let withoutAIO = DigitalReleaseNotificationEngine.selectCheckAddons(
            from: [cinemeta, torrentio],
            kind: "movie",
            videoId: "tt1234567"
        )
        XCTAssertEqual(withoutAIO.map(\.manifestId), ["com.stremio.torrentio"])
    }

    func testEvaluateStreamsIgnoresExternalAndInformationalStreams() {
        let movie = makeMovie(id: "tt2026001", name: "Upcoming Sci-Fi")
        let target = DigitalReleaseNotificationEngine.ReleaseTarget(
            key: DigitalReleaseNotificationEngine.libraryKey(kind: "movie", id: "tt2026001"),
            meta: movie,
            videoId: "tt2026001"
        )

        let infoCard = makeStream(
            addonName: "AIOStreams",
            name: "Digital Release Filter",
            description: "Waiting for digital release",
            urlString: "https://aiostreams.elfhosted.com/info",
            external: false,
            informational: true
        )
        let errorCard = makeStream(
            addonName: "AIOStreams",
            name: "AIOStreams Error",
            description: "Filtered by digital release",
            urlString: "https://aiostreams.elfhosted.com/error",
            external: false,
            informational: true
        )
        let externalCard = makeStream(
            addonName: "AIOStreams",
            name: "Open in Browser",
            description: "External link",
            urlString: "https://example.com/watch",
            external: true,
            informational: false
        )

        XCTAssertFalse(infoCard.isPlayableReleaseStream)
        XCTAssertFalse(errorCard.isPlayableReleaseStream)
        XCTAssertFalse(externalCard.isPlayableReleaseStream)

        let result = DigitalReleaseNotificationEngine.evaluateStreams(
            target: target,
            addonBatches: [
                (addonName: "AIOStreams", streams: [infoCard, errorCard, externalCard]),
            ]
        )
        XCTAssertNil(result)
    }

    func testEvaluateStreamsDetectsPlayableTorBoxAIOStreamsAndFormatsNotification() {
        let movie = makeMovie(id: "tt15239678", name: "Dune: Messiah")
        let target = DigitalReleaseNotificationEngine.ReleaseTarget(
            key: DigitalReleaseNotificationEngine.libraryKey(kind: "movie", id: "tt15239678"),
            meta: movie,
            videoId: "tt15239678"
        )

        let statCard = makeStream(
            addonName: "AIOStreams",
            name: "Stats",
            description: "3 results",
            informational: true
        )
        let torbox4K = makeStream(
            addonName: "AIOStreams",
            name: "[TB+] 2160p HDR",
            description: "TorBox · WEB-DL 4K",
            urlString: "https://cdn.torbox.app/d/dune-4k.mkv"
        )
        let torbox1080 = makeStream(
            addonName: "AIOStreams",
            name: "[TB+] 1080p",
            description: "TorBox · WEB-DL",
            urlString: "https://cdn.torbox.app/d/dune-1080.mkv"
        )
        let direct720 = makeStream(
            addonName: "AIOStreams",
            name: "Direct 720p",
            description: "WEB-DL",
            urlString: "https://stream.example.com/dune-720.mp4"
        )

        let availability = DigitalReleaseNotificationEngine.evaluateStreams(
            target: target,
            addonBatches: [
                (addonName: "AIOStreams", streams: [statCard, torbox1080, torbox4K, direct720]),
            ]
        )

        XCTAssertEqual(availability?.key, "movie::tt15239678")
        XCTAssertEqual(availability?.playableCount, 3)
        XCTAssertEqual(availability?.torboxCount, 2)
        XCTAssertEqual(availability?.addonNames, ["AIOStreams"])
        XCTAssertEqual(availability?.bestQuality, "4K")

        guard let availability else {
            XCTFail("Expected release availability")
            return
        }

        XCTAssertEqual(
            DigitalReleaseNotificationEngine.notificationIdentifier(for: availability),
            "lumenfin.release.movie::tt15239678"
        )
        let content = DigitalReleaseNotificationEngine.notificationContent(for: availability)
        XCTAssertEqual(content.title, "Dune: Messiah · Digital Release")
        XCTAssertEqual(content.body, "4K ready via TorBox (AIOStreams) · 3 streams")

        let singleNonTorbox = DigitalReleaseNotificationEngine.ReleaseAvailability(
            key: target.key,
            meta: movie,
            videoId: target.videoId,
            playableCount: 1,
            torboxCount: 0,
            addonNames: ["AIOStreams"],
            bestQuality: nil
        )
        let singleContent = DigitalReleaseNotificationEngine.notificationContent(for: singleNonTorbox)
        XCTAssertEqual(singleContent.title, "Dune: Messiah · Digital Release")
        XCTAssertEqual(singleContent.body, "Ready via AIOStreams · 1 stream")
    }

    func testCollectPendingTargetsFiltersSeriesWatchedNotifiedOnlyKeyAndCapsAtMaxCheckCount() {
        let pendingA = makeMovie(id: "tt100", name: "Beta Movie")
        let pendingB = makeMovie(id: "tt101", name: "alpha movie")
        let watchedById = makeMovie(id: "tt102", name: "Watched By ID")
        let watchedByPrimaryVideo = makeMovie(id: "tt103", name: "Watched By Video", defaultVideo: "vid-103")
        let inProgressMovie = makeMovie(id: "tt104", name: "In Progress Movie")
        let alreadyNotified = makeMovie(id: "tt105", name: "Already Notified")
        let unsubscribed = makeMovie(id: "tt106", name: "Unsubscribed Movie")
        let seriesKind = MediaMeta(id: "tt200", kind: "series", name: "A Series")
        let movieWithEpisodes = MediaMeta(
            id: "tt201",
            kind: "movie",
            name: "Episode Bearing Meta",
            videos: [VideoEpisode(id: "tt201:1:1", title: "Pilot", season: 1, episode: 1)]
        )
        let seriesKindCollision = MediaMeta(id: "tt100", kind: "series", name: "Series Same ID")

        let library = [
            pendingA,
            pendingA,
            pendingB,
            watchedById,
            watchedByPrimaryVideo,
            inProgressMovie,
            alreadyNotified,
            unsubscribed,
            seriesKind,
            movieWithEpisodes,
        ]
        let history = [
            makeHistoryEntry(meta: watchedById, videoId: "other", watched: true),
            makeHistoryEntry(meta: makeMovie(id: "unrelated", name: "Other"), videoId: "vid-103", watched: true),
            makeHistoryEntry(meta: inProgressMovie, videoId: "tt104", watched: false),
            makeHistoryEntry(meta: seriesKindCollision, videoId: "tt100", watched: true),
        ]
        let subscribedKeys: Set<String> = [
            "movie::tt100",
            "movie::tt101",
            "movie::tt102",
            "movie::tt103",
            "movie::tt104",
            "movie::tt105",
            "series::tt200",
            "movie::tt201",
        ]
        let notifiedKeys: Set<String> = ["movie::tt105"]

        let targets = DigitalReleaseNotificationEngine.collectPendingTargets(
            library: library,
            history: history,
            subscribedKeys: subscribedKeys,
            alreadyNotifiedKeys: notifiedKeys
        )
        XCTAssertEqual(targets.map(\.key), ["movie::tt101", "movie::tt100", "movie::tt104"])

        let onlyOne = DigitalReleaseNotificationEngine.collectPendingTargets(
            library: library,
            history: history,
            subscribedKeys: subscribedKeys,
            alreadyNotifiedKeys: notifiedKeys,
            onlyKey: "movie::tt100"
        )
        XCTAssertEqual(onlyOne.map(\.key), ["movie::tt100"])

        var manyMovies: [MediaMeta] = []
        var manySubscribed = Set<String>()
        for index in 1...25 {
            let id = String(format: "tt%04d", index)
            manyMovies.append(makeMovie(id: id, name: String(format: "Movie %02d", index)))
            manySubscribed.insert(DigitalReleaseNotificationEngine.libraryKey(kind: "movie", id: id))
        }
        let capped = DigitalReleaseNotificationEngine.collectPendingTargets(
            library: manyMovies,
            history: [],
            subscribedKeys: manySubscribed,
            alreadyNotifiedKeys: []
        )
        XCTAssertEqual(capped.count, DigitalReleaseNotificationEngine.maxCheckCount)
        XCTAssertEqual(capped.count, 20)
        XCTAssertEqual(capped.first?.key, "movie::tt0001")
    }

    func testProfileDataCodableBackwardCompatibilityAndRoundTrip() throws {
        let legacyJSON = """
        {
          "addons": [],
          "library": [],
          "history": [],
          "episodeNotifications": ["series::tt0903747"],
          "notifiedEpisodes": ["tt0903747:1:1"]
        }
        """

        let decodedLegacy = try JSONDecoder().decode(ProfileData.self, from: Data(legacyJSON.utf8))
        XCTAssertEqual(decodedLegacy.episodeNotifications, ["series::tt0903747"])
        XCTAssertEqual(decodedLegacy.notifiedEpisodes, ["tt0903747:1:1"])
        XCTAssertTrue(decodedLegacy.releaseNotifications.isEmpty)
        XCTAssertTrue(decodedLegacy.notifiedReleases.isEmpty)
        XCTAssertTrue(decodedLegacy.releaseNotificationStates.isEmpty)

        let partialStateJSON = """
        { "kind": "movie", "metaId": "tt7777777" }
        """
        let decodedPartialState = try JSONDecoder().decode(
            ReleaseNotificationState.self,
            from: Data(partialStateJSON.utf8)
        )
        XCTAssertEqual(decodedPartialState.kind, "movie")
        XCTAssertEqual(decodedPartialState.metaId, "tt7777777")
        XCTAssertEqual(decodedPartialState.updatedAtMs, 0)
        XCTAssertFalse(decodedPartialState.removed)

        let states: [String: ReleaseNotificationState] = [
            "movie::tt15239678": ReleaseNotificationState(
                kind: "movie",
                metaId: "tt15239678",
                updatedAtMs: 1_700_000_000_000,
                removed: false
            ),
            "movie::tt9999999": ReleaseNotificationState(
                kind: "movie",
                metaId: "tt9999999",
                updatedAtMs: 1_700_000_005_000,
                removed: true
            ),
        ]
        let populated = ProfileData(
            releaseNotifications: ["movie::tt15239678", "movie::tt1234567"],
            notifiedReleases: ["movie::tt15239678"],
            releaseNotificationStates: states
        )
        let encoded = try JSONEncoder().encode(populated)
        let roundTripped = try JSONDecoder().decode(ProfileData.self, from: encoded)
        XCTAssertEqual(roundTripped.releaseNotifications, populated.releaseNotifications)
        XCTAssertEqual(roundTripped.notifiedReleases, populated.notifiedReleases)
        XCTAssertEqual(roundTripped.releaseNotificationStates, states)
    }

    @MainActor
    func testAppStoreToggleReleaseNotificationsMonotonicTombstonesAndProfileSwitch() async throws {
        let profileURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-release-notif-tests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
        defer { try? FileManager.default.removeItem(at: profileURL.deletingLastPathComponent()) }

        let store = AppStore(profileURL: profileURL)
        let movie = makeMovie(id: "tt3030303", name: "Chronos")
        let key = DigitalReleaseNotificationEngine.libraryKey(kind: "movie", id: "tt3030303")

        let enabled = await store.toggleReleaseNotifications(for: movie, nowMs: 2_000)
        XCTAssertTrue(enabled)
        XCTAssertTrue(store.releaseNotificationsEnabled(for: movie))
        XCTAssertTrue(store.isInWatchLater(movie))
        XCTAssertEqual(
            store.releaseNotificationStates[key],
            ReleaseNotificationState(kind: "movie", metaId: "tt3030303", updatedAtMs: 2_000, removed: false)
        )

        // Clock skew backward: monotonic timestamp must strictly advance to prev + 1.
        let disabled = await store.toggleReleaseNotifications(for: movie, nowMs: 1_500)
        XCTAssertFalse(disabled)
        XCTAssertFalse(store.releaseNotificationsEnabled(for: movie))
        XCTAssertEqual(
            store.releaseNotificationStates[key],
            ReleaseNotificationState(kind: "movie", metaId: "tt3030303", updatedAtMs: 2_001, removed: true)
        )
        // Still in Watch Later so savedMeta is retained until removed from lists too.
        XCTAssertNotNil(store.savedMeta(kind: "movie", id: "tt3030303"))

        // Re-enable with same timestamp advances monotonically again.
        let reEnabled = await store.toggleReleaseNotifications(for: movie, nowMs: 2_001)
        XCTAssertTrue(reEnabled)
        XCTAssertEqual(
            store.releaseNotificationStates[key],
            ReleaseNotificationState(kind: "movie", metaId: "tt3030303", updatedAtMs: 2_002, removed: false)
        )

        // Switching to a second profile isolates releaseNotificationStates, and switching back restores them.
        let guest = try store.createProfile(name: "Guest", color: .amber, copyAddons: false)
        store.switchProfile(to: guest.id)
        XCTAssertTrue(store.releaseNotifications.isEmpty)
        XCTAssertTrue(store.releaseNotificationStates.isEmpty)

        let guestMovie = makeMovie(id: "tt4040404", name: "Guest Film")
        _ = await store.toggleReleaseNotifications(for: guestMovie, nowMs: 3_000)
        XCTAssertEqual(store.releaseNotificationStates["movie::tt4040404"]?.updatedAtMs, 3_000)

        store.switchProfile(to: .main)
        XCTAssertEqual(store.releaseNotificationStates[key]?.updatedAtMs, 2_002)
        XCTAssertNil(store.releaseNotificationStates["movie::tt4040404"])

        store.switchProfile(to: guest.id)
        XCTAssertEqual(store.releaseNotificationStates["movie::tt4040404"]?.updatedAtMs, 3_000)
        XCTAssertNil(store.releaseNotificationStates[key])
    }

    func testAddonClientParseStreamClassifiesInformationalStreamTypes() throws {
        let client = AddonClient()
        let providerURL = URL(string: "https://aiostreams.elfhosted.com/cfg/manifest.json")!

        for streamType in ["statistic", "error", "info", "STATISTIC"] {
            let json = """
            {
              "name": "AIOStreams Status",
              "description": "Filtered by digital release",
              "url": "https://aiostreams.elfhosted.com/status",
              "streamData": { "type": "\(streamType)" }
            }
            """
            let value = try JSONValue.parse(from: Data(json.utf8))
            let parsed = try XCTUnwrap(client.parseStream(value, addonName: "AIOStreams", providerURL: providerURL))
            XCTAssertTrue(parsed.informational, "Expected \(streamType) to be informational")
            XCTAssertFalse(parsed.isPlayableReleaseStream)
        }

        let debridJSON = """
        {
          "name": "[TB+] 4K",
          "description": "TorBox · 2160p WEB-DL",
          "url": "https://cdn.torbox.app/stream/movie.mkv",
          "streamData": { "type": "debrid" }
        }
        """
        let debridValue = try JSONValue.parse(from: Data(debridJSON.utf8))
        let debridStream = try XCTUnwrap(client.parseStream(debridValue, addonName: "AIOStreams", providerURL: providerURL))
        XCTAssertFalse(debridStream.informational)
        XCTAssertFalse(debridStream.external)
        XCTAssertTrue(debridStream.isPlayableReleaseStream)
        XCTAssertTrue(debridStream.isTorBox)

        let plainHTTPJSON = """
        {
          "name": "Direct 1080p",
          "title": "WEB-DL",
          "url": "https://stream.example.com/movie.mp4"
        }
        """
        let plainValue = try JSONValue.parse(from: Data(plainHTTPJSON.utf8))
        let plainStream = try XCTUnwrap(client.parseStream(plainValue, addonName: "Direct", providerURL: providerURL))
        XCTAssertFalse(plainStream.informational)
        XCTAssertTrue(plainStream.isPlayableReleaseStream)

        let externalJSON = """
        {
          "name": "External",
          "externalUrl": "https://example.com/watch"
        }
        """
        let externalValue = try JSONValue.parse(from: Data(externalJSON.utf8))
        let externalStream = try XCTUnwrap(client.parseStream(externalValue, addonName: "External", providerURL: providerURL))
        XCTAssertTrue(externalStream.external)
        XCTAssertFalse(externalStream.informational)
        XCTAssertFalse(externalStream.isPlayableReleaseStream)
    }
}
