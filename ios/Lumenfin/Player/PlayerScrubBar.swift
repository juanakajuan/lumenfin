import SwiftUI
import UIKit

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

    @GestureState private var dragActive = false
    @State private var isDragging = false
    @State private var dragOriginTime: Double = 0
    @State private var dragTargetTime: Double = 0
    @State private var bubbleWidth: CGFloat = 128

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

    private var displayedTime: Double {
        isDragging ? dragTargetTime : clampedCurrentTime
    }

    private var progressFraction: Double {
        guard safeDuration > 0 else { return 0 }
        return min(max(displayedTime / safeDuration, 0), 1)
    }

    private var bufferedFraction: Double {
        guard safeDuration > 0, bufferedTime.isFinite else { return 0 }
        return min(max(bufferedTime / safeDuration, 0), 1)
    }

    private var trackHeight: CGFloat {
        isDragging ? 7 : 4
    }

    private var thumbSize: CGFloat {
        isDragging ? 18 : 14
    }

    public var body: some View {
        GeometryReader { geometry in
            let width = max(geometry.size.width, 1)
            let playedWidth = width * progressFraction
            let bufferedWidth = max(playedWidth, width * bufferedFraction)
            let thumbX = min(max(playedWidth, 0), width)

            ZStack(alignment: .leading) {
                Capsule(style: .continuous)
                    .fill(LumenfinTheme.progressTrack)
                    .frame(width: width, height: trackHeight)

                if bufferedWidth > 0 {
                    Capsule(style: .continuous)
                        .fill(Color.white.opacity(0.42))
                        .frame(width: bufferedWidth, height: trackHeight)
                }

                Capsule(style: .continuous)
                    .fill(LumenfinTheme.accent)
                    .frame(width: max(playedWidth, 0), height: trackHeight)
                    .shadow(
                        color: LumenfinTheme.accent.opacity(isDragging ? 0.65 : 0.35),
                        radius: isDragging ? 8 : 4,
                        y: 0
                    )

                Circle()
                    .fill(Color.white)
                    .frame(width: thumbSize, height: thumbSize)
                    .overlay(
                        Circle()
                            .strokeBorder(LumenfinTheme.accent.opacity(isDragging ? 0.55 : 0.25), lineWidth: 1.5)
                    )
                    .shadow(color: Color.white.opacity(isDragging ? 0.70 : 0.40), radius: isDragging ? 9 : 5)
                    .shadow(color: Color.black.opacity(0.45), radius: 4, y: 1)
                    .position(x: thumbX, y: geometry.size.height / 2)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
            .overlay(alignment: .topLeading) {
                if isDragging {
                    scrubPreviewBubble
                        .onGeometryChange(for: CGFloat.self) { proxy in
                            proxy.size.width
                        } action: { measuredWidth in
                            if measuredWidth > 0 {
                                bubbleWidth = measuredWidth
                            }
                        }
                        .offset(
                            x: clampedBubbleOffsetX(thumbX: thumbX, totalWidth: width),
                            y: -46
                        )
                        .transition(.opacity.combined(with: .scale(scale: 0.92, anchor: .bottom)))
                        .allowsHitTesting(false)
                }
            }
            .highPriorityGesture(
                DragGesture(minimumDistance: 0)
                    .updating($dragActive) { _, active, _ in
                        active = true
                    }
                    .onChanged { value in
                        guard canScrub else { return }
                        let target = time(for: value.location.x, width: width)
                        if !isDragging {
                            dragOriginTime = clampedCurrentTime
                            dragTargetTime = target
                            withAnimation(.spring(response: 0.22, dampingFraction: 0.82)) {
                                isDragging = true
                            }
                            let generator = UIImpactFeedbackGenerator(style: .light)
                            generator.impactOccurred()
                            onScrubStart()
                        } else {
                            dragTargetTime = target
                        }
                        onScrubChange(target)
                    }
                    .onEnded { value in
                        guard isDragging else { return }
                        guard canScrub else {
                            cancelScrub()
                            return
                        }
                        let finalTime = time(for: value.location.x, width: width)
                        dragTargetTime = finalTime
                        withAnimation(.spring(response: 0.24, dampingFraction: 0.84)) {
                            isDragging = false
                        }
                        onScrubEnd(finalTime)
                    }
            )
            .animation(.spring(response: 0.22, dampingFraction: 0.82), value: isDragging)
        }
        .frame(height: 44)
        .environment(\.layoutDirection, .leftToRight)
        .onChange(of: dragActive) { _, active in
            if !active { cancelScrub() }
        }
        .onChange(of: canScrub) { _, enabled in
            if !enabled { cancelScrub() }
        }
        .onDisappear { cancelScrub() }
        .accessibilityElement()
        .accessibilityLabel("Playback timeline")
        .accessibilityValue("\(PlayerTimeFormatter.clock(displayedTime)) of \(PlayerTimeFormatter.clock(safeDuration))")
        .accessibilityAdjustableAction { direction in
            guard canScrub else { return }
            let step = Double(seekInterval)
            let next: Double
            switch direction {
            case .increment:
                next = min(clampedCurrentTime + step, safeDuration)
            case .decrement:
                next = max(clampedCurrentTime - step, 0)
            @unknown default:
                return
            }
            onScrubStart()
            onScrubChange(next)
            onScrubEnd(next)
        }
    }

    private func cancelScrub() {
        guard isDragging else { return }
        isDragging = false
        onScrubCancel()
    }

    private var scrubPreviewBubble: some View {
        let delta = dragTargetTime - dragOriginTime
        return HStack(spacing: 7) {
            Text(PlayerTimeFormatter.clock(dragTargetTime))
                .font(.system(size: 13, weight: .bold, design: .monospaced))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text(PlayerTimeFormatter.signedDelta(delta))
                .font(.system(size: 11, weight: .semibold, design: .monospaced))
                .foregroundStyle(delta >= 0 ? LumenfinTheme.accent : LumenfinTheme.fgSecondary)
        }
        .fixedSize()
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .background(
            Capsule(style: .continuous)
                .fill(LumenfinTheme.overlayPanel)
                .overlay(
                    Capsule(style: .continuous)
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.55), radius: 12, y: 4)
        )
    }

    private func time(for locationX: CGFloat, width: CGFloat) -> Double {
        guard width > 0, safeDuration > 0 else { return 0 }
        let fraction = min(max(Double(locationX / width), 0), 1)
        return fraction * safeDuration
    }

    private func clampedBubbleOffsetX(thumbX: CGFloat, totalWidth: CGFloat) -> CGFloat {
        let ideal = thumbX - bubbleWidth / 2
        let maxOffset = max(totalWidth - bubbleWidth, 0)
        return min(max(ideal, 0), maxOffset)
    }
}
