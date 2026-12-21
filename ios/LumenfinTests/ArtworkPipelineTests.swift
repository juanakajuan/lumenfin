import Foundation
import UIKit
import XCTest

private final class MockImageURLProtocol: URLProtocol, @unchecked Sendable {
    typealias Handler = @Sendable (URLRequest) throws -> (HTTPURLResponse, Data)

    nonisolated(unsafe) static var handler: Handler?

    override class func canInit(with request: URLRequest) -> Bool {
        true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        guard let handler = Self.handler else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        do {
            let (response, data) = try handler(request)
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .allowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}

private final class MutableBox<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var storage: Value

    init(_ value: Value) {
        self.storage = value
    }

    var value: Value {
        get {
            lock.lock()
            defer { lock.unlock() }
            return storage
        }
        set {
            lock.lock()
            defer { lock.unlock() }
            storage = newValue
        }
    }

    func withLock<R>(_ body: (inout Value) -> R) -> R {
        lock.lock()
        defer { lock.unlock() }
        return body(&storage)
    }
}

final class ArtworkPipelineTests: XCTestCase {
    override func tearDown() {
        MockImageURLProtocol.handler = nil
        super.tearDown()
    }

    private func makeTestPNGData() -> Data {
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: 4, height: 4))
        let image = renderer.image { context in
            UIColor.systemBlue.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 4, height: 4))
        }
        return image.pngData()!
    }

    private func makePipeline(
        urlCache: URLCache,
        clock: @escaping @Sendable () -> Date
    ) -> ImagePipeline {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [MockImageURLProtocol.self]
        config.requestCachePolicy = .returnCacheDataElseLoad
        return ImagePipeline(configuration: config, urlCache: urlCache, clock: clock)
    }

    func testMetahubStale404RetryURLHandlesHeadersAndHosts() {
        let epURL = URL(string: "https://episodes.metahub.space/tt7441658/2/12/w780.jpg")!
        let imgURL = URL(string: "https://images.metahub.space/background/medium/tt7441658/img")!
        let minAge = ImagePipeline.metahubStale404MinAgeSeconds
        let bucket = ImagePipeline.metahubCacheBustBucketSeconds
        let now = bucket * 10 + 42

        XCTAssertEqual(
            ImagePipeline.metahubStale404RetryURL(
                for: epURL,
                statusCode: 404,
                cfCacheStatus: "HIT",
                ageSeconds: minAge,
                nowUnixSeconds: now
            ),
            URL(string: "\(epURL.absoluteString)?r=10")
        )

        XCTAssertEqual(
            ImagePipeline.metahubStale404RetryURL(
                for: imgURL,
                statusCode: 404,
                cfCacheStatus: " hit ",
                ageSeconds: minAge + 500,
                nowUnixSeconds: bucket - 1
            ),
            URL(string: "\(imgURL.absoluteString)?r=0")
        )

        XCTAssertEqual(
            ImagePipeline.metahubStale404RetryURL(
                for: imgURL,
                statusCode: 404,
                cfCacheStatus: "HIT",
                ageSeconds: minAge,
                nowUnixSeconds: bucket
            ),
            URL(string: "\(imgURL.absoluteString)?r=1")
        )

        XCTAssertNil(
            ImagePipeline.metahubStale404RetryURL(
                for: epURL,
                statusCode: 404,
                cfCacheStatus: "HIT",
                ageSeconds: minAge - 1,
                nowUnixSeconds: now
            )
        )

        XCTAssertNil(
            ImagePipeline.metahubStale404RetryURL(
                for: epURL,
                statusCode: 404,
                cfCacheStatus: "HIT",
                ageSeconds: nil,
                nowUnixSeconds: now
            )
        )

        XCTAssertNil(
            ImagePipeline.metahubStale404RetryURL(
                for: epURL,
                statusCode: 404,
                cfCacheStatus: "MISS",
                ageSeconds: minAge,
                nowUnixSeconds: now
            )
        )

        XCTAssertNil(
            ImagePipeline.metahubStale404RetryURL(
                for: epURL,
                statusCode: 404,
                cfCacheStatus: nil,
                ageSeconds: minAge,
                nowUnixSeconds: now
            )
        )

        XCTAssertNil(
            ImagePipeline.metahubStale404RetryURL(
                for: epURL,
                statusCode: 200,
                cfCacheStatus: "HIT",
                ageSeconds: minAge,
                nowUnixSeconds: now
            )
        )

        XCTAssertNil(
            ImagePipeline.metahubStale404RetryURL(
                for: URL(string: "https://episodes.metahub.space/tt7441658/2/12/w780.jpg?r=9")!,
                statusCode: 404,
                cfCacheStatus: "HIT",
                ageSeconds: minAge,
                nowUnixSeconds: now
            )
        )

        XCTAssertNil(
            ImagePipeline.metahubStale404RetryURL(
                for: URL(string: "https://episodes.metahub.space/tt7441658/2/12/w780.jpg?")!,
                statusCode: 404,
                cfCacheStatus: "HIT",
                ageSeconds: minAge,
                nowUnixSeconds: now
            )
        )

        XCTAssertNil(
            ImagePipeline.metahubStale404RetryURL(
                for: URL(string: "http://episodes.metahub.space/tt7441658/2/12/w780.jpg")!,
                statusCode: 404,
                cfCacheStatus: "HIT",
                ageSeconds: minAge,
                nowUnixSeconds: now
            )
        )

        XCTAssertNil(
            ImagePipeline.metahubStale404RetryURL(
                for: URL(string: "https://cdn.example.com/tt7441658/2/12/w780.jpg")!,
                statusCode: 404,
                cfCacheStatus: "HIT",
                ageSeconds: minAge,
                nowUnixSeconds: now
            )
        )
    }

    func testPipelineRetriesStaleMetahub404OnceAndEvictsURLCache() async {
        let epURL = URL(string: "https://episodes.metahub.space/tt7441658/2/12/w780.jpg")!
        let bucket = ImagePipeline.metahubCacheBustBucketSeconds
        let fixedNow = Date(timeIntervalSince1970: TimeInterval(bucket * 25 + 100))
        let expectedRetryURL = URL(string: "\(epURL.absoluteString)?r=25")!
        let pngData = makeTestPNGData()
        let requests = MutableBox<[URLRequest]>([])

        MockImageURLProtocol.handler = { request in
            requests.withLock { $0.append(request) }
            if request.url == epURL {
                let response = HTTPURLResponse(
                    url: epURL,
                    statusCode: 404,
                    httpVersion: "HTTP/1.1",
                    headerFields: [
                        "Cache-Control": "public, max-age=345600",
                        "cf-cache-status": "HIT",
                        "Age": "169701",
                    ]
                )!
                return (response, Data())
            }
            if request.url == expectedRetryURL {
                let response = HTTPURLResponse(
                    url: expectedRetryURL,
                    statusCode: 200,
                    httpVersion: "HTTP/1.1",
                    headerFields: ["Content-Type": "image/png"]
                )!
                return (response, pngData)
            }
            throw URLError(.badURL)
        }

        let urlCache = URLCache(memoryCapacity: 4 * 1024 * 1024, diskCapacity: 0)
        let pipeline = makePipeline(urlCache: urlCache, clock: { fixedNow })

        let loaded = await pipeline.image(for: epURL, maxPixelSize: 340)
        XCTAssertNotNil(loaded)

        let recorded = requests.value
        XCTAssertEqual(recorded.count, 2)
        XCTAssertEqual(recorded[0].url, epURL)
        XCTAssertEqual(recorded[1].url, expectedRetryURL)
        XCTAssertEqual(recorded[1].cachePolicy, .reloadIgnoringLocalCacheData)
        XCTAssertNil(urlCache.cachedResponse(for: URLRequest(url: epURL)))
    }

    func testPipelineEvictsLocallyCached404AndRevalidates() async {
        let epURL = URL(string: "https://episodes.metahub.space/tt7441658/2/12/w780.jpg")!
        let fixedNow = Date(timeIntervalSince1970: 1_800_000_000)
        let pngData = makeTestPNGData()
        let urlCache = URLCache(memoryCapacity: 4 * 1024 * 1024, diskCapacity: 0)

        let staleLocalRequest = URLRequest(url: epURL)
        let staleLocalResponse = HTTPURLResponse(
            url: epURL,
            statusCode: 404,
            httpVersion: "HTTP/1.1",
            headerFields: [
                "Cache-Control": "public, max-age=345600",
                "cf-cache-status": "MISS",
                "Age": "0",
            ]
        )!
        urlCache.storeCachedResponse(
            CachedURLResponse(response: staleLocalResponse, data: Data()),
            for: staleLocalRequest
        )
        XCTAssertNotNil(urlCache.cachedResponse(for: staleLocalRequest))

        let requests = MutableBox<[URLRequest]>([])
        MockImageURLProtocol.handler = { request in
            requests.withLock { $0.append(request) }
            let response = HTTPURLResponse(
                url: epURL,
                statusCode: 200,
                httpVersion: "HTTP/1.1",
                headerFields: ["Content-Type": "image/png"]
            )!
            return (response, pngData)
        }

        let pipeline = makePipeline(urlCache: urlCache, clock: { fixedNow })
        let loaded = await pipeline.image(for: epURL, maxPixelSize: 340)
        XCTAssertNotNil(loaded)

        let recorded = requests.value
        XCTAssertEqual(recorded.count, 1)
        XCTAssertEqual(recorded[0].url, epURL)
        XCTAssertEqual(recorded[0].cachePolicy, .reloadIgnoringLocalCacheData)
    }

    func testPipelineApplies404AndTransientCooldownsThenUpgrades() async {
        let tbaURL = URL(string: "https://episodes.metahub.space/tt7441658/2/13/w780.jpg")!
        let transientURL = URL(string: "https://images.metahub.space/background/medium/tt7441658/img")!
        let clockBox = MutableBox(Date(timeIntervalSince1970: 1_800_000_000))
        let statusByURL = MutableBox<[URL: Int]>([
            tbaURL: 404,
            transientURL: 503,
        ])
        let hitCounts = MutableBox<[URL: Int]>([:])
        let pngData = makeTestPNGData()

        MockImageURLProtocol.handler = { request in
            let url = request.url!
            hitCounts.withLock { $0[url, default: 0] += 1 }
            let status = statusByURL.value[url] ?? 404
            let response = HTTPURLResponse(
                url: url,
                statusCode: status,
                httpVersion: "HTTP/1.1",
                headerFields: [
                    "cf-cache-status": "MISS",
                    "Age": "0",
                ]
            )!
            return (response, status == 200 ? pngData : Data())
        }

        let urlCache = URLCache(memoryCapacity: 4 * 1024 * 1024, diskCapacity: 0)
        let pipeline = makePipeline(urlCache: urlCache, clock: { clockBox.value })

        let first404 = await pipeline.image(for: tbaURL, maxPixelSize: 340)
        XCTAssertNil(first404)
        XCTAssertEqual(hitCounts.value[tbaURL], 1)

        clockBox.value = clockBox.value.addingTimeInterval(ImagePipeline.notFoundFailureCooldownSeconds - 1)
        let cooled404 = await pipeline.image(for: tbaURL, maxPixelSize: 264)
        XCTAssertNil(cooled404)
        XCTAssertEqual(hitCounts.value[tbaURL], 1)

        statusByURL.withLock { $0[tbaURL] = 200 }
        clockBox.value = clockBox.value.addingTimeInterval(2)
        let upgraded404 = await pipeline.image(for: tbaURL, maxPixelSize: 340)
        XCTAssertNotNil(upgraded404)
        XCTAssertEqual(hitCounts.value[tbaURL], 2)

        let firstTransient = await pipeline.image(for: transientURL, maxPixelSize: 340)
        XCTAssertNil(firstTransient)
        XCTAssertEqual(hitCounts.value[transientURL], 1)

        clockBox.value = clockBox.value.addingTimeInterval(ImagePipeline.transientFailureCooldownSeconds - 1)
        let cooledTransient = await pipeline.image(for: transientURL, maxPixelSize: 340)
        XCTAssertNil(cooledTransient)
        XCTAssertEqual(hitCounts.value[transientURL], 1)

        statusByURL.withLock { $0[transientURL] = 200 }
        clockBox.value = clockBox.value.addingTimeInterval(2)
        let recoveredTransient = await pipeline.image(for: transientURL, maxPixelSize: 340)
        XCTAssertNotNil(recoveredTransient)
        XCTAssertEqual(hitCounts.value[transientURL], 2)
    }

    func testMediaMetaAndCalendarArtworkFallbackChainsAreOrderedAndDeduplicated() {
        let epStill = URL(string: "https://episodes.metahub.space/tt7441658/2/12/w780.jpg")!
        let backdrop = URL(string: "https://images.metahub.space/background/medium/tt7441658/img")!
        let poster = URL(string: "https://images.metahub.space/poster/medium/tt7441658/img")!

        let epWithThumb = VideoEpisode(
            id: "tt7441658:2:12",
            title: "Episode 12",
            season: 2,
            episode: 12,
            released: "2026-12-20T00:00:00.000Z",
            thumbnail: epStill
        )
        let epWithoutThumb = VideoEpisode(
            id: "tt7441658:2:13",
            title: "Episode 13",
            season: 2,
            episode: 13,
            released: "2026-12-27T00:00:00.000Z",
            thumbnail: nil
        )
        let epDuplicateBackdrop = VideoEpisode(
            id: "tt7441658:2:14",
            title: "Episode 14",
            season: 2,
            episode: 14,
            released: "2026-12-28T00:00:00.000Z",
            thumbnail: backdrop
        )

        let series = MediaMeta(
            id: "tt7441658",
            kind: "series",
            name: "Black Clover",
            poster: poster,
            background: backdrop,
            videos: [epWithThumb, epWithoutThumb, epDuplicateBackdrop]
        )

        XCTAssertEqual(series.posterArtworkURLs, [poster, backdrop])
        XCTAssertEqual(series.backdropArtworkURLs, [backdrop, poster])
        XCTAssertEqual(series.episodeArtworkURLs(for: epWithThumb), [epStill, backdrop, poster])
        XCTAssertEqual(series.episodeArtworkURLs(for: epWithoutThumb), [backdrop, poster])
        XCTAssertEqual(series.episodeArtworkURLs(for: epDuplicateBackdrop), [backdrop, poster])

        let duplicatePosterAndBackdrop = MediaMeta(
            id: "tt999",
            kind: "movie",
            name: "Duplicate Art",
            poster: backdrop,
            background: backdrop
        )
        XCTAssertEqual(duplicatePosterAndBackdrop.posterArtworkURLs, [backdrop])
        XCTAssertEqual(duplicatePosterAndBackdrop.backdropArtworkURLs, [backdrop])

        let monthEpisodes = CalendarEngine.collectMonthEpisodes(
            library: [series],
            history: [],
            year: 2026,
            month: 12
        )
        let day20 = monthEpisodes[20]?.first
        XCTAssertEqual(day20?.thumbnail, epStill)
        XCTAssertEqual(day20?.artworkURLs, [epStill, backdrop, poster])

        let day27 = monthEpisodes[27]?.first
        XCTAssertNil(day27?.thumbnail)
        XCTAssertEqual(day27?.artworkURLs, [backdrop, poster])

        let day28 = monthEpisodes[28]?.first
        XCTAssertEqual(day28?.thumbnail, backdrop)
        XCTAssertEqual(day28?.artworkURLs, [backdrop, poster])

        let split = CalendarEngine.collectUpcomingAndRecent(
            library: [series],
            history: [],
            today: CalendarYMD(year: 2026, month: 12, day: 21),
            windowDays: 14
        )
        XCTAssertEqual(split.recent.first?.thumbnail, epStill)
        XCTAssertEqual(split.recent.first?.artworkURLs, [epStill, backdrop, poster])
        XCTAssertNil(split.upcoming.first?.thumbnail)
        XCTAssertEqual(split.upcoming.first?.artworkURLs, [backdrop, poster])

        let directCalendarEpisode = CalendarEpisode(
            meta: series,
            videoId: epWithThumb.id,
            season: 2,
            episode: 12,
            title: epWithThumb.title,
            released: CalendarYMD(year: 2026, month: 12, day: 20),
            watched: false
        )
        XCTAssertEqual(directCalendarEpisode.thumbnail, epStill)
        XCTAssertEqual(directCalendarEpisode.artworkURLs, [epStill, backdrop, poster])
    }
}
