import Foundation

struct FramePacer {
    private static let presentationTolerance: TimeInterval = 0.002
    private var mediaOffset: TimeInterval?

    mutating func shouldDisplay(
        pts: TimeInterval,
        hostTime: TimeInterval,
        clockDifference: TimeInterval,
        fps: Double
    ) -> Bool? {
        guard fps.isFinite, fps > 0, pts.isFinite, hostTime.isFinite, clockDifference.isFinite else {
            mediaOffset = nil
            return nil
        }

        let frameDuration = 1 / fps
        if let mediaOffset {
            let remaining = pts - (hostTime + mediaOffset)
            if abs(remaining - clockDifference) <= frameDuration {
                return remaining <= Self.presentationTolerance
            }
        }

        // Anchor once the master clock is close. Re-anchoring on every draw
        // accumulates refresh rounding, especially when video is the master.
        guard abs(clockDifference) < frameDuration / 2 else {
            mediaOffset = nil
            return nil
        }
        mediaOffset = pts - hostTime
        return true
    }
}
