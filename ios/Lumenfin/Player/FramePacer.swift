import Foundation

struct FramePacer {
    private static let presentationTolerance: TimeInterval = 0.002
    private var anchor: (pts: TimeInterval, hostTime: TimeInterval)?

    static func preferredRefreshRate(sourceFPS: Double, maximum: Int) -> Int? {
        guard maximum >= 120, sourceFPS.isFinite, sourceFPS > 0 else { return nil }
        // Keep the system default for rates such as 30 and 29.97 that already fit 60 Hz.
        let refreshes = (60 / sourceFPS).rounded()
        return abs(refreshes * sourceFPS - 60) < 0.1 ? nil : 120
    }

    mutating func shouldDisplay(
        pts: TimeInterval,
        hostTime: TimeInterval,
        clockDifference: TimeInterval,
        fps: Double
    ) -> Bool? {
        guard fps.isFinite, fps > 0, pts.isFinite, hostTime.isFinite, clockDifference.isFinite else {
            anchor = nil
            return nil
        }

        let frameDuration = 1 / fps
        if let anchor {
            let elapsed = pts - anchor.pts
            // Two millisecond-rounded timestamps can differ from their true interval by up to 1 ms.
            let nominal = (elapsed * fps).rounded() / fps
            let interval = abs(nominal - elapsed) <= 0.001 ? nominal : elapsed
            let remaining = interval - (hostTime - anchor.hostTime)
            if abs(remaining - clockDifference) <= frameDuration {
                return remaining <= Self.presentationTolerance
            }
        }

        // Anchor once the master clock is close. Re-anchoring on every draw
        // accumulates refresh rounding, especially when video is the master.
        guard abs(clockDifference) < frameDuration / 2 else {
            anchor = nil
            return nil
        }
        anchor = (pts, hostTime)
        return true
    }
}
