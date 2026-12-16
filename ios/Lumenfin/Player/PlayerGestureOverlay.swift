import AVFoundation
import MediaPlayer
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
                SeekRippleOverlay(
                    feedback: seekFeedback,
                    safeAreaInsets: feedback.safeAreaInsets
                )
                .id(seekFeedback.side)
                .ignoresSafeArea()
                .allowsHitTesting(false)
                .transition(.opacity)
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

            if let meter = feedback.verticalMeter {
                let edgeInset = meter.kind == .brightness
                    ? feedback.safeAreaInsets.leading
                    : feedback.safeAreaInsets.trailing
                VerticalMeterPill(meter: meter)
                    .id(meter.kind)
                    .frame(
                        maxWidth: .infinity,
                        maxHeight: .infinity,
                        alignment: meter.kind == .brightness ? .leading : .trailing
                    )
                    .padding(meter.kind == .brightness ? .leading : .trailing, max(edgeInset + 14, 28))
                    .allowsHitTesting(false)
                    .transition(.opacity.combined(with: .scale(scale: 0.94)))
            }
        }
        .onDisappear {
            feedback.cancelAllTasks()
        }
    }
}

// MARK: - Landscape Gesture Calibration

private enum GestureLayout {
    static let doubleTapSideZoneFraction: CGFloat = 0.32
    static let verticalSwipeEdgeFraction: CGFloat = 0.22
    static let verticalDragHeightRatio: Double = 0.55
    static let minVerticalDragSpan: Double = 140.0
    static let maxVerticalDragSpan: Double = 280.0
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

private enum VerticalMeterKind: Equatable {
    case brightness
    case volume
}

private struct VerticalMeterState: Equatable {
    let kind: VerticalMeterKind
    let value: Double

    var clampedValue: Double {
        min(max(value, 0.0), 1.0)
    }

    var percentageText: String {
        "\(Int((clampedValue * 100.0).rounded()))%"
    }

    var iconName: String {
        switch kind {
        case .brightness:
            return "sun.max.fill"
        case .volume:
            return clampedValue <= 0.005 ? "speaker.slash.fill" : "speaker.wave.2.fill"
        }
    }
}

@MainActor
@Observable
private final class OverlayFeedbackState {
    var seekFeedback: SeekFeedback?
    var centerPulse: CenterPulseState?
    var centerToast: CenterToastState?
    var isSpeedBoostActive = false
    var verticalMeter: VerticalMeterState?
    var safeAreaInsets = EdgeInsets()

    private var seekPulseCounter = 0
    private var centerPulseCounter = 0
    private var toastPulseCounter = 0

    private var seekHideTask: Task<Void, Never>?
    private var centerPulseHideTask: Task<Void, Never>?
    private var toastHideTask: Task<Void, Never>?
    private var meterHideTask: Task<Void, Never>?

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

        withAnimation(.easeOut(duration: 0.14)) {
            seekFeedback = SeekFeedback(
                side: side,
                accumulatedSeconds: nextAccumulated,
                pulseID: seekPulseCounter
            )
        }

        seekHideTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(850))
            guard !Task.isCancelled, let self else { return }
            withAnimation(.easeOut(duration: 0.24)) {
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

    func updateMeter(kind: VerticalMeterKind, value: Double) {
        meterHideTask?.cancel()
        let next = VerticalMeterState(kind: kind, value: min(max(value, 0.0), 1.0))
        if verticalMeter == nil {
            withAnimation(.easeOut(duration: 0.16)) {
                verticalMeter = next
            }
        } else {
            verticalMeter = next
        }
    }

    func scheduleMeterHide() {
        meterHideTask?.cancel()
        meterHideTask = Task { [weak self] in
            try? await Task.sleep(for: .milliseconds(900))
            guard !Task.isCancelled, let self else { return }
            withAnimation(.easeOut(duration: 0.24)) {
                self.verticalMeter = nil
            }
        }
    }

    func updateSafeAreaInsets(_ insets: EdgeInsets) {
        guard insets != safeAreaInsets else { return }
        safeAreaInsets = insets
    }

    func cancelAllTasks() {
        seekHideTask?.cancel()
        seekHideTask = nil
        centerPulseHideTask?.cancel()
        centerPulseHideTask = nil
        toastHideTask?.cancel()
        toastHideTask = nil
        meterHideTask?.cancel()
        meterHideTask = nil
    }
}

// MARK: - UIKit Gesture Capture Surface

private final class GestureCaptureView: UIView {
    let volumeView: MPVolumeView
    var onSafeAreaInsetsChange: (@MainActor (EdgeInsets) -> Void)?
    private var lastReportedSafeInsets: EdgeInsets?

