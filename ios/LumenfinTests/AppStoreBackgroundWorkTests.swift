import Foundation
import XCTest

@MainActor
final class AppStoreBackgroundWorkTests: XCTestCase {
    private let serverURL = URL(string: "http://127.0.0.1:8787")!

    private func makeStore(
        titleCount: Int = 1,
        watched: Bool = true,
        addonHandler: @escaping StubURLProtocol.Handler = { try .respond(status: 404, data: Data("{}".utf8), to: $0) }
    ) throws -> AppStore {
        let profileURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-background-tests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
        let directory = profileURL.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: directory) }

        let profile = ProfileData(
            addons: [
                Addon(
                    manifestId: "org.test.first",
                    name: "First",
                    url: URL(string: "https://first.example/manifest.json")!,
                    types: ["movie"],
                    catalogs: [],
                    resources: [AddonResource(name: "meta", types: ["movie"], prefixes: ["tt"])]
                )
            ],
            history: (0..<titleCount).map { index in
                WatchHistoryEntry(
                    meta: MediaMeta(id: "tt_title_\(index)", kind: "movie", name: "Title \(index)"),
                    videoId: "tt_title_\(index)",
                    positionSeconds: 300,
                    durationSeconds: 1800,
                    watched: watched,
                    timesWatched: watched ? 1 : 0,
                    updatedAt: Date(timeIntervalSince1970: Double(1_000 + index))
                )
            },
            libraryMigratedV2: true
        )
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        try encoder.encode(profile).write(to: profileURL, options: .atomic)
        let configuration = StubURLProtocol.configuration(handler: addonHandler)
        configuration.timeoutIntervalForRequest = 1
        let client = AddonClient(session: URLSession(configuration: configuration))
        return AppStore(profileURL: profileURL, addonClient: client)
    }

    private func signIn(
        _ store: AppStore,
        cursor: Int64,
        handler: @escaping @Sendable (URLRequest) -> (Int, Data)
    ) {
        store.configureSyncSessionForTesting(
            serverURL: serverURL.absoluteString,
            token: "tok_background",
            cursor: cursor,
            client: LumenfinSyncClient(
                baseURL: serverURL,
                authToken: "tok_background",
                session: StubURLProtocol.jsonSession(handler: handler)
            )
        )
    }

    private func waitUntil(_ condition: @MainActor () -> Bool) async throws {
        for _ in 0..<120 where !condition() {
            try await Task.sleep(for: .milliseconds(25))
        }
        XCTAssertTrue(condition())
    }

    private nonisolated static func endpoint(_ request: URLRequest) -> String {
        "\(request.httpMethod ?? "GET") \(request.url?.path ?? "")"
    }

    func testRejectedSingleProgressPushAppliesTheServerRecord() async throws {
        let store = try makeStore()
        let endpoints = LockedBox<[String]>([])
        signIn(store, cursor: 12) { request in
            endpoints.withLock { $0.append(Self.endpoint(request)) }
            let body = """
            {
              "applied": false,
              "cursor": 13,
              "record": {
                "kind": "movie", "meta_id": "tt_title_0", "video_id": "tt_title_0",
                "title": "Title 0", "poster": null, "position_ms": 900000, "duration_ms": 1800000,
                "watched": false, "times_watched": 0, "updated_at_ms": 99999999999999, "removed": false
              }
            }
            """
            return (200, Data(body.utf8))
        }

        store.removeHistoryEntry(try XCTUnwrap(store.history.first))
        XCTAssertTrue(store.history.isEmpty)
        try await waitUntil { store.lastSyncDate != nil }

        XCTAssertEqual(endpoints.value, ["PUT /v1/sync/progress"])
        XCTAssertEqual(store.history.map(\.positionSeconds), [900])
        XCTAssertNil(store.syncErrorMessage)
        XCTAssertEqual(store.currentSyncCursorForTesting, 12)
    }

    func testBatchPushReportsFailureThenClearsItOnSuccess() async throws {
        let store = try makeStore(titleCount: 2)
        let status = LockedBox(500)
        let progressCounts = LockedBox<[Int]>([])
        signIn(store, cursor: 12) { request in
            let json = try? JSONSerialization.jsonObject(with: request.readBody()) as? [String: Any]
            progressCounts.withLock { $0.append((json?["progress"] as? [Any])?.count ?? 0) }
            return (status.value, Data(#"{"cursor": 13}"#.utf8))
        }

        store.clearHistory()
        try await waitUntil { store.syncErrorMessage != nil }
        XCTAssertNil(store.lastSyncDate)

        status.value = 200
        store.addToList(
            WatchlistConstants.watchLaterId,
            meta: MediaMeta(id: "tt_list", kind: "movie", name: "Listed"),
            nowMs: 1_000
        )
        try await waitUntil { store.lastSyncDate != nil }

        XCTAssertNil(store.syncErrorMessage)
        XCTAssertEqual(progressCounts.value, [2, 0])
        XCTAssertEqual(store.currentSyncCursorForTesting, 12)
    }

    func testListChangePullsFirstWhenCursorIsZero() async throws {
        let store = try makeStore()
        let endpoints = LockedBox<[String]>([])
        signIn(store, cursor: 0) { request in
            endpoints.withLock { $0.append(Self.endpoint(request)) }
            return (200, Data(#"{"cursor": 4}"#.utf8))
        }

        store.addToList(
            WatchlistConstants.watchLaterId,
            meta: MediaMeta(id: "tt_list", kind: "movie", name: "Listed"),
            nowMs: 1_000
        )
        try await waitUntil { endpoints.value.contains("POST /v1/sync/push") }

        XCTAssertEqual(endpoints.value.first, "GET /v1/sync/pull")
    }

    func testPushFinishingAfterProfileSwitchLeavesNewProfileStatusAlone() async throws {
        let store = try makeStore()
        let other = try store.createProfile(name: "Other", color: .ocean, copyAddons: true)
        let started = LockedBox(false)
        let release = DispatchSemaphore(value: 0)
        signIn(store, cursor: 12) { _ in
            started.value = true
            _ = release.wait(timeout: .now() + 5)
            return (500, Data("{}".utf8))
        }

        store.clearHistory()
        try await waitUntil { started.value }
        store.switchProfile(to: other.id)
        release.signal()
        try await Task.sleep(for: .milliseconds(300))

        XCTAssertNil(store.syncErrorMessage)
        XCTAssertNil(store.lastSyncDate)
    }

    func testWatchStatsRetriesFailedLookupAfterInstallingAddon() async throws {
        let paths = LockedBox<[String]>([])
        let store = try makeStore(watched: false) { request in
            let host = request.url?.host ?? ""
            let path = request.url?.path ?? ""
            paths.withLock { $0.append("\(host)\(path)") }
            let body: String? = switch (host, path) {
            case ("second.example", "/manifest.json"):
                """
                {
                  "id": "org.test.second", "version": "1.0.0", "name": "Second", "description": "",
                  "types": ["movie"], "catalogs": [], "idPrefixes": ["tt"], "resources": ["meta"]
                }
                """
            case ("second.example", "/meta/movie/tt_title_0.json"):
                #"{"meta": {"id": "tt_title_0", "type": "movie", "name": "Title 0", "genres": ["Drama"]}}"#
            default:
                nil
            }
            return try .respond(status: body == nil ? 404 : 200, data: Data((body ?? "{}").utf8), to: request)
        }

        await store.hydrateWatchStatsMetadataIfNeeded()
        await store.hydrateWatchStatsMetadataIfNeeded()
        XCTAssertEqual(paths.value, ["first.example/meta/movie/tt_title_0.json"])

        await store.installAddon(from: "https://second.example/manifest.json")
        XCTAssertNil(store.addonErrorMessage)
        await store.hydrateWatchStatsMetadataIfNeeded()

        XCTAssertTrue(paths.value.contains("second.example/meta/movie/tt_title_0.json"))
        XCTAssertEqual(store.history.first?.meta.genres, ["Drama"])
    }

    func testMetadataHydrationRunsAtMostFourLookupsAtOnce() async throws {
        let hydrations: [(AppStore) async -> Void] = [
            { await $0.hydrateWatchedMetadataIfNeeded() },
            { await $0.hydrateWatchStatsMetadataIfNeeded() },
        ]
        for hydrate in hydrations {
            let started = LockedBox(0)
            let store = try makeStore(titleCount: 12) { _ in
                started.withLock { $0 += 1 }
                return .hang
            }
            let hydration = Task { await hydrate(store) }
            try await waitUntil { started.value >= 4 }
            try await Task.sleep(for: .milliseconds(300))
            XCTAssertEqual(started.value, 4)
            hydration.cancel()
            await hydration.value
        }
    }

    func testCancelledHydrationCanRunAgain() async throws {
        let started = LockedBox(0)
        let store = try makeStore { _ in
            started.withLock { $0 += 1 }
            return .hang
        }
        for attempt in 1...2 {
            let hydration = Task { await store.hydrateWatchedMetadataIfNeeded() }
            try await waitUntil { started.value == attempt }
            hydration.cancel()
            await hydration.value
        }
    }

    func testProfileSwitchStopsQueuedLookups() async throws {
        let started = LockedBox(0)
        let store = try makeStore(titleCount: 12) { _ in
            started.withLock { $0 += 1 }
            return .hang
        }
        let other = try store.createProfile(name: "Other", color: .ocean, copyAddons: true)
        let hydration = Task { await store.hydrateWatchedMetadataIfNeeded() }
        try await waitUntil { started.value >= 4 }

        store.switchProfile(to: other.id)
        await hydration.value

        XCTAssertEqual(started.value, 4)
        XCTAssertTrue(store.history.isEmpty)
    }
}
