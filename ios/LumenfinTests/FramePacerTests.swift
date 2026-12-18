import XCTest

final class FramePacerTests: XCTestCase {
    func testRoundedMovieTimestampsKeepAlternatingHolds() {
        let holds = frameHolds(fps: 24, audioOffset: -1.0 / 48)
        XCTAssertEqual(holds.count, 47)
        XCTAssertTrue(holds.allSatisfy { $0 == 2 || $0 == 3 })
        XCTAssertTrue(zip(holds, holds.dropFirst()).allSatisfy { $0 != $1 }, "\(holds)")
    }

    func testSilentMoviePlaysAtSourceSpeed() {
        let holds = frameHolds(fps: 24, audioOffset: nil)
        XCTAssertEqual(holds.count, 47)
        XCTAssertEqual(holds.reduce(0, +), 118, accuracy: 1)
    }

    func testThirtyFPSHoldsEachFrameForTwoRefreshes() {
        let holds = frameHolds(fps: 30, audioOffset: -1.0 / 60)
        XCTAssertEqual(holds, Array(repeating: 2, count: 59))
    }

    func testFractionalFrameRateFollowsSourceTimestamps() {
        let holds = frameHolds(fps: 24_000.0 / 1_001, audioOffset: 0, seconds: 60)
        XCTAssertEqual(holds.count + 1, 1439)
        XCTAssertTrue(holds.allSatisfy { $0 == 2 || $0 == 3 })
    }

    func testResumesAfterClockDiscontinuity() {
        var pacer = FramePacer()
        XCTAssertEqual(pacer.shouldDisplay(pts: 0, hostTime: 0, clockDifference: 0, fps: 24), true)
        XCTAssertNil(pacer.shouldDisplay(pts: 1, hostTime: 1, clockDifference: -0.5, fps: 24))
        XCTAssertEqual(pacer.shouldDisplay(pts: 42, hostTime: 2, clockDifference: 0, fps: 24), true)
        XCTAssertEqual(pacer.shouldDisplay(pts: 42.08, hostTime: 2.07, clockDifference: 0.01, fps: 24), false)
        XCTAssertEqual(pacer.shouldDisplay(pts: 42.08, hostTime: 2.08, clockDifference: 0, fps: 24), true)
    }

    private func frameHolds(fps: Double, audioOffset: Double?, seconds: Int = 2) -> [Int] {
        var pacer = FramePacer()
        var presented = [Int]()
        var videoOffset = 0.0
        for tick in 0 ..< (seconds * 60) {
            let now = Double(tick) / 60
            let pts = (Double(presented.count) * 1000 / fps).rounded() / 1000
            let difference = pts - (now + (audioOffset ?? videoOffset))
            let display = pacer.shouldDisplay(pts: pts, hostTime: now, clockDifference: difference, fps: fps)
            if display ?? (difference < 0.5 / fps) {
                presented.append(tick)
                videoOffset = pts - now
            }
        }
        return zip(presented.dropFirst(), presented).map(-)
    }
}
