import SwiftUI

enum PlayerTimeFormatter {
    static func clock(_ seconds: Double) -> String {
        guard seconds.isFinite, seconds >= 0 else { return "00:00" }
        let total = Int(seconds.rounded(.down))
        let hours = total / 3600
        let minutes = (total % 3600) / 60
        let secs = total % 60
        if hours > 0 {
            return String(format: "%d:%02d:%02d", hours, minutes, secs)
        }
        return String(format: "%02d:%02d", minutes, secs)
    }

    static func signedDelta(_ delta: Double) -> String {
        guard delta.isFinite else { return "+00:00" }
        let rounded = Int(delta.rounded())
        let sign = rounded >= 0 ? "+" : "-"
        let magnitude = abs(rounded)
        let hours = magnitude / 3600
        let minutes = (magnitude % 3600) / 60
        let secs = magnitude % 60
        if hours > 0 {
            return String(format: "%@%d:%02d:%02d", sign, hours, minutes, secs)
        }
        return String(format: "%@%02d:%02d", sign, minutes, secs)
    }
}

public struct PlayerScrubBar: View {
    private let currentTime: Double
    private let duration: Double
    private let bufferedTime: Double
    private let seekInterval: Int
    private let onScrubStart: @MainActor () -> Void
    private let onScrubChange: @MainActor (Double) -> Void
    private let onScrubCancel: @MainActor () -> Void
    private let onScrubEnd: @MainActor (Double) -> Void

    @State private var dragOrigin: Double?
    @State private var dragTarget: Double = 0
    @State private var trackWidth: CGFloat = 0

    public init(
        currentTime: Double,
        duration: Double,
        bufferedTime: Double = 0,
        seekInterval: Int = 10,
        onScrubStart: @escaping @MainActor () -> Void = {},
        onScrubChange: @escaping @MainActor (Double) -> Void = { _ in },
        onScrubCancel: @escaping @MainActor () -> Void = {},
        onScrubEnd: @escaping @MainActor (Double) -> Void
    ) {
        self.currentTime = currentTime
        self.duration = duration
        self.bufferedTime = bufferedTime
        self.seekInterval = max(1, seekInterval)
        self.onScrubStart = onScrubStart
        self.onScrubChange = onScrubChange
        self.onScrubCancel = onScrubCancel
        self.onScrubEnd = onScrubEnd
    }

    private var safeDuration: Double {
        duration.isFinite && duration > 0 ? duration : 0
    }

    private var canScrub: Bool {
        safeDuration > 0.5
    }

    private var clampedCurrentTime: Double {
        guard currentTime.isFinite else { return 0 }
        if safeDuration > 0 {
            return min(max(currentTime, 0), safeDuration)
        }
        return max(currentTime, 0)
    }

    public var body: some View {
        let position = Binding<Double>(
            get: { clampedCurrentTime },
            set: { value in
                beginScrub()
                dragTarget = value
                onScrubChange(value)
            }
        )
        Slider(value: position, in: 0...max(safeDuration, 1)) { editing in
            if editing {
                beginScrub()
            } else if dragOrigin != nil {
                dragOrigin = nil
                onScrubEnd(dragTarget)
            }
        }
        .tint(LumenfinTheme.accent)
        .disabled(!canScrub)
        .frame(height: 44)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { trackWidth = $0 }
        .contentShape(Rectangle())
        .highPriorityGesture(
            SpatialTapGesture().onEnded { tap in
                guard canScrub, trackWidth > 0 else { return }
                dragOrigin = nil
                let fraction = min(max(tap.location.x / trackWidth, 0), 1)
                onScrubEnd(safeDuration * fraction)
            }
        )
        .background {
            if bufferedTime.isFinite && bufferedTime > clampedCurrentTime && canScrub && trackWidth > 0 {
                let bufferedFraction = min(max(bufferedTime / safeDuration, 0), 1)
                HStack(spacing: 0) {
                    Capsule()
                        .fill(Color.white.opacity(0.32))
                        .frame(width: max(0, trackWidth * bufferedFraction), height: 4)
                    Spacer(minLength: 0)
                }
                .allowsHitTesting(false)
                .accessibilityHidden(true)
            }
        }
        .overlay {
            if let dragOrigin {
                Text("\(PlayerTimeFormatter.clock(clampedCurrentTime))  \(PlayerTimeFormatter.signedDelta(clampedCurrentTime - dragOrigin))")
                    .font(.subheadline.monospacedDigit())
                    .padding(10)
                    .nativeGlassSurface(in: Capsule())
                    .offset(y: -42)
                    .allowsHitTesting(false)
            }
        }
        .environment(\.layoutDirection, .leftToRight)
        .onDisappear { cancelScrub() }
        .onChange(of: canScrub) { _, enabled in
            if !enabled { cancelScrub() }
        }
        .accessibilityLabel("Playback timeline")
        .accessibilityValue("\(PlayerTimeFormatter.clock(clampedCurrentTime)) of \(PlayerTimeFormatter.clock(safeDuration))")
        .accessibilityAdjustableAction { direction in
            guard canScrub else { return }
            let delta = Double(seekInterval)
            switch direction {
            case .increment: onScrubEnd(min(clampedCurrentTime + delta, safeDuration))
            case .decrement: onScrubEnd(max(clampedCurrentTime - delta, 0))
            @unknown default: break
            }
        }
    }

    private func beginScrub() {
        guard dragOrigin == nil else { return }
        dragOrigin = clampedCurrentTime
        dragTarget = clampedCurrentTime
        onScrubStart()
    }

    private func cancelScrub() {
        guard dragOrigin != nil else { return }
        dragOrigin = nil
        onScrubCancel()
    }
}
