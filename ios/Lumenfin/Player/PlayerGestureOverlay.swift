import Observation
import SwiftUI
import UIKit

public struct PlayerGestureOverlay: View {
    private let isLocked: Bool
    private let seekInterval: Int
    private let onSingleTap: () -> Void
    private let onDoubleTapSeek: (Double) -> Void
    private let onDoubleTapCenter: () -> Void
    private let onPinchFillMode: (Bool) -> Void
    private let onLongPressBoost: (Bool) -> Void

    @State private var feedback = OverlayFeedbackState()

    public init(
        isLocked: Bool,
        seekInterval: Int,
        onSingleTap: @escaping () -> Void,
        onDoubleTapSeek: @escaping (Double) -> Void,
        onDoubleTapCenter: @escaping () -> Void,
        onPinchFillMode: @escaping (Bool) -> Void,
        onLongPressBoost: @escaping (Bool) -> Void
    ) {
        self.isLocked = isLocked
        self.seekInterval = seekInterval
        self.onSingleTap = onSingleTap
        self.onDoubleTapSeek = onDoubleTapSeek
        self.onDoubleTapCenter = onDoubleTapCenter
        self.onPinchFillMode = onPinchFillMode
        self.onLongPressBoost = onLongPressBoost
    }

    public var body: some View {
        ZStack {
            GestureCaptureRepresentable(
                config: GestureConfig(
                    isLocked: isLocked,
                    seekInterval: seekInterval,
                    feedback: feedback,
                    onSingleTap: onSingleTap,
                    onDoubleTapSeek: onDoubleTapSeek,
                    onDoubleTapCenter: onDoubleTapCenter,
                    onPinchFillMode: onPinchFillMode,
                    onLongPressBoost: onLongPressBoost
                )
            )
            .ignoresSafeArea()

            if let seekFeedback = feedback.seekFeedback {
                SeekFeedbackOverlay(
                    feedback: seekFeedback,
                    safeAreaInsets: feedback.safeAreaInsets
                )
                .id(seekFeedback.side)
                .ignoresSafeArea()
                .allowsHitTesting(false)
                .transition(.opacity.combined(with: .scale(scale: 0.90)))
            }

            if let centerPulse = feedback.centerPulse {
                CenterPlayPausePulse(pulseID: centerPulse.pulseID)
                    .allowsHitTesting(false)
                    .transition(.opacity.combined(with: .scale(scale: 0.85)))
            }

            if let toast = feedback.centerToast {
                CenterActionToast(toast: toast)
                    .allowsHitTesting(false)
                    .transition(.opacity.combined(with: .scale(scale: 0.92)))
            }

            if feedback.isSpeedBoostActive {
                SpeedBoostPill()
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                    .padding(.top, max(feedback.safeAreaInsets.top + 10, 18))
                    .allowsHitTesting(false)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
        .environment(\.layoutDirection, .leftToRight)
        .onDisappear {
            feedback.reset()
        }
    }
}

// MARK: - Landscape Gesture Calibration

private enum GestureLayout {
    static let doubleTapSideZoneFraction: CGFloat = 0.32
}

// MARK: - Feedback State

private enum SeekSide: Equatable {
    case left
    case right
}

private struct SeekFeedback: Equatable {
    let side: SeekSide
    let accumulatedSeconds: Int
    let pulseID: Int

    var formattedDelta: String {
        let magnitude = abs(accumulatedSeconds)
        return side == .left ? "-\(magnitude)s" : "+\(magnitude)s"
    }
}

private struct CenterPulseState: Equatable {
    let pulseID: Int
}

private struct CenterToastState: Equatable {
    let iconName: String
    let title: String
    let pulseID: Int
}

@MainActor
@Observable
private final class OverlayFeedbackState {
    var seekFeedback: SeekFeedback?
    var centerPulse: CenterPulseState?
    var centerToast: CenterToastState?
    var isSpeedBoostActive = false
    var safeAreaInsets = EdgeInsets()

    private var seekPulseCounter = 0
    private var centerPulseCounter = 0
    private var toastPulseCounter = 0

    private var seekHideTask: Task<Void, Never>?
    private var centerPulseHideTask: Task<Void, Never>?
    private var toastHideTask: Task<Void, Never>?

    func recordSeek(side: SeekSide, stepSeconds: Int) {
        seekHideTask?.cancel()
        seekPulseCounter += 1
        let magnitude = max(1, abs(stepSeconds))
        let signedStep = side == .left ? -magnitude : magnitude

        let nextAccumulated: Int
        if let existing = seekFeedback, existing.side == side {
            nextAccumulated = existing.accumulatedSeconds + signedStep
        } else {
            nextAccumulated = signedStep
        }

        withAnimation(.spring(response: 0.24, dampingFraction: 0.82)) {
            seekFeedback = SeekFeedback(
                side: side,
                accumulatedSeconds: nextAccumulated,
                pulseID: seekPulseCounter
            )
        }

        seekHideTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(850))
            guard !Task.isCancelled, let self else { return }
            withAnimation(.easeOut(duration: 0.22)) {
                self.seekFeedback = nil
            }
        }
    }