    override init(frame: CGRect) {
        let hiddenVolume = MPVolumeView(frame: CGRect(x: -2000, y: -2000, width: 120, height: 32))
        hiddenVolume.alpha = 0.01
        hiddenVolume.isUserInteractionEnabled = false
        hiddenVolume.isAccessibilityElement = false
        hiddenVolume.accessibilityElementsHidden = true
        self.volumeView = hiddenVolume

        super.init(frame: frame)

        backgroundColor = .clear
        isOpaque = false
        clipsToBounds = true
        isUserInteractionEnabled = true
        isMultipleTouchEnabled = true
        addSubview(hiddenVolume)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil {
            volumeView.layoutIfNeeded()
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
        let isRTL = effectiveUserInterfaceLayoutDirection == .rightToLeft
        let leading = isRTL ? uiInsets.right : uiInsets.left
        let trailing = isRTL ? uiInsets.left : uiInsets.right
        let mapped = EdgeInsets(
            top: uiInsets.top,
            leading: leading,
            bottom: uiInsets.bottom,
            trailing: trailing
        )
        guard mapped != lastReportedSafeInsets else { return }
        lastReportedSafeInsets = mapped
        Task { @MainActor [weak self] in
            self?.onSafeAreaInsetsChange?(mapped)
        }
    }

    func findVolumeSlider() -> UISlider? {
        Self.searchVolumeSlider(in: volumeView)
    }

    private static func searchVolumeSlider(in root: UIView) -> UISlider? {
        for subview in root.subviews {
            if let slider = subview as? UISlider {
                return slider
            }
            if let nested = searchVolumeSlider(in: subview) {
                return nested
            }
        }
        return nil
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
        private weak var verticalPanRecognizer: UIPanGestureRecognizer?

        private let lightImpact = UIImpactFeedbackGenerator(style: .light)
        private let mediumImpact = UIImpactFeedbackGenerator(style: .medium)
        private let softImpact = UIImpactFeedbackGenerator(style: .soft)

        private var pinchTriggeredThisGesture = false
        private var isBoostActive = false

        private var activePanKind: VerticalMeterKind?
        private var panStartValue: Double = 0.5
        private var hitPanBoundary = false
        private var fallbackBrightness: Double = 0.5
        private var fallbackVolume: Double?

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

            let verticalPan = UIPanGestureRecognizer(target: self, action: #selector(handleVerticalPan(_:)))
            verticalPan.minimumNumberOfTouches = 1
            verticalPan.maximumNumberOfTouches = 1
            verticalPan.cancelsTouchesInView = false
            verticalPan.delegate = self

            view.addGestureRecognizer(doubleTap)
            view.addGestureRecognizer(singleTap)
            view.addGestureRecognizer(pinch)
            view.addGestureRecognizer(longPress)
            view.addGestureRecognizer(verticalPan)

            singleTapRecognizer = singleTap
            doubleTapRecognizer = doubleTap
            pinchRecognizer = pinch
            longPressRecognizer = longPress
            verticalPanRecognizer = verticalPan

            syncRecognizerEnabledState()
        }

        func update(config newConfig: GestureConfig) {
            let lockedChanged = config.isLocked != newConfig.isLocked
            config = newConfig

            if lockedChanged {
                syncRecognizerEnabledState()
                if config.isLocked {
                    endBoostIfActive()
                    endPanIfActive()
                    pinchTriggeredThisGesture = false
                }
            }
        }

        func cleanup() {
            captureView?.onSafeAreaInsetsChange = nil
            endBoostIfActive()
            activePanKind = nil
            pinchTriggeredThisGesture = false
            config.feedback.cancelAllTasks()
        }

        private func syncRecognizerEnabledState() {
            let unlocked = !config.isLocked
            doubleTapRecognizer?.isEnabled = unlocked
            pinchRecognizer?.isEnabled = unlocked
            longPressRecognizer?.isEnabled = unlocked
            verticalPanRecognizer?.isEnabled = unlocked
        }

        private func endBoostIfActive() {
            guard isBoostActive else { return }
            isBoostActive = false
            config.feedback.setSpeedBoost(active: false)
            config.onLongPressBoost(false)
        }

        private func endPanIfActive() {
            guard activePanKind != nil else { return }
            activePanKind = nil
            hitPanBoundary = false
            config.feedback.scheduleMeterHide()
        }

        // MARK: - UIGestureRecognizerDelegate

        func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
            if gestureRecognizer === singleTapRecognizer {
                return true
            }

            guard !config.isLocked else { return false }

            if gestureRecognizer === verticalPanRecognizer,
               let pan = gestureRecognizer as? UIPanGestureRecognizer,
               let view = pan.view,
               view.bounds.width > 0
            {
                let velocity = pan.velocity(in: view)
                guard abs(velocity.y) > abs(velocity.x) * 1.4 else {
                    return false
                }
                let currentLocation = pan.location(in: view)
                let translation = pan.translation(in: view)
                let startX = currentLocation.x - translation.x
                let fraction = startX / view.bounds.width
                return fraction <= GestureLayout.verticalSwipeEdgeFraction
                    || fraction >= (1.0 - GestureLayout.verticalSwipeEdgeFraction)
            }

            return true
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

        @objc
        private func handleVerticalPan(_ recognizer: UIPanGestureRecognizer) {
            guard let view = captureView, view.bounds.width > 0 else {
                endPanIfActive()
                return
            }

            if config.isLocked {
                endPanIfActive()
                return
            }

            switch recognizer.state {
            case .began:
                let location = recognizer.location(in: view)
                let translation = recognizer.translation(in: view)
                let startX = location.x - translation.x
                let fraction = startX / view.bounds.width

                let kind: VerticalMeterKind
                if fraction <= GestureLayout.verticalSwipeEdgeFraction {
                    kind = .brightness
                    panStartValue = currentBrightness(in: view)
                } else if fraction >= (1.0 - GestureLayout.verticalSwipeEdgeFraction) {
                    kind = .volume
                    panStartValue = currentVolume(in: view)
                } else {
                    return
                }

                activePanKind = kind
                hitPanBoundary = false
                softImpact.prepare()
                recognizer.setTranslation(.zero, in: view)
                config.feedback.updateMeter(kind: kind, value: panStartValue)

            case .changed:
                guard let kind = activePanKind else { return }
                let translationY = Double(recognizer.translation(in: view).y)
                let dragSpan = max(
                    GestureLayout.minVerticalDragSpan,
                    min(
                        Double(view.bounds.height) * GestureLayout.verticalDragHeightRatio,
                        GestureLayout.maxVerticalDragSpan
                    )
                )
                let rawValue = panStartValue - (translationY / dragSpan)
                let clamped = min(max(rawValue, 0.0), 1.0)

                if clamped <= 0.0 || clamped >= 1.0 {
                    if !hitPanBoundary {
                        hitPanBoundary = true
                        softImpact.impactOccurred(intensity: 0.7)
                    }
                } else {
                    hitPanBoundary = false
                }

                switch kind {
                case .brightness:
                    applyBrightness(clamped, in: view)
                case .volume:
                    applyVolume(clamped, in: view)
                }

                config.feedback.updateMeter(kind: kind, value: clamped)

            case .ended, .cancelled, .failed:
                endPanIfActive()

            default:
                break
            }
        }

        // MARK: - Brightness & Volume Helpers

        private func currentBrightness(in view: GestureCaptureView) -> Double {
            if let screen = view.window?.windowScene?.screen {
                let brightness = min(max(Double(screen.brightness), 0.0), 1.0)
                fallbackBrightness = brightness
                return brightness
            }
            return fallbackBrightness
        }

        private func applyBrightness(_ value: Double, in view: GestureCaptureView) {
            let clamped = min(max(value, 0.0), 1.0)
            fallbackBrightness = clamped
            if let screen = view.window?.windowScene?.screen {
                screen.brightness = CGFloat(clamped)
            }
        }

        private func currentVolume(in view: GestureCaptureView) -> Double {
            let systemVolume = min(max(Double(AVAudioSession.sharedInstance().outputVolume), 0.0), 1.0)
            if view.findVolumeSlider() != nil {
                fallbackVolume = systemVolume
                return systemVolume
            }
            if let fallbackVolume {
                return fallbackVolume
            }
            fallbackVolume = systemVolume
            return systemVolume
        }

        private func applyVolume(_ value: Double, in view: GestureCaptureView) {
            let clamped = min(max(value, 0.0), 1.0)
            fallbackVolume = clamped
            if let slider = view.findVolumeSlider() {
                slider.setValue(Float(clamped), animated: false)
                slider.sendActions(for: .touchUpInside)
            }
        }
    }
}

// MARK: - Visual Feedback Overlays

private struct SeekRippleArcShape: Shape {
    let side: SeekSide

