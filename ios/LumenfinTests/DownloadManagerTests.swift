import Foundation
import XCTest

private final class MockDownloadRegistry: @unchecked Sendable {
    enum StubBehavior: Sendable {
        case respond(statusCode: Int, data: Data)
        case fail(Error)
        case hang
    }

    private let lock = NSLock()
    private var handlers: [String: @Sendable (URLRequest) -> StubBehavior] = [:]
    private var recordedHeaders: [String: [String: String]] = [:]

    func register(
        url: URL,
        handler: @escaping @Sendable (URLRequest) -> StubBehavior
    ) {
        lock.lock()
        handlers[url.absoluteString] = handler
        lock.unlock()
    }

    func unregister(url: URL) {
        lock.lock()
        handlers.removeValue(forKey: url.absoluteString)
        recordedHeaders.removeValue(forKey: url.absoluteString)
        lock.unlock()
    }

    func hasHandler(for url: URL) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return handlers[url.absoluteString] != nil
    }

    func recordAndResolve(request: URLRequest, url: URL) -> (@Sendable (URLRequest) -> StubBehavior)? {
        lock.lock()
        defer { lock.unlock() }
        recordedHeaders[url.absoluteString] = request.allHTTPHeaderFields ?? [:]
        return handlers[url.absoluteString]
    }

    func headers(for url: URL) -> [String: String]? {
        lock.lock()
        defer { lock.unlock() }
        return recordedHeaders[url.absoluteString]
    }
}

private final class MockDownloadURLProtocol: URLProtocol, @unchecked Sendable {
    static let registry = MockDownloadRegistry()

    override class func canInit(with request: URLRequest) -> Bool {
        guard let url = request.url else {
            return false
        }
        return registry.hasHandler(for: url)
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        guard let url = request.url else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL))
            return
        }
        guard let handler = Self.registry.recordAndResolve(request: request, url: url) else {
            client?.urlProtocol(self, didFailWithError: URLError(.resourceUnavailable))
            return
        }

        switch handler(request) {
        case .respond(let statusCode, let data):
            let response = HTTPURLResponse(
                url: url,
                statusCode: statusCode,
                httpVersion: "HTTP/1.1",
                headerFields: ["Content-Length": "\(data.count)"]
            )!
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        case .fail(let error):
            client?.urlProtocol(self, didFailWithError: error)
        case .hang:
            break
        }
    }

    override func stopLoading() {}
}