    func triggerCenterPulse() {
        centerPulseHideTask?.cancel()
        centerPulseCounter += 1

        withAnimation(.spring(response: 0.22, dampingFraction: 0.78)) {
            centerPulse = CenterPulseState(pulseID: centerPulseCounter)
        }

        centerPulseHideTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(650))
            guard !Task.isCancelled, let self else { return }
            withAnimation(.easeOut(duration: 0.22)) {
                self.centerPulse = nil
            }
        }
    }

    func showToast(iconName: String, title: String) {
        toastHideTask?.cancel()
        toastPulseCounter += 1

        withAnimation(.spring(response: 0.24, dampingFraction: 0.82)) {
            centerToast = CenterToastState(
                iconName: iconName,
                title: title,
                pulseID: toastPulseCounter
            )
        }

        toastHideTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(900))
            guard !Task.isCancelled, let self else { return }
            withAnimation(.easeOut(duration: 0.24)) {
                self.centerToast = nil
            }
        }
    }

    func setSpeedBoost(active: Bool) {
        guard isSpeedBoostActive != active else { return }
        withAnimation(.spring(response: 0.24, dampingFraction: 0.82)) {
            isSpeedBoostActive = active
        }
    }

    func updateSafeAreaInsets(_ insets: EdgeInsets) {
        guard insets != safeAreaInsets else { return }
        safeAreaInsets = insets
    }

    func reset() {
        seekHideTask?.cancel()
        seekHideTask = nil
        centerPulseHideTask?.cancel()
        centerPulseHideTask = nil
        toastHideTask?.cancel()
        toastHideTask = nil
        seekFeedback = nil
        centerPulse = nil
        centerToast = nil
        isSpeedBoostActive = false
    }
}

// MARK: - UIKit Gesture Capture Surface

private final class GestureCaptureView: UIView {
    var onSafeAreaInsetsChange: (@MainActor (EdgeInsets) -> Void)?
    private var lastReportedSafeInsets: EdgeInsets?

    override init(frame: CGRect) {
        super.init(frame: frame)

        backgroundColor = .clear
        isOpaque = false
        clipsToBounds = true
        isUserInteractionEnabled = true
        isMultipleTouchEnabled = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil {
            reportSafeAreaInsets()
        }
    }

    override func safeAreaInsetsDidChange() {
        super.safeAreaInsetsDidChange()
        reportSafeAreaInsets()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        reportSafeAreaInsets()
    }

    func reportSafeAreaInsets() {
        let uiInsets = window?.safeAreaInsets ?? safeAreaInsets
        let mapped = EdgeInsets(
            top: uiInsets.top,
            leading: uiInsets.left,
            bottom: uiInsets.bottom,
            trailing: uiInsets.right
        )
        guard mapped != lastReportedSafeInsets else { return }
        lastReportedSafeInsets = mapped
        Task { @MainActor [weak self] in
            self?.onSafeAreaInsetsChange?(mapped)
        }
    }
}

@MainActor
private struct GestureConfig {
    let isLocked: Bool
    let seekInterval: Int
    let feedback: OverlayFeedbackState
    let onSingleTap: () -> Void
    let onDoubleTapSeek: (Double) -> Void
    let onDoubleTapCenter: () -> Void
    let onPinchFillMode: (Bool) -> Void
    let onLongPressBoost: (Bool) -> Void
}

