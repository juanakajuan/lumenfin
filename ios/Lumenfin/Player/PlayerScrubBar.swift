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
    private let skipSegments: [SkipSegment]
    private let onScrubStart: @MainActor () -> Void
    private let onScrubChange: @MainActor (Double) -> Void
    private let onScrubCancel: @MainActor () -> Void
    private let onScrubEnd: @MainActor (Double) -> Void

    @GestureState private var isGestureActive = false
    @State private var dragOrigin: Double?
    @State private var dragTarget: Double = 0
    @State private var trackWidth: CGFloat = 0

    public init(
        currentTime: Double,
        duration: Double,
        bufferedTime: Double = 0,
        seekInterval: Int = 10,
        skipSegments: [SkipSegment] = [],
        onScrubStart: @escaping @MainActor () -> Void = {},
        onScrubChange: @escaping @MainActor (Double) -> Void = { _ in },
        onScrubCancel: @escaping @MainActor () -> Void = {},
        onScrubEnd: @escaping @MainActor (Double) -> Void
    ) {
        self.currentTime = currentTime
        self.duration = duration
        self.bufferedTime = bufferedTime
        self.seekInterval = max(1, seekInterval)
        self.skipSegments = skipSegments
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
        dragOrigin != nil ? dragTarget : clampedCurrentTime
    }

    private var playedFraction: CGFloat {
        guard safeDuration > 0 else { return 0 }
        return CGFloat(min(max(displayedTime / safeDuration, 0), 1))
    }

    private var bufferedFraction: CGFloat {
        guard safeDuration > 0, bufferedTime.isFinite, bufferedTime > displayedTime else { return 0 }
        return CGFloat(min(max(bufferedTime / safeDuration, 0), 1))
    }

    private var activeSegmentAtPlayhead: SkipSegment? {
        skipSegments.first { $0.contains(displayedTime, edgeMargin: 0) }
    }

    public var body: some View {
        let accessibilityPosition = Binding<Double>(
            get: { displayedTime },
            set: { value in
                guard canScrub else { return }
                let clamped = min(max(value, 0), safeDuration)
                dragOrigin = nil
                dragTarget = clamped
                onScrubEnd(clamped)
            }
        )

        ZStack(alignment: .leading) {
            customTrackView
                .allowsHitTesting(false)
                .accessibilityHidden(true)

            Slider(value: accessibilityPosition, in: 0...max(safeDuration, 1))
                .opacity(0.02)
                .allowsHitTesting(false)
                .disabled(!canScrub)
                .frame(height: 44)
                .accessibilityLabel("Playback timeline")
                .accessibilityValue("\(PlayerTimeFormatter.clock(displayedTime)) of \(PlayerTimeFormatter.clock(safeDuration))")
                .accessibilityAdjustableAction { direction in
                    guard canScrub else { return }
                    let delta = Double(seekInterval)
                    switch direction {
                    case .increment: onScrubEnd(min(displayedTime + delta, safeDuration))
                    case .decrement: onScrubEnd(max(displayedTime - delta, 0))
                    @unknown default: break
                    }
                }
        }
        .frame(height: 44)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { trackWidth = $0 }
        .contentShape(Rectangle())
        .highPriorityGesture(
            DragGesture(minimumDistance: 0, coordinateSpace: .local)
                .updating($isGestureActive) { _, active, _ in
                    active = true
                }
                .onChanged { value in
                    guard canScrub, trackWidth > 0 else { return }
                    let target = time(for: value.location.x)
                    beginScrub()
                    dragTarget = target
                    onScrubChange(target)
                }
                .onEnded { value in
                    guard canScrub, trackWidth > 0 else {
                        cancelScrub()
                        return
                    }
                    let finalTime = time(for: value.location.x)
                    dragOrigin = nil
                    dragTarget = finalTime
                    onScrubEnd(finalTime)
                }
        )
        .overlay {
            if let dragOrigin {
                HStack(spacing: 6) {
                    Text("\(PlayerTimeFormatter.clock(displayedTime))  \(PlayerTimeFormatter.signedDelta(displayedTime - dragOrigin))")
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    if let hoveredSegment = activeSegmentAtPlayhead {
                        Text(hoveredSegment.kind.shortLabel)
                            .font(.caption.weight(.bold))
                            .foregroundStyle(LumenfinTheme.noticeFg)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Capsule(style: .continuous).fill(LumenfinTheme.notice))
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .nativeGlassSurface(in: Capsule())
                .offset(y: -42)
                .allowsHitTesting(false)
            }
        }
        .environment(\.layoutDirection, .leftToRight)
        .onDisappear { cancelScrub() }
        .onChange(of: isGestureActive) { _, active in
            if !active { cancelScrub() }
        }
        .onChange(of: canScrub) { _, enabled in
            if !enabled { cancelScrub() }
        }
    }

    private func time(for locationX: CGFloat) -> Double {
        guard trackWidth > 0, safeDuration > 0 else { return 0 }
        let fraction = min(max(Double(locationX / trackWidth), 0), 1)
        return fraction * safeDuration
    }

    @ViewBuilder
    private var customTrackView: some View {
        let isDragging = dragOrigin != nil
        let trackHeight: CGFloat = isDragging ? 7 : 5
        let thumbDiameter: CGFloat = isDragging ? 18 : 14
        let usableWidth = max(0, trackWidth)

        ZStack(alignment: .leading) {
            ZStack(alignment: .leading) {
                Capsule(style: .continuous)
                    .fill(Color.white.opacity(0.24))
                    .frame(height: trackHeight)

                if bufferedFraction > playedFraction && usableWidth > 0 {
                    Capsule(style: .continuous)
                        .fill(Color.white.opacity(0.36))
                        .frame(width: max(trackHeight, usableWidth * bufferedFraction), height: trackHeight)
                }

                if canScrub && usableWidth > 0 {
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.accent)
                        .frame(width: max(0, usableWidth * playedFraction), height: trackHeight)
                }

                if canScrub && usableWidth > 0 && !skipSegments.isEmpty {
                    ForEach(skipSegments) { segment in
                        let startFrac = CGFloat(min(max(segment.startTime / safeDuration, 0), 1))
                        let endFrac = CGFloat(min(max(segment.endTime / safeDuration, startFrac), 1))
                        let segWidth = max(4, (endFrac - startFrac) * usableWidth)
                        let segX = min(startFrac * usableWidth, max(0, usableWidth - segWidth))
                        let isActive = segment.contains(displayedTime, edgeMargin: 0)

                        RoundedRectangle(cornerRadius: trackHeight / 2, style: .continuous)
                            .fill(LumenfinTheme.notice)
                            .frame(width: segWidth, height: trackHeight)
                            .overlay(
                                RoundedRectangle(cornerRadius: trackHeight / 2, style: .continuous)
                                    .strokeBorder(Color.black.opacity(0.28), lineWidth: 0.5)
                            )
                            .shadow(
                                color: isActive ? LumenfinTheme.notice.opacity(0.65) : .clear,
                                radius: isActive ? 4 : 0
                            )
                            .offset(x: segX)
                    }
                }
            }
            .clipShape(Capsule(style: .continuous))

            if canScrub && usableWidth > 0 {
                let rawCenter = playedFraction * usableWidth
                let clampedCenter = min(max(rawCenter, thumbDiameter / 2), max(thumbDiameter / 2, usableWidth - thumbDiameter / 2))

                Circle()
                    .fill(Color.white)
                    .frame(width: thumbDiameter, height: thumbDiameter)
                    .shadow(color: Color.black.opacity(0.45), radius: 3, y: 1)
                    .offset(x: clampedCenter - thumbDiameter / 2)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
        .animation(.easeOut(duration: 0.14), value: isDragging)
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