final class DownloadManagerTests: XCTestCase {
    private func makeTempRoot() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-download-tests-\(UUID().uuidString)", isDirectory: true)
    }

    private func makeTempDirectories() -> (root: URL, downloadsDir: URL, persistenceURL: URL) {
        let root = makeTempRoot()
        let downloadsDir = root.appendingPathComponent("Downloads", isDirectory: true)
        let persistenceURL = root.appendingPathComponent("downloads.json", isDirectory: false)
        return (root, downloadsDir, persistenceURL)
    }

    private func makeStubSessionConfiguration() -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [MockDownloadURLProtocol.self]
        return config
    }

    private func makeSampleMovie() -> MediaMeta {
        MediaMeta(
            id: "tt0133093",
            kind: "movie",
            name: "The Matrix",
            poster: URL(string: "https://images.example.com/matrix.jpg")
        )
    }

    private func makeSampleSeries() -> (MediaMeta, VideoEpisode) {
        let ep = VideoEpisode(
            id: "tt0903747:1:1",
            title: "Pilot",
            season: 1,
            episode: 1,
            thumbnail: URL(string: "https://images.example.com/bb-s01e01.jpg")
        )
        let series = MediaMeta(
            id: "tt0903747",
            kind: "series",
            name: "Breaking Bad",
            poster: URL(string: "https://images.example.com/bb.jpg"),
            videos: [ep]
        )
        return (series, ep)
    }

    func testFilenameSanitizationExtensionAndLengthCap() {
        let movieURL = URL(string: "https://cdn.example.com/path/video.mkv?token=abc")!
        let sanitized = DownloadFilenameSanitizer.sanitizedFilename(
            title: "Movie: Part 1 / Director's Cut? <HD>",
            sourceURL: movieURL,
            kind: .video,
            id: "A1B2C3D4-5678-90EF"
        )
        XCTAssertEqual(sanitized, "Movie Part 1 Director's Cut HD-a1b2c3d4.mkv")
        XCTAssertFalse(sanitized.contains("/"))
        XCTAssertFalse(sanitized.contains("\\"))

        let fallback = DownloadFilenameSanitizer.sanitizedFilename(
            title: "   ///...   ",
            sourceURL: URL(string: "https://cdn.example.com/stream")!,
            kind: .video,
            id: "12345678-aaaa"
        )
        XCTAssertEqual(fallback, "lumenfin-media-12345678.mp4")

        let subVtt = DownloadFilenameSanitizer.sanitizedFilename(
            title: "English",
            sourceURL: URL(string: "https://subs.example.com/en.vtt")!,
            kind: .subtitle,
            id: "deadbeef-0000"
        )
        XCTAssertEqual(subVtt, "English-deadbeef.vtt")

        let subDefault = DownloadFilenameSanitizer.sanitizedFilename(
            title: "Spanish",
            sourceURL: URL(string: "https://subs.example.com/download?id=9")!,
            kind: .subtitle,
            id: "cafebabe-0000"
        )
        XCTAssertEqual(subDefault, "Spanish-cafebabe.srt")

        let longTitle = String(repeating: "A", count: 140)
        let capped = DownloadFilenameSanitizer.sanitizedFilename(
            title: longTitle,
            sourceURL: URL(string: "https://cdn.example.com/clip.mp4")!,
            kind: .video,
            id: "99887766-5544"
        )
        XCTAssertEqual(capped, "\(String(repeating: "A", count: 80))-99887766.mp4")

        let firstId = DownloadFilenameSanitizer.sanitizedFilename(
            title: "Same Title",
            sourceURL: movieURL,
            kind: .video,
            id: "11111111-0000"
        )
        let secondId = DownloadFilenameSanitizer.sanitizedFilename(
            title: "Same Title",
            sourceURL: movieURL,
            kind: .video,
            id: "22222222-0000"
        )
        XCTAssertNotEqual(firstId, secondId)
    }

    func testFilterAndSearchMatching() {
        let activeVideo = DownloadItem(
            id: "1",
            kind: .video,
            title: "Breaking Bad · S01E01 · Pilot",
            metaId: "tt0903747",
            metaKind: "series",
            videoId: "tt0903747:1:1",
            season: 1,
            episode: 1,
            sourceURL: URL(string: "https://example.com/bb.mkv")!,
            relativeFileName: "Breaking Bad-11111111.mkv",
            status: .inProgress
        )
        let completedSubtitle = DownloadItem(
            id: "2",
            kind: .subtitle,
            title: "The Matrix (en)",
            metaId: "tt0133093",
            metaKind: "movie",
            videoId: "tt0133093",
            sourceURL: URL(string: "https://example.com/matrix.vtt")!,
            relativeFileName: "The Matrix en-22222222.vtt",
            status: .completed
        )
        let failedVideo = DownloadItem(
            id: "3",
            kind: .video,
            title: "Interstellar",
            sourceURL: URL(string: "https://example.com/interstellar.mp4")!,
            relativeFileName: "Interstellar-33333333.mp4",
            status: .failed("Network lost")
        )

        XCTAssertTrue(DownloadFilter.all.matches(activeVideo))
        XCTAssertTrue(DownloadFilter.all.matches(completedSubtitle))
        XCTAssertTrue(DownloadFilter.all.matches(failedVideo))

        XCTAssertTrue(DownloadFilter.inProgress.matches(activeVideo))
        XCTAssertFalse(DownloadFilter.inProgress.matches(completedSubtitle))
        XCTAssertFalse(DownloadFilter.inProgress.matches(failedVideo))

        XCTAssertFalse(DownloadFilter.completed.matches(activeVideo))
        XCTAssertTrue(DownloadFilter.completed.matches(completedSubtitle))
        XCTAssertFalse(DownloadFilter.completed.matches(failedVideo))

        XCTAssertTrue(activeVideo.matchesQuery(""))
        XCTAssertTrue(activeVideo.matchesQuery("  "))
        XCTAssertTrue(activeVideo.matchesQuery("breaking"))
        XCTAssertTrue(activeVideo.matchesQuery("s01e01"))
        XCTAssertTrue(activeVideo.matchesQuery("video"))
        XCTAssertTrue(activeVideo.matchesQuery(".mkv"))
        XCTAssertFalse(activeVideo.matchesQuery("interstellar"))

        XCTAssertTrue(completedSubtitle.matchesQuery("subtitle"))
        XCTAssertTrue(completedSubtitle.matchesQuery("matrix"))
        XCTAssertFalse(completedSubtitle.matchesQuery("video"))

        XCTAssertEqual(failedVideo.status.failureMessage, "Network lost")
        XCTAssertTrue(failedVideo.status.isFailed)
        XCTAssertFalse(failedVideo.status.isCancelled)
        XCTAssertNil(activeVideo.status.failureMessage)
    }

    func testProgressFractionAndFormattedSizeSummary() {
        let unknownTotal = DownloadItem(
            id: "1",
            kind: .video,
            title: "Stream",
            sourceURL: URL(string: "https://example.com/1.mp4")!,
            relativeFileName: "Stream-1.mp4",
            bytesDownloaded: 512,
            totalBytes: nil,
            status: .inProgress
        )
        XCTAssertNil(unknownTotal.progressFraction)
        XCTAssertEqual(unknownTotal.formattedSizeSummary, "512 B")

        let zeroTotal = DownloadItem(
            id: "2",
            kind: .video,
            title: "Zero",
            sourceURL: URL(string: "https://example.com/2.mp4")!,
            relativeFileName: "Zero-2.mp4",
            bytesDownloaded: 100,
            totalBytes: 0,
            status: .inProgress
        )
        XCTAssertNil(zeroTotal.progressFraction)

        let partial = DownloadItem(
            id: "3",
            kind: .video,
            title: "Movie",
            sourceURL: URL(string: "https://example.com/3.mp4")!,
            relativeFileName: "Movie-3.mp4",
            bytesDownloaded: 420 * 1024 * 1024,
            totalBytes: Int64(1.2 * 1024 * 1024 * 1024),
            status: .inProgress
        )
        XCTAssertNotNil(partial.progressFraction)
        XCTAssertEqual(partial.progressFraction ?? 0, 0.341796875, accuracy: 0.001)
        XCTAssertEqual(partial.formattedSizeSummary, "420 MB / 1.20 GB")

        let clamped = DownloadItem(
            id: "4",
            kind: .video,
            title: "Over",
            sourceURL: URL(string: "https://example.com/4.mp4")!,
            relativeFileName: "Over-4.mp4",
            bytesDownloaded: 500,
            totalBytes: 250,
            status: .inProgress
        )
        XCTAssertEqual(clamped.progressFraction ?? -1, 1.0, accuracy: 0.0001)

        let completed = DownloadItem(
            id: "5",
            kind: .video,
            title: "Done",
            sourceURL: URL(string: "https://example.com/5.mp4")!,
            relativeFileName: "Done-5.mp4",
            bytesDownloaded: Int64(1.5 * 1024 * 1024 * 1024),
            totalBytes: Int64(1.5 * 1024 * 1024 * 1024),
            status: .completed
        )
        XCTAssertEqual(completed.formattedSizeSummary, "1.50 GB")
    }

    func testCodableRoundTripAndMediaConversion() throws {
        let original = DownloadItem(
            id: "item-42",
            kind: .video,
            title: "Breaking Bad · S01E01 · Pilot",
            metaId: "tt0903747",
            metaKind: "series",
            videoId: "tt0903747:1:1",
            season: 1,
            episode: 1,
            posterURL: URL(string: "https://images.example.com/bb.jpg"),
            sourceURL: URL(string: "https://cdn.example.com/bb.mkv")!,
            headers: ["Authorization": "Bearer secret", "Referer": "https://example.com"],
            relativeFileName: "Breaking Bad-item42.mkv",
            bytesDownloaded: 1024 * 1024,
            totalBytes: 4 * 1024 * 1024,
            status: .failed("Timeout"),
            createdAtMs: 1_700_000_000_000
        )

        let encoded = try JSONEncoder().encode(original)
        let decoded = try JSONDecoder().decode(DownloadItem.self, from: encoded)
        XCTAssertEqual(decoded, original)

        let meta = decoded.asMediaMeta()
        XCTAssertEqual(meta.id, "tt0903747")
        XCTAssertEqual(meta.kind, "series")
        XCTAssertEqual(meta.name, original.title)
        XCTAssertEqual(meta.poster, original.posterURL)
        XCTAssertEqual(meta.defaultVideo, "tt0903747:1:1")
        XCTAssertTrue(meta.isSeries)

        let episode = decoded.asEpisode()
        XCTAssertEqual(episode?.id, "tt0903747:1:1")
        XCTAssertEqual(episode?.season, 1)
        XCTAssertEqual(episode?.episode, 1)

        let movieItem = DownloadItem(
            id: "movie-1",
            kind: .video,
            title: "The Matrix",
            metaId: "tt0133093",
            metaKind: "movie",
            videoId: "tt0133093",
            sourceURL: URL(string: "https://cdn.example.com/matrix.mp4")!,
            relativeFileName: "The Matrix-movie1.mp4",
            status: .completed
        )
        XCTAssertNil(movieItem.asEpisode())
        XCTAssertFalse(movieItem.asMediaMeta().isSeries)
    }

    @MainActor
    func testRelativePathResolutionAcrossContainerChangeAndLocalStreamSource() throws {
        let containerA = makeTempRoot()
        let containerB = makeTempRoot()
        defer {
            try? FileManager.default.removeItem(at: containerA)
            try? FileManager.default.removeItem(at: containerB)
        }

        let dirA = containerA.appendingPathComponent("Downloads", isDirectory: true)
        let dirB = containerB.appendingPathComponent("Downloads", isDirectory: true)
        let persistenceURL = containerA.appendingPathComponent("downloads.json", isDirectory: false)
        try FileManager.default.createDirectory(at: dirA, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: dirB, withIntermediateDirectories: true)

        let payload = Data(repeating: 0x5A, count: 4096)
        let relativeName = "The Matrix-a1b2c3d4.mp4"
        try payload.write(to: dirA.appendingPathComponent(relativeName))
        try payload.write(to: dirB.appendingPathComponent(relativeName))

        let item = DownloadItem(
            id: "a1b2c3d4",
            kind: .video,
            title: "The Matrix",
            metaId: "tt0133093",
            metaKind: "movie",
            videoId: "tt0133093",
            sourceURL: URL(string: "https://cdn.example.com/matrix.mp4")!,
            relativeFileName: relativeName,
            bytesDownloaded: Int64(payload.count),
            totalBytes: Int64(payload.count),
            status: .completed
        )
        try JSONEncoder().encode([item]).write(to: persistenceURL, options: .atomic)

        let managerA = DownloadManager(directory: dirA, persistenceURL: persistenceURL)
        let managerB = DownloadManager(directory: dirB, persistenceURL: persistenceURL)

        XCTAssertEqual(managerA.fileURL(for: item).path, dirA.appendingPathComponent(relativeName).path)
        XCTAssertEqual(managerB.fileURL(for: item).path, dirB.appendingPathComponent(relativeName).path)
        XCTAssertTrue(managerA.fileExists(for: item))
        XCTAssertTrue(managerB.fileExists(for: item))
        XCTAssertEqual(managerB.totalStorageBytes(), Int64(payload.count))

        let streamB = item.localStreamSource(in: dirB)
        XCTAssertNotNil(streamB)
        XCTAssertTrue(streamB?.url.isFileURL == true)
        XCTAssertEqual(streamB?.url.path, dirB.appendingPathComponent(relativeName).path)
        XCTAssertEqual(streamB?.external, false)

        try FileManager.default.removeItem(at: dirB.appendingPathComponent(relativeName))
        XCTAssertFalse(managerB.fileExists(for: item))
        XCTAssertNil(item.localStreamSource(in: dirB))
        XCTAssertNil(managerB.localVideoDownload(metaId: "tt0133093", videoId: "tt0133093"))
    }

    @MainActor
    func testInterruptedStateRecoveryOnReload() throws {
        let (root, downloadsDir, persistenceURL) = makeTempDirectories()
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: downloadsDir, withIntermediateDirectories: true)

        let completedFile = downloadsDir.appendingPathComponent("Done-22222222.mp4")
        try Data("video-bytes".utf8).write(to: completedFile)

        let interruptedItem = DownloadItem(
            id: "interrupted-1",
            kind: .video,
            title: "In Flight Movie",
            metaId: "tt1",
            metaKind: "movie",
            videoId: "tt1",
            sourceURL: URL(string: "https://cdn.example.com/flight.mp4")!,
            relativeFileName: "In Flight Movie-11111111.mp4",
            bytesDownloaded: 2048,
            totalBytes: 8192,
            status: .inProgress
        )
        let completedItem = DownloadItem(
            id: "completed-2",
            kind: .video,
            title: "Done",
            metaId: "tt2",
            metaKind: "movie",
            videoId: "tt2",
            sourceURL: URL(string: "https://cdn.example.com/done.mp4")!,
            relativeFileName: "Done-22222222.mp4",
            bytesDownloaded: 11,
            totalBytes: 11,
            status: .completed
        )
        try JSONEncoder().encode([interruptedItem, completedItem]).write(
            to: persistenceURL,
            options: .atomic
        )

        let manager = DownloadManager(directory: downloadsDir, persistenceURL: persistenceURL)
        XCTAssertEqual(manager.items.count, 2)
        XCTAssertEqual(manager.activeCount, 0)
        XCTAssertEqual(manager.completedCount, 1)

        let recovered = manager.items.first { $0.id == "interrupted-1" }
        XCTAssertEqual(recovered?.status, .failed("Interrupted"))

        let persistedData = try Data(contentsOf: persistenceURL)
        let persistedItems = try JSONDecoder().decode([DownloadItem].self, from: persistedData)
        XCTAssertEqual(
            persistedItems.first { $0.id == "interrupted-1" }?.status,
            .failed("Interrupted")
        )
    }

    @MainActor
    func testRejectsNonHTTPURLsAndDeduplicatesActiveDownloads() {
        let (root, downloadsDir, persistenceURL) = makeTempDirectories()
        defer { try? FileManager.default.removeItem(at: root) }

        let manager = DownloadManager(
            directory: downloadsDir,
            persistenceURL: persistenceURL,
            sessionConfiguration: makeStubSessionConfiguration()
        )
        let movie = makeSampleMovie()

        let magnetStream = StreamSource(
            addonName: "P2P",
            name: "Magnet",
            description: "",
            label: "Magnet",
            url: URL(string: "magnet:?xt=urn:btih:123456")!
        )
        XCTAssertNil(manager.startVideoDownload(meta: movie, episode: nil, stream: magnetStream))

        let fileStream = StreamSource(
            addonName: "Local",
            name: "Local",
            description: "",
            label: "Local",
            url: URL(fileURLWithPath: "/tmp/local.mp4")
        )
        XCTAssertNil(manager.startVideoDownload(meta: movie, episode: nil, stream: fileStream))

        let invalidSub = SubtitleTrack(lang: "en", url: URL(string: "ftp://subs.example.com/en.srt")!)
        XCTAssertNil(manager.startSubtitleDownload(meta: movie, episode: nil, subtitle: invalidSub))
        XCTAssertTrue(manager.items.isEmpty)

        let videoURL = URL(string: "https://dedupe.example.com/\(UUID().uuidString)/movie.mp4")!
        MockDownloadURLProtocol.registry.register(url: videoURL) { _ in .hang }
        defer { MockDownloadURLProtocol.registry.unregister(url: videoURL) }
        let stream = StreamSource(
            addonName: "CDN",
            name: "1080p",
            description: "",
            label: "1080p",
            url: videoURL
        )

        let first = manager.startVideoDownload(meta: movie, episode: nil, stream: stream)
        let second = manager.startVideoDownload(meta: movie, episode: nil, stream: stream)
        XCTAssertNotNil(first)
        XCTAssertEqual(first?.id, second?.id)
        XCTAssertEqual(manager.items.count, 1)
        XCTAssertEqual(manager.activeCount, 1)

        if let id = first?.id {
            manager.cancelDownload(id: id)
            XCTAssertEqual(manager.activeCount, 0)
            XCTAssertEqual(manager.items.first?.status, .cancelled)
        }
    }

    @MainActor
    func testEndToEndDownloadHeadersPersistenceAndFileDeletion() async throws {
        let (root, downloadsDir, persistenceURL) = makeTempDirectories()
        defer { try? FileManager.default.removeItem(at: root) }

        let videoURL = URL(string: "https://stub.lumenfin.test/\(UUID().uuidString)/pilot.mkv")!
        let subtitleURL = URL(string: "https://stub.lumenfin.test/\(UUID().uuidString)/pilot.vtt")!
        let videoPayload = Data(repeating: 0x42, count: 65_536)
        let subtitlePayload = Data("WEBVTT\n\n00:00:01.000 --> 00:00:03.000\nHello\n".utf8)

        MockDownloadURLProtocol.registry.register(url: videoURL) { _ in
            .respond(statusCode: 200, data: videoPayload)
        }
        MockDownloadURLProtocol.registry.register(url: subtitleURL) { _ in
            .respond(statusCode: 200, data: subtitlePayload)
        }
        defer {
            MockDownloadURLProtocol.registry.unregister(url: videoURL)
            MockDownloadURLProtocol.registry.unregister(url: subtitleURL)
        }

        let manager = DownloadManager(
            directory: downloadsDir,
            persistenceURL: persistenceURL,
            sessionConfiguration: makeStubSessionConfiguration()
        )
        let (series, episode) = makeSampleSeries()
        let stream = StreamSource(
            addonName: "CDN",
            name: "1080p",
            description: "MKV",
            label: "1080p",
            url: videoURL,
            headers: ["X-Lumenfin-Token": "abc123"]
        )
        let subtitle = SubtitleTrack(lang: "en", url: subtitleURL)

        let videoItem = try XCTUnwrap(
            manager.startVideoDownload(meta: series, episode: episode, stream: stream)
        )
        let subtitleItem = try XCTUnwrap(
            manager.startSubtitleDownload(meta: series, episode: episode, subtitle: subtitle)
        )

        for _ in 0..<100 {
            if manager.completedCount == 2 {
                break
            }
            try await Task.sleep(for: .milliseconds(25))
        }

        XCTAssertEqual(manager.completedCount, 2)
        XCTAssertEqual(manager.activeCount, 0)
        XCTAssertEqual(
            MockDownloadURLProtocol.registry.headers(for: videoURL)?["X-Lumenfin-Token"],
            "abc123"
        )

        let localVideo = manager.localVideoDownload(metaId: series.id, videoId: episode.id)
        XCTAssertEqual(localVideo?.id, videoItem.id)
        XCTAssertEqual(localVideo?.bytesDownloaded, Int64(videoPayload.count))
        XCTAssertEqual(
            try Data(contentsOf: manager.fileURL(for: videoItem)),
            videoPayload
        )

        let localSubs = manager.localSubtitleURLs(metaId: series.id, videoId: episode.id)
        XCTAssertEqual(localSubs.count, 1)
        XCTAssertEqual(try Data(contentsOf: localSubs[0]), subtitlePayload)
        XCTAssertEqual(
            manager.totalStorageBytes(),
            Int64(videoPayload.count + subtitlePayload.count)
        )

        let videoPath = manager.fileURL(for: videoItem).path
        manager.removeDownload(id: videoItem.id)
        XCTAssertFalse(FileManager.default.fileExists(atPath: videoPath))
        XCTAssertNil(manager.localVideoDownload(metaId: series.id, videoId: episode.id))
        XCTAssertEqual(manager.items.count, 1)

        let subtitlePath = manager.fileURL(for: subtitleItem).path
        manager.clearCompletedOrFailed()
        XCTAssertFalse(FileManager.default.fileExists(atPath: subtitlePath))
        XCTAssertTrue(manager.items.isEmpty)
        XCTAssertEqual(manager.totalStorageBytes(), 0)
    }

    @MainActor
    func testClearAllDownloadsDeletesFilesAndResetsState() throws {
        let (root, downloadsDir, persistenceURL) = makeTempDirectories()
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createDirectory(at: downloadsDir, withIntermediateDirectories: true)

        let fileA = downloadsDir.appendingPathComponent("A-11111111.mp4")
        let fileB = downloadsDir.appendingPathComponent("B-22222222.srt")
        try Data("aaaa".utf8).write(to: fileA)
        try Data("bbbb".utf8).write(to: fileB)

        let itemA = DownloadItem(
            id: "a",
            kind: .video,
            title: "A",
            sourceURL: URL(string: "https://example.com/a.mp4")!,
            relativeFileName: "A-11111111.mp4",
            bytesDownloaded: 4,
            totalBytes: 4,
            status: .completed
        )
        let itemB = DownloadItem(
            id: "b",
            kind: .subtitle,
            title: "B",
            sourceURL: URL(string: "https://example.com/b.srt")!,
            relativeFileName: "B-22222222.srt",
            bytesDownloaded: 4,
            totalBytes: 4,
            status: .completed
        )
        try JSONEncoder().encode([itemA, itemB]).write(to: persistenceURL, options: .atomic)

        let manager = DownloadManager(directory: downloadsDir, persistenceURL: persistenceURL)
        XCTAssertEqual(manager.items.count, 2)
        XCTAssertEqual(manager.totalStorageBytes(), 8)

        manager.clearAllDownloads()
        XCTAssertTrue(manager.items.isEmpty)
        XCTAssertFalse(FileManager.default.fileExists(atPath: fileA.path))
        XCTAssertFalse(FileManager.default.fileExists(atPath: fileB.path))
        XCTAssertEqual(manager.totalStorageBytes(), 0)
    }

    @MainActor
    func testRetryDownloadAfterHTTPErrorSucceeds() async throws {
        let (root, downloadsDir, persistenceURL) = makeTempDirectories()
        defer { try? FileManager.default.removeItem(at: root) }

        let videoURL = URL(string: "https://stub.lumenfin.test/\(UUID().uuidString)/retry.mp4")!
        let payload = Data(repeating: 0x33, count: 4096)
        MockDownloadURLProtocol.registry.register(url: videoURL) { _ in
            .respond(statusCode: 503, data: Data("unavailable".utf8))
        }
        defer { MockDownloadURLProtocol.registry.unregister(url: videoURL) }

        let manager = DownloadManager(
            directory: downloadsDir,
            persistenceURL: persistenceURL,
            sessionConfiguration: makeStubSessionConfiguration()
        )
        let movie = makeSampleMovie()
        let stream = StreamSource(
            addonName: "CDN",
            name: "1080p",
            description: "",
            label: "1080p",
            url: videoURL
        )

        let item = try XCTUnwrap(manager.startVideoDownload(meta: movie, episode: nil, stream: stream))
        for _ in 0..<100 {
            if manager.items.first(where: { $0.id == item.id })?.status.isFailed == true {
                break
            }
            try await Task.sleep(for: .milliseconds(25))
        }

        let failed = manager.items.first { $0.id == item.id }
        XCTAssertEqual(failed?.status, .failed("Server returned HTTP 503."))
        XCTAssertFalse(manager.fileExists(for: item))

        MockDownloadURLProtocol.registry.register(url: videoURL) { _ in
            .respond(statusCode: 200, data: payload)
        }
        manager.retryDownload(id: item.id)

        for _ in 0..<100 {
            if manager.items.first(where: { $0.id == item.id })?.status.isCompleted == true {
                break
            }
            try await Task.sleep(for: .milliseconds(25))
        }

        let retried = manager.items.first { $0.id == item.id }
        XCTAssertEqual(retried?.status, .completed)
        XCTAssertEqual(retried?.bytesDownloaded, Int64(payload.count))
        XCTAssertTrue(manager.fileExists(for: item))
        XCTAssertEqual(try Data(contentsOf: manager.fileURL(for: item)), payload)
    }
}