private struct GestureCaptureRepresentable: UIViewRepresentable {
    let config: GestureConfig

    func makeCoordinator() -> Coordinator {
        Coordinator(config: config)
    }

    func makeUIView(context: Context) -> GestureCaptureView {
        let view = GestureCaptureView(frame: .zero)
        context.coordinator.attach(to: view)
        return view
    }

    func updateUIView(_ uiView: GestureCaptureView, context: Context) {
        context.coordinator.update(config: config)
    }

    static func dismantleUIView(_ uiView: GestureCaptureView, coordinator: Coordinator) {
        coordinator.cleanup()
    }

    @MainActor
    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        private var config: GestureConfig

        private weak var captureView: GestureCaptureView?
        private weak var singleTapRecognizer: UITapGestureRecognizer?
        private weak var doubleTapRecognizer: UITapGestureRecognizer?
        private weak var pinchRecognizer: UIPinchGestureRecognizer?
        private weak var longPressRecognizer: UILongPressGestureRecognizer?

        private let lightImpact = UIImpactFeedbackGenerator(style: .light)
        private let mediumImpact = UIImpactFeedbackGenerator(style: .medium)

        private var pinchTriggeredThisGesture = false
        private var isBoostActive = false

        init(config: GestureConfig) {
            self.config = config
            super.init()
        }