    func path(in rect: CGRect) -> Path {
        var path = Path()
        let curveDepth = min(rect.width * 0.26, 68)

        switch side {
        case .left:
            path.move(to: CGPoint(x: rect.minX, y: rect.minY))
            path.addLine(to: CGPoint(x: rect.maxX - curveDepth, y: rect.minY))
            path.addQuadCurve(
                to: CGPoint(x: rect.maxX - curveDepth, y: rect.maxY),
                control: CGPoint(x: rect.maxX + curveDepth * 0.5, y: rect.midY)
            )
            path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY))
            path.closeSubpath()

        case .right:
            path.move(to: CGPoint(x: rect.maxX, y: rect.minY))
            path.addLine(to: CGPoint(x: rect.minX + curveDepth, y: rect.minY))
            path.addQuadCurve(
                to: CGPoint(x: rect.minX + curveDepth, y: rect.maxY),
                control: CGPoint(x: rect.minX - curveDepth * 0.5, y: rect.midY)
            )
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY))
            path.closeSubpath()
        }

        return path
    }
}

private struct SeekRippleOverlay: View {
    let feedback: SeekFeedback
    let safeAreaInsets: EdgeInsets

    @State private var activeWaveStep = 0

    var body: some View {
        GeometryReader { proxy in
            let overlayWidth = min(max(160, proxy.size.width * 0.34), 320)
            let isLeft = feedback.side == .left
            let edgeSafeInset = isLeft ? safeAreaInsets.leading : safeAreaInsets.trailing

            HStack(spacing: 0) {
                if !isLeft {
                    Spacer(minLength: 0)
                }

                ZStack {
                    SeekRippleArcShape(side: feedback.side)
                        .fill(
                            LinearGradient(
                                colors: [
                                    Color.black.opacity(0.62),
                                    Color(hex: 0x181526, alpha: 0.44)
                                ],
                                startPoint: isLeft ? .leading : .trailing,
                                endPoint: isLeft ? .trailing : .leading
                            )
                        )
                        .overlay(
                            SeekRippleArcShape(side: feedback.side)
                                .stroke(LumenfinTheme.borderSubtle, lineWidth: 1)
                        )

                    VStack(spacing: 10) {
                        HStack(spacing: 6) {
                            if isLeft {
                                chevronCluster(isLeft: true)
                                Image(systemName: "gobackward")
                                    .font(.system(size: 20, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.fgPrimary)
                                    .symbolEffect(.bounce, value: feedback.pulseID)
                            } else {
                                Image(systemName: "goforward")
                                    .font(.system(size: 20, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.fgPrimary)
                                    .symbolEffect(.bounce, value: feedback.pulseID)
                                chevronCluster(isLeft: false)
                            }
                        }

                        Text(feedback.formattedDelta)
                            .font(.system(size: 19, weight: .bold, design: .monospaced))
                            .monospacedDigit()
                            .foregroundStyle(.white)
                            .contentTransition(.numericText())
                    }
                    .padding(isLeft ? .leading : .trailing, max(edgeSafeInset, 12))
                    .padding(isLeft ? .trailing : .leading, 22)
                }
                .frame(width: overlayWidth, height: proxy.size.height)

                if isLeft {
                    Spacer(minLength: 0)
                }
            }
        }
        .task(id: feedback.pulseID) {
            activeWaveStep = 0
            for step in 1...3 {
                withAnimation(.easeOut(duration: 0.11)) {
                    activeWaveStep = step
                }
                try? await Task.sleep(for: .milliseconds(90))
                if Task.isCancelled { return }
            }
            withAnimation(.easeOut(duration: 0.18)) {
                activeWaveStep = 0
            }
        }
    }

    @ViewBuilder
    private func chevronCluster(isLeft: Bool) -> some View {
        HStack(spacing: -2) {
            ForEach(0..<3, id: \.self) { index in
                let waveIndex = isLeft ? (3 - index) : (index + 1)
                let isLit = activeWaveStep == waveIndex
                Image(systemName: isLeft ? "chevron.left" : "chevron.right")
                    .font(.system(size: 14, weight: .bold))
                    .foregroundStyle(isLit ? LumenfinTheme.accent : LumenfinTheme.fgPrimary)
                    .opacity(isLit ? 1.0 : 0.42)
                    .scaleEffect(isLit ? 1.15 : 0.96)
            }
        }
    }
}

private struct CenterPlayPausePulse: View {
    let pulseID: Int

    var body: some View {
        ZStack {
            Circle()
                .fill(LumenfinTheme.glassPanelGradient)
                .frame(width: 76, height: 76)
                .overlay(
                    Circle()
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.45), radius: 16, y: 6)

            Image(systemName: "playpause.fill")
                .font(.system(size: 28, weight: .semibold))
                .foregroundStyle(.white)
                .symbolEffect(.bounce, value: pulseID)
        }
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
        .background(
            Capsule()
                .fill(LumenfinTheme.glassPanelGradient)
                .overlay(
                    Capsule()
                        .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                )
                .shadow(color: LumenfinTheme.accent.opacity(0.28), radius: 14, y: 4)
        )
    }
}

private struct VerticalMeterPill: View {
    let meter: VerticalMeterState

    private let trackHeight: CGFloat = 116

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: meter.iconName)
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(.white)
                .frame(height: 18)

            ZStack(alignment: .bottom) {
                Capsule()
                    .fill(LumenfinTheme.progressTrack)
                    .frame(width: 6, height: trackHeight)

                if meter.clampedValue > 0.005 {
                    Capsule()
                        .fill(
                            LinearGradient(
                                colors: [.white, LumenfinTheme.accent],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                        )
                        .frame(
                            width: 6,
                            height: max(6, trackHeight * CGFloat(meter.clampedValue))
                        )
                }
            }
            .clipShape(Capsule())

            Text(meter.percentageText)
                .font(.system(size: 11, weight: .semibold, design: .rounded))
                .monospacedDigit()
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .frame(minWidth: 32)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 14)
        .background(
            RoundedRectangle(cornerRadius: 24, style: .continuous)
                .fill(LumenfinTheme.glassPanelGradient)
                .overlay(
                    RoundedRectangle(cornerRadius: 24, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.45), radius: 14, y: 6)
        )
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
        .background(
            Capsule()
                .fill(LumenfinTheme.glassPanelGradient)
                .overlay(
                    Capsule()
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.45), radius: 14, y: 6)
        )
    }
}
