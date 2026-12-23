import Foundation
import os
import XCTest

final class CoreHelpersTests: XCTestCase {
    func testConcurrentCompactMapPreservesOrderCompactsNilsAndBoundsConcurrency() async {
        struct ConcurrencyTracker: Sendable {
            private struct State {
                var active = 0
                var maxActive = 0
            }

            private let lock = OSAllocatedUnfairLock(initialState: State())

            func enter() {
                lock.withLock { state in
                    state.active += 1
                    if state.active > state.maxActive {
                        state.maxActive = state.active
                    }
                }
            }

            func exit() {
                lock.withLock { state in
                    state.active -= 1
                }
            }

            var maxActive: Int {
                lock.withLock { $0.maxActive }
            }
        }

        let tracker = ConcurrencyTracker()
        let inputs = Array(0..<12)
        let results = await inputs.concurrentCompactMap(maxConcurrency: 3) { value -> Int? in
            tracker.enter()
            defer { tracker.exit() }
            let delayMs = (12 - value) * 4
            try? await Task.sleep(for: .milliseconds(delayMs))
            return value.isMultiple(of: 2) ? value * 10 : nil
        }

        XCTAssertEqual(results, [0, 20, 40, 60, 80, 100])
        XCTAssertLessThanOrEqual(tracker.maxActive, 3)
        XCTAssertGreaterThanOrEqual(tracker.maxActive, 2)

        let empty: [Int] = []
        let emptyResult = await empty.concurrentCompactMap(maxConcurrency: 4) { $0 }
        XCTAssertTrue(emptyResult.isEmpty)
    }

    func testLoopbackHostAndHTTPOrHTTPSClassification() {
        let loopbackHosts = [
            "localhost",
            "LOCALHOST",
            "api.localhost",
            "127.0.0.1",
            "127.42.0.1",
            "0.0.0.0",
            "::1",
            "[::1]",
            "::",
            "0:0:0:0:0:0:0:1",
            "0:0:0:0:0:0:0:0",
            "::ffff:127.0.0.1",
            "::ffff:0.0.0.0",
        ]
        for host in loopbackHosts {
            XCTAssertTrue(NetworkSecurity.isLoopback(host: host), "Expected loopback for \(host)")
        }

        let nonLoopbackHosts: [String?] = [
            nil,
            "",
            "   ",
            "example.com",
            "192.168.1.1",
            "10.0.0.1",
            "1270.0.0.1",
            "notlocalhost",
            "localhost.example.com",
        ]
        for host in nonLoopbackHosts {
            XCTAssertFalse(NetworkSecurity.isLoopback(host: host), "Expected non-loopback for \(String(describing: host))")
        }

        XCTAssertTrue(URL(string: "http://127.0.0.1:8787/health")!.isLoopbackHost)
        XCTAssertTrue(URL(string: "http://localhost:8080/manifest.json")!.isLoopbackHost)
        XCTAssertTrue(URL(string: "http://[::1]:8080/manifest.json")!.isLoopbackHost)
        XCTAssertFalse(URL(string: "https://v3-cinemeta.strem.io/manifest.json")!.isLoopbackHost)

        XCTAssertTrue(URL(string: "http://example.com/stream.mp4")!.isHTTPOrHTTPS)
        XCTAssertTrue(URL(string: "https://example.com/stream.mp4")!.isHTTPOrHTTPS)
        XCTAssertTrue(URL(string: "HTTPS://EXAMPLE.COM/sub.vtt")!.isHTTPOrHTTPS)
        XCTAssertFalse(URL(string: "file:///tmp/video.mp4")!.isHTTPOrHTTPS)
        XCTAssertFalse(URL(string: "magnet:?xt=urn:btih:abc")!.isHTTPOrHTTPS)
        XCTAssertFalse(URL(string: "ftp://example.com/video.mp4")!.isHTTPOrHTTPS)
    }
}