        func attach(to view: GestureCaptureView) {
            captureView = view
            let feedback = config.feedback
            view.onSafeAreaInsetsChange = { [weak feedback] insets in
                feedback?.updateSafeAreaInsets(insets)
            }
            view.reportSafeAreaInsets()

            let doubleTap = UITapGestureRecognizer(target: self, action: #selector(handleDoubleTap(_:)))
            doubleTap.numberOfTapsRequired = 2
            doubleTap.numberOfTouchesRequired = 1
            doubleTap.cancelsTouchesInView = false
            doubleTap.delegate = self

            let singleTap = UITapGestureRecognizer(target: self, action: #selector(handleSingleTap(_:)))
            singleTap.numberOfTapsRequired = 1
            singleTap.numberOfTouchesRequired = 1
            singleTap.cancelsTouchesInView = false
            singleTap.delegate = self

            let pinch = UIPinchGestureRecognizer(target: self, action: #selector(handlePinch(_:)))
            pinch.cancelsTouchesInView = false
            pinch.delegate = self

            let longPress = UILongPressGestureRecognizer(target: self, action: #selector(handleLongPress(_:)))
            longPress.minimumPressDuration = 0.35
            longPress.numberOfTouchesRequired = 1
            longPress.allowableMovement = 24
            longPress.cancelsTouchesInView = false
            longPress.delegate = self

            view.addGestureRecognizer(doubleTap)
            view.addGestureRecognizer(singleTap)
            view.addGestureRecognizer(pinch)
            view.addGestureRecognizer(longPress)

            singleTapRecognizer = singleTap
            doubleTapRecognizer = doubleTap
            pinchRecognizer = pinch
            longPressRecognizer = longPress

            syncRecognizerEnabledState()
        }

        func update(config newConfig: GestureConfig) {
            let lockedChanged = config.isLocked != newConfig.isLocked
            config = newConfig

            if lockedChanged {
                syncRecognizerEnabledState()
                if config.isLocked {
                    endBoostIfActive()
                    pinchTriggeredThisGesture = false
                }
            }
        }

        func cleanup() {
            captureView?.onSafeAreaInsetsChange = nil
            endBoostIfActive()
            pinchTriggeredThisGesture = false
            config.feedback.reset()
        }

        private func syncRecognizerEnabledState() {
            let unlocked = !config.isLocked
            doubleTapRecognizer?.isEnabled = unlocked
            pinchRecognizer?.isEnabled = unlocked
            longPressRecognizer?.isEnabled = unlocked
        }

        private func endBoostIfActive() {
            guard isBoostActive else { return }
            isBoostActive = false
            config.feedback.setSpeedBoost(active: false)
            config.onLongPressBoost(false)
        }

        // MARK: - UIGestureRecognizerDelegate

        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            if gestureRecognizer === singleTapRecognizer {
                return true
            }
            return !config.isLocked
        }

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer,
            shouldRequireFailureOf otherGestureRecognizer: UIGestureRecognizer
        ) -> Bool {
            if gestureRecognizer === singleTapRecognizer && otherGestureRecognizer === doubleTapRecognizer {
                return !config.isLocked
            }
            return false
        }

        func gestureRecognizer(
            _ gestureRecognizer: UIGestureRecognizer,
            shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
        ) -> Bool {
            false
        }

        // MARK: - Gesture Actions

        @objc
        private func handleSingleTap(_ recognizer: UITapGestureRecognizer) {
            guard recognizer.state == .ended else { return }
            config.onSingleTap()
        }

        @objc
        private func handleDoubleTap(_ recognizer: UITapGestureRecognizer) {
            guard recognizer.state == .ended, let view = recognizer.view else { return }

            if config.isLocked {
                config.onSingleTap()
                return
            }

            let width = view.bounds.width
            guard width > 0 else { return }
            let fraction = recognizer.location(in: view).x / width
            let step = max(1, config.seekInterval)

            if fraction < GestureLayout.doubleTapSideZoneFraction {
                lightImpact.prepare()
                lightImpact.impactOccurred()
                config.feedback.recordSeek(side: .left, stepSeconds: step)
                config.onDoubleTapSeek(-Double(step))
            } else if fraction > (1.0 - GestureLayout.doubleTapSideZoneFraction) {
                lightImpact.prepare()
                lightImpact.impactOccurred()
                config.feedback.recordSeek(side: .right, stepSeconds: step)
                config.onDoubleTapSeek(Double(step))
            } else {
                mediumImpact.prepare()
                mediumImpact.impactOccurred()
                config.feedback.triggerCenterPulse()
                config.onDoubleTapCenter()
            }
        }

        @objc
        private func handlePinch(_ recognizer: UIPinchGestureRecognizer) {
            guard !config.isLocked else {
                pinchTriggeredThisGesture = false
                return
            }

            switch recognizer.state {
            case .began:
                pinchTriggeredThisGesture = false
                mediumImpact.prepare()
            case .changed:
                guard !pinchTriggeredThisGesture else { return }
                if recognizer.scale > 1.18 {
                    pinchTriggeredThisGesture = true
                    mediumImpact.impactOccurred()
                    config.feedback.showToast(
                        iconName: "arrow.up.left.and.arrow.down.right",
                        title: "Fill Screen"
                    )
                    config.onPinchFillMode(true)
                } else if recognizer.scale < 0.84 {
                    pinchTriggeredThisGesture = true
                    mediumImpact.impactOccurred()
                    config.feedback.showToast(
                        iconName: "arrow.down.right.and.arrow.up.left",
                        title: "Fit Original"
                    )
                    config.onPinchFillMode(false)
                }
            case .ended, .cancelled, .failed:
                pinchTriggeredThisGesture = false
            default:
                break
            }
        }

        @objc
        private func handleLongPress(_ recognizer: UILongPressGestureRecognizer) {
            switch recognizer.state {
            case .began:
                guard !config.isLocked, !isBoostActive else { return }
                isBoostActive = true
                lightImpact.prepare()
                lightImpact.impactOccurred()
                config.feedback.setSpeedBoost(active: true)
                config.onLongPressBoost(true)
            case .ended, .cancelled, .failed:
                endBoostIfActive()
            default:
                break
            }
        }
    }
}

// MARK: - Visual Feedback Overlays

private struct SeekFeedbackOverlay: View {
    let feedback: SeekFeedback
    let safeAreaInsets: EdgeInsets

    @State private var activeWaveStep = 0
    @State private var kickOffset: CGFloat = 0
    @State private var pulseScale: CGFloat = 1.0
    @State private var echoScale: CGFloat = 1.0
    @State private var echoOpacity: Double = 0.0

    var body: some View {
        GeometryReader { proxy in
            let isLeft = feedback.side == .left
            let edgeSafeInset = isLeft ? safeAreaInsets.leading : safeAreaInsets.trailing
            let targetInset = min(
                max(edgeSafeInset + 76, proxy.size.width * 0.21),
                proxy.size.width * 0.27
            )
            let centerX = isLeft ? targetInset : (proxy.size.width - targetInset)

            pillBody(isLeft: isLeft)
                .position(x: centerX, y: proxy.size.height * 0.5)
        }
        .task(id: feedback.pulseID) {
            let direction: CGFloat = feedback.side == .left ? -1 : 1

            echoScale = 1.0
            echoOpacity = 0.55
            withAnimation(.easeOut(duration: 0.36)) {
                echoScale = 1.26
                echoOpacity = 0.0
            }

            withAnimation(.spring(response: 0.16, dampingFraction: 0.72)) {
                kickOffset = direction * 10
                pulseScale = 1.06
            }

            activeWaveStep = 0
            for step in 1...3 {
                withAnimation(.easeOut(duration: 0.09)) {
                    activeWaveStep = step
                }
                if step == 2 {
                    withAnimation(.spring(response: 0.28, dampingFraction: 0.68)) {
                        kickOffset = 0
                        pulseScale = 1.0
                    }
                }
                try? await Task.sleep(for: .milliseconds(75))
                if Task.isCancelled { return }
            }

            withAnimation(.easeOut(duration: 0.16)) {
                activeWaveStep = 0
            }
        }
    }

    @ViewBuilder
    private func pillBody(isLeft: Bool) -> some View {
        HStack(spacing: 10) {
            if isLeft {
                chevronWave(isLeft: true)
                deltaLabel
            } else {
                deltaLabel
                chevronWave(isLeft: false)
            }
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 12)
        .nativeGlassSurface(in: Capsule())
        .background {
            Capsule(style: .continuous)
                .strokeBorder(LumenfinTheme.accent.opacity(0.75), lineWidth: 1.5)
                .scaleEffect(echoScale)
                .opacity(echoOpacity)
        }
        .shadow(color: Color.black.opacity(0.32), radius: 14, y: 4)
        .fixedSize()
        .scaleEffect(pulseScale)
        .offset(x: kickOffset)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("player-seek-feedback")
        .accessibilityLabel(feedback.formattedDelta)
    }

    private var deltaLabel: some View {
        Text(feedback.formattedDelta)
            .font(.system(size: 16, weight: .bold, design: .rounded))
            .monospacedDigit()
            .foregroundStyle(.white)
            .contentTransition(.numericText())
            .animation(.snappy(duration: 0.2), value: feedback.accumulatedSeconds)
    }

    @ViewBuilder
    private func chevronWave(isLeft: Bool) -> some View {
        HStack(spacing: -2) {
            ForEach(0..<3, id: \.self) { index in
                let waveIndex = isLeft ? (3 - index) : (index + 1)
                let isLeading = activeWaveStep == waveIndex
                let isTrail = activeWaveStep > 0 && activeWaveStep - 1 == waveIndex
                let nudge: CGFloat = isLeading ? (isLeft ? -2.5 : 2.5) : 0

                Image(systemName: isLeft ? "chevron.left" : "chevron.right")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(isLeading ? LumenfinTheme.accent : LumenfinTheme.fgPrimary)
                    .opacity(isLeading ? 1.0 : (isTrail ? 0.78 : 0.45))
                    .scaleEffect(isLeading ? 1.2 : 0.96)
                    .offset(x: nudge)
            }
        }
    }
}

private struct CenterPlayPausePulse: View {
    let pulseID: Int

    var body: some View {
        Image(systemName: "playpause.fill")
            .font(.system(size: 28, weight: .semibold))
            .foregroundStyle(.white)
            .symbolEffect(.bounce, value: pulseID)
            .frame(width: 76, height: 76)
            .nativeGlassSurface(in: Circle())
    }
}

private struct SpeedBoostPill: View {
    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "forward.fill")
                .font(.system(size: 13, weight: .bold))
                .foregroundStyle(LumenfinTheme.accent)
                .symbolEffect(.pulse, options: .repeating)

            Text("2.0x Speed")
                .font(.system(size: 14, weight: .semibold, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(.white)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 9)
        .nativeGlassSurface(in: Capsule())
    }
}

private struct CenterActionToast: View {
    let toast: CenterToastState

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: toast.iconName)
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(LumenfinTheme.accent)

            Text(toast.title)
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(.white)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .nativeGlassSurface(in: Capsule())
    }
}
