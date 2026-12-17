import SwiftUI
import UIKit

public struct PlayerView: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    private let session: PlaybackSession

    private enum ActiveSheet: Identifiable, Hashable {
        case tracks(PlayerTracksTab)
        case settings
        case episodes(PlayerEpisodesTab)

        var id: String {
            switch self {
            case .tracks(let tab): return "tracks-\(tab.rawValue)"
            case .settings: return "settings"
            case .episodes(let tab): return "episodes-\(tab.rawValue)"
            }
        }
    }

    private struct ViewportMetrics: Equatable, Sendable {
        let size: CGSize
        let safeAreaInsets: EdgeInsets

        static let initial = ViewportMetrics(
            size: CGSize(width: 900, height: 420),
            safeAreaInsets: EdgeInsets()
        )
    }

    @State private var controller = UnifiedPlayerController()
    @State private var showControls = true
    @State private var isLocked = false
    @State private var showTelemetry = false
    @State private var activeSheet: ActiveSheet?
    @State private var isScrubbing = false
    @State private var scrubTime: Double = 0
    @State private var hideControlsTask: Task<Void, Never>?
    @State private var isLoadingNextEpisode = false
    @State private var nextEpisodeError: String?
    @State private var dismissedNextEpisodePopup = false
    @State private var didTriggerAutoplayNext = false
    @State private var showTotalDuration = false
    @State private var copiedURL = false
    @State private var didStopController = false
    @State private var viewportMetrics = ViewportMetrics.initial

    private let quickSpeedPresets: [Float] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5]

    public init(session: PlaybackSession) {
        self.session = session
    }

    private var nextEpisode: VideoEpisode? {
        store.nextEpisode(for: session.meta, after: session.episode)
    }

    private var isSeriesPlayback: Bool {
        session.meta.isSeries || session.episode != nil || !session.meta.videos.isEmpty
    }

    private var isBufferingIndicatorVisible: Bool {
        (controller.isBuffering || controller.isPausedForCache) && !controller.hasError
    }

    private var isTelemetryVisible: Bool {
        (showTelemetry || store.verifyShowTelemetry) && !controller.hasError
    }

    private var isHUDVisible: Bool {
        !controller.hasError && !isLocked && showControls && activeSheet == nil
    }

    private var upNextWindowSeconds: Double {
        Double(max(15, store.nextVideoCountdownSecs))
    }

    private var upNextCountdownSeconds: Int {
        guard !controller.didEndPlayback, controller.duration.isFinite, controller.currentTime.isFinite else {
            return 0
        }
        return max(0, Int(ceil(controller.duration - controller.currentTime)))
    }

    private var isNextEpisodePopupVisible: Bool {
        guard nextEpisode != nil,
              !dismissedNextEpisodePopup,
              !controller.hasError,
              activeSheet == nil,
              !isLocked else {
            return false
        }
        if controller.didEndPlayback {
            return true
        }
        let window = upNextWindowSeconds
        return controller.duration > max(window, 20)
            && controller.currentTime > 0
            && (controller.duration - controller.currentTime) <= window
    }

    private var alternateEngine: InternalPlayerEngine {
        controller.activeEngine == .ksPlayer ? .avPlayer : .ksPlayer
    }

    private var displayedTime: Double {
        isScrubbing ? scrubTime : controller.currentTime
    }

    private var resolvedDrawerWidth: CGFloat {
        let insets = viewportMetrics.safeAreaInsets
        let fullWidth = viewportMetrics.size.width + insets.leading + insets.trailing
        let target: CGFloat = insets.trailing > 0
            ? min(380, max(365, 326 + insets.trailing))
            : 365
        return min(target, max(300, fullWidth - 56))
    }

    private var selectedAudioPillTitle: String {
        guard let selectedId = controller.selectedAudioTrackId,
              let track = controller.audioTracks.first(where: { $0.id == selectedId }) else {
            return "Audio"
        }
        let lang = PlayerTrack.formatLanguage(track.language)
        if !lang.isEmpty {
            return compactPillTitle(lang, fallback: "Audio")
        }
        return compactPillTitle(track.title, fallback: "Audio")
    }

    private var selectedSubtitlePillTitle: String {
        guard let selectedId = controller.selectedSubtitleTrackId,
              let track = controller.subtitleTracks.first(where: { $0.id == selectedId }) else {
            return "Subtitles"
        }
        let lang = PlayerTrack.formatLanguage(track.language)
        if !lang.isEmpty {
            return compactPillTitle(lang, fallback: "Subtitles")
        }
        return compactPillTitle(track.displayName, fallback: "Subtitles")
    }

    private func compactPillTitle(_ raw: String, fallback: String, maxLength: Int = 16) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return fallback }
        guard trimmed.count > maxLength else { return trimmed }
        return String(trimmed.prefix(maxLength - 1)).trimmingCharacters(in: .whitespaces) + "…"
    }

    private var speedPillTitle: String {
        let activeRate: Float = controller.isBoostedSpeed ? 2.0 : controller.playbackRate
        return formatRate(activeRate)
    }

    private var isNonDefaultSpeed: Bool {
        abs(controller.playbackRate - 1.0) > 0.01 || controller.isBoostedSpeed
    }

    private var episodeSubtitleLine: String? {
        if let episode = session.episode {
            let code = episode.shortCode
            let title = episode.title.trimmingCharacters(in: .whitespacesAndNewlines)
            if !code.isEmpty && !title.isEmpty {
                return "\(code) · \(title)"
            }
            if !code.isEmpty {
                return code
            }
            if !title.isEmpty {
                return title
            }
        }
        let addon = session.stream.addonName.trimmingCharacters(in: .whitespacesAndNewlines)
        return addon.isEmpty ? nil : addon
    }

    private var liveQualityBadge: (text: String, highlighted: Bool)? {
        var parts: [String] = []
        var highlighted = false

        if let quality = controller.telemetry.qualityBadge {
            parts.append(quality)
            if quality == "4K" {
                highlighted = true
            }
        }
        if controller.telemetry.hdrActive {
            parts.append("EDR")
            highlighted = true
        } else if controller.telemetry.isHDRSource {
            parts.append("HDR")
            highlighted = true
        }

        if parts.isEmpty {
            for badge in session.stream.qualityBadges {
                if ["4K", "1080p", "720p", "DV", "HDR10+", "HDR"].contains(badge) {
                    parts.append(badge)
                    if ["4K", "DV", "HDR10+", "HDR"].contains(badge) {
                        highlighted = true
                    }
                }
            }
        }

        guard !parts.isEmpty else { return nil }
        return (parts.prefix(2).joined(separator: " · "), highlighted)
    }

    public var body: some View {
        ZStack {
            // Safe-area & viewport observer (non-ignoring so safeAreaInsets are always real)
            Color.clear
                .allowsHitTesting(false)
                .onGeometryChange(for: ViewportMetrics.self) { proxy in
                    ViewportMetrics(size: proxy.size, safeAreaInsets: proxy.safeAreaInsets)
                } action: { metrics in
                    viewportMetrics = metrics
                }

            // Layer 0: True OLED black backdrop
            LumenfinTheme.pureBlack
                .ignoresSafeArea()

            // Layer 1: Unified hardware-accelerated video surface (KSPlayer / AVPlayer)
            PlayerVideoSurface(controller: controller)
                .ignoresSafeArea()
                .allowsHitTesting(false)

            // Layer 1.5: Native styled subtitle overlay
            PlayerSubtitleOverlay(
                lines: controller.activeSubtitleLines,
                attributedLines: controller.ksController.activeSubtitleAttributedLines,
                image: controller.activeSubtitleImage,
                appearance: store.subtitleAppearance,
                backgroundColor: store.subtitleBackgroundColor,
                outlineColor: store.subtitleOutlineColor,
                assStyling: store.assStyling,
                subtitleScale: 1.0,
                subtitleOffset: 95,
                isHUDVisible: isHUDVisible
            )
            .allowsHitTesting(false)

            // Layer 2: Full-screen landscape gesture layer
            PlayerGestureOverlay(
                isLocked: isLocked,
                seekInterval: store.seekIntervalSeconds,
                onSingleTap: {
                    toggleControls()
                },
                onDoubleTapSeek: { delta in
                    controller.seek(by: delta)
                    persistProgress(immediateSync: false)
                    if showControls {
                        scheduleControlsHide()
                    }
                },
                onDoubleTapCenter: {
                    togglePlayPauseAndPersist()
                },
                onPinchFillMode: { shouldFill in
                    let mode: VideoFillMode = shouldFill ? .fill : .fit
                    store.videoFillMode = mode
                    controller.setFillMode(mode)
                },
                onLongPressBoost: { active in
                    controller.setTemporaryBoostRate(active)
                }
            )
            .ignoresSafeArea()

            // Layer 3: Quality telemetry inspector card (interactive copy button when HUD visible)
            if isTelemetryVisible {
                telemetryOverlay
                    .allowsHitTesting(isHUDVisible)
                    .transition(.opacity)
            }

            // Layer 4: Buffering / caching spinner when HUD center button is not shown
            if isBufferingIndicatorVisible && (!isHUDVisible) {
                ProgressView()
                    .progressViewStyle(.circular)
                    .tint(.white)
                    .scaleEffect(1.3)
                    .padding(20)
                    .background(
                        Circle()
                            .fill(.ultraThinMaterial)
                            .overlay(Circle().fill(LumenfinTheme.overlayPanel))
                            .overlay(
                                Circle()
                                    .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                            )
                            .shadow(color: Color.black.opacity(0.45), radius: 12, y: 4)
                    )
                    .allowsHitTesting(false)
                    .transition(.opacity)
            }

            // Layer 5: Lock indicator OR full landscape frosted-glass HUD (hidden while drawer is open)
            if !controller.hasError && activeSheet == nil {
                if isLocked {
                    if showControls {
                        lockedUnlockOverlay
                            .transition(.opacity.combined(with: .scale(scale: 0.94)))
                    }
                } else if showControls {
                    hudOverlay
                        .transition(.opacity)
                }
            }

            // Layer 5.5: Stremio "Up Next" floating glass popup card
            ZStack {
                if isNextEpisodePopupVisible, let next = nextEpisode {
                    nextEpisodePopupOverlay(for: next)
                        .transition(.move(edge: .trailing).combined(with: .opacity))
                }
            }
            .animation(.spring(response: 0.30, dampingFraction: 0.86), value: isNextEpisodePopupVisible)

            // Layer 6: Playback error recovery card
            if controller.hasError {
                errorOverlayCard
                    .transition(.opacity.combined(with: .scale(scale: 0.96)))
            }

            // Layer 7: Right-side frosted-glass slide-over drawer (keeps video visible on the left)
            ZStack(alignment: .trailing) {
                if activeSheet != nil {
                    Color.black.opacity(0.38)
                        .contentShape(Rectangle())
                        .onTapGesture {
                            closeDrawer()
                        }
                        .transition(.opacity)
                        .zIndex(1)
                }

                if let sheet = activeSheet {
                    sideDrawerContent(for: sheet)
                        .frame(width: resolvedDrawerWidth)
                        .frame(maxHeight: .infinity)
                        .transition(.move(edge: .trailing).combined(with: .opacity))
                        .zIndex(2)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .trailing)
            .ignoresSafeArea()
            .allowsHitTesting(activeSheet != nil)
            .animation(.spring(response: 0.32, dampingFraction: 0.86), value: activeSheet)
        }
        .statusBarHidden(true)
        .persistentSystemOverlays(.hidden)
        .onAppear {
            OrientationManager.shared.lock(.landscape)
            startSession(session)
        }
        .onChange(of: session.id) { _, _ in
            OrientationManager.shared.lock(.landscape)
            startSession(session)
        }
        .onChange(of: controller.isPlaying) { _, isPlaying in
            if isPlaying {
                scheduleControlsHide()
            } else {
                hideControlsTask?.cancel()
                if !didStopController && !controller.didEndPlayback {
                    persistProgress(immediateSync: true)
                }
            }
        }
        .onChange(of: controller.didEndPlayback) { _, didEnd in
            if didEnd {
                hideControlsTask?.cancel()
                withAnimation(.easeInOut(duration: 0.22)) {
                    showControls = true
                }
                if store.autoplayNextEpisode,
                   let next = nextEpisode,
                   !dismissedNextEpisodePopup,
                   !didTriggerAutoplayNext,
                   !isLoadingNextEpisode {
                    didTriggerAutoplayNext = true
                    Task {
                        let error = await switchToEpisode(next)
                        if let error {
                            nextEpisodeError = error
                        }
                    }
                }
            }
        }
        .onChange(of: activeSheet) { _, sheet in
            if sheet != nil {
                hideControlsTask?.cancel()
            } else {
                scheduleControlsHide()
            }
        }
        .onDisappear {
            hideControlsTask?.cancel()
            if !didStopController {
                if !controller.didEndPlayback {
                    persistProgress(immediateSync: true)
                }
                controller.stop()
                didStopController = true
            }
            if store.activePlayback == nil || store.activePlayback?.id == session.id {
                OrientationManager.shared.lock(.portrait)
            }
        }
    }

    // MARK: - Telemetry Overlay

    private var telemetryOverlay: some View {
        GeometryReader { proxy in
            let hInset = max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing, 24)
            let leadingPad = max(0, hInset - proxy.safeAreaInsets.leading)

            VStack {
                HStack {
                    VStack(alignment: .leading, spacing: 5) {
                        PlayerTelemetryOverlay(
                            telemetry: controller.telemetry,
                            snapshot: controller.ksController.telemetrySnapshot,
                            engineTitle: controller.activeEngine.title,
                            streamLabel: session.stream.label,
                            allowCopyButton: isHUDVisible
                        )
                        engineTelemetryBadge
                            .allowsHitTesting(false)
                    }
                    .padding(.leading, leadingPad)
                    .padding(.top, isHUDVisible ? 64 : 16)
                    Spacer()
                }
                Spacer()
            }
            .animation(.easeInOut(duration: 0.22), value: isHUDVisible)
        }
    }

    private var engineTelemetryBadge: some View {
        let shortTag = controller.activeEngine == .ksPlayer ? "KS" : "AV"
        return HStack(spacing: 6) {
            Text(shortTag)
                .font(.system(size: 9, weight: .bold, design: .monospaced))
                .foregroundStyle(LumenfinTheme.accent)
                .padding(.horizontal, 5)
                .padding(.vertical, 2)
                .background(
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.accentSoft)
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                        )
                )

            Text(controller.activeEngine.title)
                .font(.system(size: 10, weight: .semibold, design: .monospaced))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .lineLimit(1)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .background(
            Capsule(style: .continuous)
                .fill(.ultraThinMaterial)
                .overlay(Capsule(style: .continuous).fill(LumenfinTheme.overlayPanel))
                .overlay(Capsule(style: .continuous).strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1))
        )
    }

    // MARK: - Side Drawer Content

    @ViewBuilder
    private func sideDrawerContent(for sheet: ActiveSheet) -> some View {
        let trailingSafe = viewportMetrics.safeAreaInsets.trailing
        let bottomSafe = viewportMetrics.safeAreaInsets.bottom

        switch sheet {
        case .tracks(let initialTab):
            PlayerTracksSheet(
                controller: controller,
                session: session,
                initialTab: initialTab,
                trailingSafeInset: trailingSafe,
                bottomSafeInset: bottomSafe,
                onClose: {
                    closeDrawer()
                }
            )
        case .settings:
            PlayerSettingsSheet(
                controller: controller,
                session: session,
                showTelemetry: $showTelemetry,
                copiedURL: copiedURL,
                trailingSafeInset: trailingSafe,
                bottomSafeInset: bottomSafe,
                onOpenExternalPlayer: { player in
                    openInExternalPlayer(player)
                },
                onCopyStreamURL: {
                    copyStreamURL()
                },
                onClose: {
                    closeDrawer()
                }
            )
        case .episodes(let initialTab):
            PlayerEpisodesSheet(
                session: session,
                initialTab: initialTab,
                trailingSafeInset: trailingSafe,
                bottomSafeInset: bottomSafe,
                onClose: {
                    closeDrawer()
                },
                onSelectEpisode: { episode in
                    await switchToEpisode(episode)
                },
                onSelectStream: { chosenStream in
                    switchToStream(chosenStream)
                }
            )
        }
    }

    // MARK: - Lock Overlay

    private var lockedUnlockOverlay: some View {
        GeometryReader { proxy in
            let bottomInset = max(proxy.safeAreaInsets.bottom, 14)
            let bottomPad = max(0, bottomInset - proxy.safeAreaInsets.bottom)

            VStack {
                Spacer()
                Button {
                    withAnimation(.spring(response: 0.28, dampingFraction: 0.84)) {
                        isLocked = false
                        showControls = true
                    }
                    scheduleControlsHide()
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "lock.fill")
                            .font(.system(size: 13.5, weight: .bold))
                            .foregroundStyle(LumenfinTheme.accent)
                        Text("Unlock")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                    }
                    .padding(.horizontal, 18)
                    .padding(.vertical, 10)
                    .background(
                        Capsule(style: .continuous)
                            .fill(.ultraThinMaterial)
                            .overlay(
                                Capsule(style: .continuous)
                                    .fill(LumenfinTheme.overlayPanel)
                            )
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                            )
                            .shadow(color: Color.black.opacity(0.5), radius: 14, y: 4)
                    )
                }
                .buttonStyle(.plain)
                .padding(.bottom, bottomPad + 10)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    // MARK: - Full Landscape HUD Overlay

    private var hudOverlay: some View {
        ZStack {
            // Full-bleed edge-to-edge scrims behind Dynamic Island and Home Indicator
            Color.black.opacity(0.22)
                .ignoresSafeArea()
                .allowsHitTesting(false)

            VStack(spacing: 0) {
                LumenfinTheme.heroTopScrim
                    .frame(height: 110)
                Spacer(minLength: 0)
                LumenfinTheme.cardBottomScrim
                    .frame(height: 152)
            }
            .ignoresSafeArea()
            .allowsHitTesting(false)

            // Symmetric landscape safe-area HUD layout
            GeometryReader { proxy in
                let hInset = max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing, 24)
                let bottomInset = max(proxy.safeAreaInsets.bottom, 14)
                let leadingPad = max(0, hInset - proxy.safeAreaInsets.leading)
                let trailingPad = max(0, hInset - proxy.safeAreaInsets.trailing)
                let bottomPad = max(0, bottomInset - proxy.safeAreaInsets.bottom)

                VStack(spacing: 0) {
                    topBar
                        .padding(.leading, leadingPad)
                        .padding(.trailing, trailingPad)
                        .padding(.top, 14)

                    Spacer(minLength: 8)

                    centerControls

                    Spacer(minLength: 8)

                    bottomBar
                        .padding(.leading, leadingPad)
                        .padding(.trailing, trailingPad)
                        .padding(.bottom, bottomPad)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private var topBar: some View {
        HStack(spacing: 10) {
            hudIconButton(systemImage: "chevron.left", accessibilityLabel: "Close Player") {
                closePlayer()
            }

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 8) {
                    Text(session.meta.name)
                        .font(.system(size: 16, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)

                    if let quality = liveQualityBadge {
                        Text(quality.text)
                            .font(.system(size: 10, weight: .bold))
                            .foregroundStyle(quality.highlighted ? LumenfinTheme.accent : LumenfinTheme.fgPrimary)
                            .fixedSize()
                            .padding(.horizontal, 7)
                            .padding(.vertical, 3)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(quality.highlighted ? LumenfinTheme.accentSoft : LumenfinTheme.overlayBadge)
                                    .overlay(
                                        Capsule(style: .continuous)
                                            .strokeBorder(
                                                quality.highlighted ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                                lineWidth: 1
                                            )
                                    )
                            )
                    }
                }

                if let subtitle = episodeSubtitleLine {
                    Text(subtitle)
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            HStack(spacing: 7) {
                if store.showPlayerClock {
                    wallClockPill
                }

                if controller.isPipSupported {
                    hudIconButton(
                        systemImage: controller.isPipActive ? "pip.exit" : "pip.enter",
                        isActive: controller.isPipActive,
                        accessibilityLabel: controller.isPipActive ? "Exit Picture in Picture" : "Picture in Picture"
                    ) {
                        controller.togglePictureInPicture()
                        scheduleControlsHide()
                    }
                }

                airPlayGlassButton

                hudIconButton(
                    systemImage: "chart.bar.xaxis",
                    isActive: isTelemetryVisible,
                    accessibilityLabel: isTelemetryVisible ? "Hide Stats" : "Show Stats"
                ) {
                    withAnimation(.easeInOut(duration: 0.2)) {
                        showTelemetry.toggle()
                    }
                    scheduleControlsHide()
                }

                hudIconButton(
                    systemImage: controller.fillMode == .fill
                        ? "arrow.down.right.and.arrow.up.left"
                        : "arrow.up.left.and.arrow.down.right",
                    isActive: controller.fillMode == .fill,
                    accessibilityLabel: controller.fillMode == .fill ? "Fit Video" : "Fill Screen"
                ) {
                    let next: VideoFillMode = controller.fillMode == .fill ? .fit : .fill
                    store.videoFillMode = next
                    controller.setFillMode(next)
                    scheduleControlsHide()
                }

                hudIconButton(systemImage: "lock.open", accessibilityLabel: "Lock Screen") {
                    withAnimation(.easeInOut(duration: 0.2)) {
                        isLocked = true
                        showControls = true
                    }
                    scheduleControlsHide()
                }

                hudIconButton(systemImage: "gearshape.fill", accessibilityLabel: "Playback Settings") {
                    openDrawer(.settings)
                }
            }
        }
    }

    private var wallClockPill: some View {
        TimelineView(.periodic(from: .now, by: 15)) { context in
            Text(context.date.formatted(.dateTime.hour(.twoDigits(amPM: .omitted)).minute(.twoDigits)))
                .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                .monospacedDigit()
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .padding(.horizontal, 10)
                .padding(.vertical, 7)
                .background(
                    Capsule(style: .continuous)
                        .fill(.ultraThinMaterial)
                        .overlay(Capsule(style: .continuous).fill(LumenfinTheme.overlayPanel))
                        .overlay(Capsule(style: .continuous).strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1))
                )
        }
        .accessibilityLabel("Current Time")
    }

    private var airPlayGlassButton: some View {
        AirPlayRoutePickerButton()
            .frame(width: 36, height: 36)
            .background(
                Circle()
                    .fill(.ultraThinMaterial)
                    .overlay(Circle().fill(LumenfinTheme.overlayPanel))
            )
            .overlay(
                Circle()
                    .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
            )
            .clipShape(Circle())
            .contentShape(Circle())
            .accessibilityLabel("AirPlay")
    }

    private var centerControls: some View {
        HStack(spacing: 52) {
            Button {
                controller.seek(by: -Double(store.seekIntervalSeconds))
                persistProgress(immediateSync: false)
                scheduleControlsHide()
            } label: {
                Image(systemName: seekSymbolName(forward: false, seconds: store.seekIntervalSeconds))
                    .font(.system(size: 24, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .frame(width: 56, height: 56)
                    .background(
                        Circle()
                            .fill(.ultraThinMaterial)
                            .overlay(Circle().fill(LumenfinTheme.overlayPanel))
                    )
                    .overlay(Circle().strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1))
                    .shadow(color: Color.black.opacity(0.4), radius: 12, y: 4)
            }
            .buttonStyle(.plain)
            .opacity(isBufferingIndicatorVisible ? 0.55 : 1)
            .accessibilityLabel("Rewind \(store.seekIntervalSeconds) seconds")

            Button {
                togglePlayPauseAndPersist()
            } label: {
                ZStack {
                    if isBufferingIndicatorVisible {
                        ProgressView()
                            .progressViewStyle(.circular)
                            .tint(.white)
                            .scaleEffect(1.2)
                    } else {
                        Image(systemName: controller.isPlaying ? "pause.fill" : "play.fill")
                            .font(.system(size: 29, weight: .bold))
                            .foregroundStyle(.white)
                            .offset(x: controller.isPlaying ? 0 : 2)
                    }
                }
                .frame(width: 70, height: 70)
                .background(Circle().fill(LumenfinTheme.accent))
                .overlay(Circle().strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1))
                .shadow(color: LumenfinTheme.accent.opacity(0.48), radius: 18, y: 4)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(controller.isPlaying ? "Pause" : "Play")

            Button {
                controller.seek(by: Double(store.seekIntervalSeconds))
                persistProgress(immediateSync: false)
                scheduleControlsHide()
            } label: {
                Image(systemName: seekSymbolName(forward: true, seconds: store.seekIntervalSeconds))
                    .font(.system(size: 24, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .frame(width: 56, height: 56)
                    .background(
                        Circle()
                            .fill(.ultraThinMaterial)
                            .overlay(Circle().fill(LumenfinTheme.overlayPanel))
                    )
                    .overlay(Circle().strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1))
                    .shadow(color: Color.black.opacity(0.4), radius: 12, y: 4)
            }
            .buttonStyle(.plain)
            .opacity(isBufferingIndicatorVisible ? 0.55 : 1)
            .accessibilityLabel("Forward \(store.seekIntervalSeconds) seconds")
        }
    }

    private var bottomBar: some View {
        VStack(spacing: 8) {
            if let nextEpisodeError {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.warning)
                    Text(nextEpisodeError)
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)
                    Spacer()
                    Button {
                        self.nextEpisodeError = nil
                    } label: {
                        Image(systemName: "xmark")
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                    }
                    .buttonStyle(.plain)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 7)
                .background(
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.overlayPanel)
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(LumenfinTheme.danger.opacity(0.45), lineWidth: 1)
                        )
                )
            }

            VStack(spacing: 2) {
                PlayerScrubBar(
                    currentTime: displayedTime,
                    duration: controller.duration,
                    bufferedTime: controller.bufferedTime,
                    onScrubStart: {
                        isScrubbing = true
                        scrubTime = controller.currentTime
                        hideControlsTask?.cancel()
                    },
                    onScrubChange: { newTime in
                        scrubTime = newTime
                    },
                    onScrubEnd: { finalTime in
                        isScrubbing = false
                        scrubTime = finalTime
                        controller.seek(to: finalTime)
                        persistProgress(positionOverride: finalTime, immediateSync: true)
                        scheduleControlsHide()
                    }
                )

                HStack {
                    Text(PlayerTimeFormatter.clock(displayedTime))
                        .font(.system(size: 12, weight: .semibold, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Spacer()

                    let remaining = max(controller.duration - displayedTime, 0)
                    Button {
                        showTotalDuration.toggle()
                        scheduleControlsHide()
                    } label: {
                        Text(
                            showTotalDuration
                                ? PlayerTimeFormatter.clock(controller.duration)
                                : "-\(PlayerTimeFormatter.clock(remaining))"
                        )
                        .font(.system(size: 12, weight: .semibold, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(showTotalDuration ? "Total Duration" : "Time Remaining")
                }
            }

            quickPillBar
        }
    }

    private var quickPillBar: some View {
        HStack(spacing: 10) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    hudQuickPill(
                        title: selectedAudioPillTitle,
                        systemImage: "speaker.wave.2.fill",
                        isHighlighted: controller.audioLeveler != .off
                    ) {
                        openDrawer(.tracks(.audio))
                    }

                    hudQuickPill(
                        title: selectedSubtitlePillTitle,
                        systemImage: "captions.bubble.fill",
                        isHighlighted: controller.selectedSubtitleTrackId != nil
                    ) {
                        openDrawer(.tracks(.subtitles))
                    }

                    Menu {
                        ForEach(quickSpeedPresets, id: \.self) { rate in
                            Button {
                                store.defaultPlaybackSpeed = Double(rate)
                                controller.setRate(rate)
                                scheduleControlsHide()
                            } label: {
                                HStack {
                                    Text(formatRate(rate))
                                    if abs(controller.playbackRate - rate) < 0.01 {
                                        Image(systemName: "checkmark")
                                    }
                                }
                            }
                        }
                    } label: {
                        quickPillLabel(
                            title: speedPillTitle,
                            systemImage: "gauge.with.dots.needle.67percent",
                            isHighlighted: isNonDefaultSpeed
                        )
                    }

                    hudQuickPill(
                        title: isSeriesPlayback ? "Episodes" : "Streams",
                        systemImage: isSeriesPlayback ? "list.bullet.rectangle" : "play.square.stack.fill",
                        isHighlighted: false
                    ) {
                        openDrawer(.episodes(isSeriesPlayback ? .episodes : .streams))
                    }

                    hudQuickPill(
                        title: "Stats",
                        systemImage: "chart.bar.xaxis",
                        isHighlighted: isTelemetryVisible
                    ) {
                        withAnimation(.easeInOut(duration: 0.2)) {
                            showTelemetry.toggle()
                        }
                        scheduleControlsHide()
                    }
                }
                .padding(.vertical, 2)
            }

            if let nextEpisode {
                Button {
                    Task {
                        let error = await switchToEpisode(nextEpisode)
                        if let error {
                            nextEpisodeError = error
                        }
                    }
                } label: {
                    HStack(spacing: 6) {
                        if isLoadingNextEpisode {
                            ProgressView()
                                .progressViewStyle(.circular)
                                .tint(.white)
                                .scaleEffect(0.7)
                        } else {
                            Image(systemName: "forward.end.fill")
                                .font(.system(size: 11.5, weight: .bold))
                        }
                        Text(nextEpisodePillLabel(nextEpisode))
                            .font(.system(size: 12, weight: .semibold))
                            .lineLimit(1)
                    }
                    .foregroundStyle(Color.white)
                    .padding(.horizontal, 13)
                    .padding(.vertical, 8.5)
                    .background(
                        Capsule(style: .continuous)
                            .fill(.ultraThinMaterial)
                            .overlay(
                                Capsule(style: .continuous)
                                    .fill(LumenfinTheme.action.opacity(0.84))
                            )
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.actionBorder, lineWidth: 1)
                            )
                            .shadow(color: LumenfinTheme.action.opacity(0.35), radius: 10, y: 2)
                    )
                }
                .buttonStyle(.plain)
                .disabled(isLoadingNextEpisode)
                .fixedSize()
            }
        }
    }

    // MARK: - Next Episode Floating Glass Popup

    private func nextEpisodePopupOverlay(for episode: VideoEpisode) -> some View {
        GeometryReader { proxy in
            let hInset = max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing, 24)
            let bottomInset = max(proxy.safeAreaInsets.bottom, 14)
            let trailingPad = max(0, hInset - proxy.safeAreaInsets.trailing)
            let bottomPad = max(0, bottomInset - proxy.safeAreaInsets.bottom)
            let popupBottomOffset = isHUDVisible ? (bottomPad + 114) : (bottomPad + 20)

            VStack {
                Spacer(minLength: 0)
                HStack {
                    Spacer(minLength: 0)
                    nextEpisodePopupCard(for: episode)
                        .padding(.trailing, trailingPad)
                        .padding(.bottom, popupBottomOffset)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .animation(.easeInOut(duration: 0.22), value: isHUDVisible)
        }
    }

    private func nextEpisodePopupCard(for episode: VideoEpisode) -> some View {
        let code = episode.shortCode
        let trimmedTitle = episode.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let episodeDisplayTitle: String = {
            if !trimmedTitle.isEmpty {
                return trimmedTitle
            }
            return episode.episode > 0 ? "Episode \(episode.episode)" : "Next Episode"
        }()

        let countdownBadgeText: String = {
            if store.autoplayNextEpisode {
                if controller.didEndPlayback || upNextCountdownSeconds == 0 {
                    return isLoadingNextEpisode ? "Starting..." : "Playing next"
                }
                return "Playing in \(upNextCountdownSeconds)s"
            }
            return "Next Episode"
        }()

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                HStack(spacing: 5) {
                    Text(countdownBadgeText)
                        .font(.system(size: 10, weight: .bold).monospacedDigit())
                        .tracking(0.3)
                        .foregroundStyle(LumenfinTheme.accent)
                        .lineLimit(1)

                    if !code.isEmpty {
                        Text(code)
                            .font(.system(size: 10, weight: .bold, design: .monospaced))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(LumenfinTheme.surfaceStrong)
                            )
                    }
                }

                Spacer(minLength: 6)

                Button {
                    withAnimation(.spring(response: 0.26, dampingFraction: 0.86)) {
                        dismissedNextEpisodePopup = true
                    }
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .frame(width: 24, height: 24)
                        .background(
                            Circle()
                                .fill(LumenfinTheme.surface)
                                .overlay(
                                    Circle()
                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                )
                        )
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Dismiss Up Next")
            }

            Text(episodeDisplayTitle)
                .font(.system(size: 13.5, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)

            Button {
                Task {
                    let error = await switchToEpisode(episode)
                    if let error {
                        nextEpisodeError = error
                        withAnimation(.easeInOut(duration: 0.2)) {
                            showControls = true
                        }
                    }
                }
            } label: {
                HStack(spacing: 7) {
                    if isLoadingNextEpisode {
                        ProgressView()
                            .progressViewStyle(.circular)
                            .tint(.white)
                            .scaleEffect(0.75)
                    } else {
                        Image(systemName: "play.fill")
                            .font(.system(size: 11.5, weight: .bold))
                    }
                    Text(isLoadingNextEpisode ? "Loading..." : "Play Next")
                        .font(.system(size: 12.5, weight: .bold))
                        .lineLimit(1)
                }
                .foregroundStyle(Color.white)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 8.5)
                .background(
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.accent)
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                        )
                        .shadow(color: LumenfinTheme.accent.opacity(0.42), radius: 10, y: 2)
                )
            }
            .buttonStyle(.plain)
            .disabled(isLoadingNextEpisode)
        }
        .padding(12)
        .frame(maxWidth: 276, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(.ultraThinMaterial)
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .fill(LumenfinTheme.overlayPanel)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.55), radius: 18, y: 6)
        )
    }

    private func hudIconButton(
        systemImage: String,
        isActive: Bool = false,
        accessibilityLabel: String,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: systemImage)
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(isActive ? LumenfinTheme.accent : LumenfinTheme.fgPrimary)
                .frame(width: 36, height: 36)
                .background(
                    Circle()
                        .fill(.ultraThinMaterial)
                        .overlay(
                            Circle().fill(isActive ? LumenfinTheme.accentSoft : LumenfinTheme.overlayPanel)
                        )
                )
                .overlay(
                    Circle()
                        .strokeBorder(isActive ? LumenfinTheme.accentBorder : LumenfinTheme.borderGlass, lineWidth: 1)
                )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(accessibilityLabel)
    }

    private func hudQuickPill(
        title: String,
        systemImage: String,
        isHighlighted: Bool,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        Button(action: action) {
            quickPillLabel(title: title, systemImage: systemImage, isHighlighted: isHighlighted)
        }
        .buttonStyle(.plain)
    }

    private func quickPillLabel(
        title: String,
        systemImage: String,
        isHighlighted: Bool
    ) -> some View {
        HStack(spacing: 6) {
            Image(systemName: systemImage)
                .font(.system(size: 11.5, weight: .semibold))
            Text(title)
                .font(.system(size: 12, weight: .semibold).monospacedDigit())
                .lineLimit(1)
                .fixedSize()
        }
        .foregroundStyle(isHighlighted ? LumenfinTheme.accent : LumenfinTheme.fgPrimary)
        .padding(.horizontal, 12)
        .padding(.vertical, 8.5)
        .background(
            Capsule(style: .continuous)
                .fill(.ultraThinMaterial)
                .overlay(
                    Capsule(style: .continuous)
                        .fill(isHighlighted ? LumenfinTheme.accentSoft : LumenfinTheme.overlayPanel)
                )
                .overlay(
                    Capsule(style: .continuous)
                        .strokeBorder(
                            isHighlighted ? LumenfinTheme.accentBorder : LumenfinTheme.borderGlass,
                            lineWidth: 1
                        )
                )
        )
    }

    // MARK: - Error Overlay

    private var errorOverlayCard: some View {
        VStack(spacing: 14) {
            HStack(alignment: .center, spacing: 10) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.system(size: 22))
                    .foregroundStyle(LumenfinTheme.warning)

                VStack(alignment: .leading, spacing: 2) {
                    Text("Stream Playback Failed")
                        .font(.system(size: 15, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text(controller.errorMessage ?? "The stream is unreachable or could not be opened.")
                        .font(.system(size: 11.5))
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                        .lineLimit(2)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                Button {
                    closePlayer()
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .frame(width: 30, height: 30)
                        .background(Circle().fill(LumenfinTheme.surface))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Close")
            }

            VStack(spacing: 8) {
                HStack(spacing: 8) {
                    fallbackPlayerButton("Retry", icon: "arrow.clockwise", tint: LumenfinTheme.accent) {
                        startSession(session)
                    }
                    fallbackPlayerButton("Try \(alternateEngine.title)", icon: "arrow.triangle.2.circlepath", tint: LumenfinTheme.surfaceStrong) {
                        let nextEngine = alternateEngine
                        store.verifyEngineOverride = nil
                        store.internalPlayerEngine = nextEngine
                        controller.switchEngine(to: nextEngine)
                    }
                }

                fallbackPlayerButton("Choose Another Stream", icon: "play.square.stack.fill", tint: LumenfinTheme.surfaceStrong) {
                    openDrawer(.episodes(.streams))
                }

                LazyVGrid(
                    columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 2),
                    spacing: 8
                ) {
                    fallbackPlayerButton("Infuse", icon: "play.rectangle.fill", tint: LumenfinTheme.surfaceStrong) {
                        openInExternalPlayer(.infuse)
                    }
                    fallbackPlayerButton("VLC", icon: "film.fill", tint: LumenfinTheme.surfaceStrong) {
                        openInExternalPlayer(.vlc)
                    }
                    fallbackPlayerButton("Outplayer", icon: "play.circle.fill", tint: LumenfinTheme.surfaceStrong) {
                        openInExternalPlayer(.outplayer)
                    }
                    fallbackPlayerButton("VidHub", icon: "tv.fill", tint: LumenfinTheme.surfaceStrong) {
                        openInExternalPlayer(.vidhub)
                    }
                }

                fallbackPlayerButton(
                    copiedURL ? "Stream URL Copied" : "Copy Stream URL",
                    icon: copiedURL ? "checkmark.circle.fill" : "doc.on.doc",
                    tint: copiedURL ? LumenfinTheme.action : LumenfinTheme.surface
                ) {
                    copyStreamURL()
                }
            }
        }
        .padding(18)
        .frame(maxWidth: 460)
        .lumenfinGlassCard(cornerRadius: 20)
        .padding(.horizontal, 24)
    }

    private func fallbackPlayerButton(
        _ title: String,
        icon: String,
        tint: Color,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: icon)
                    .font(.system(size: 14, weight: .semibold))
                Text(title)
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
                Spacer(minLength: 4)
                Image(systemName: "arrow.up.right")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }
            .foregroundStyle(LumenfinTheme.fgPrimary)
            .padding(.horizontal, 12)
            .padding(.vertical, 9.5)
            .background(
                RoundedRectangle(cornerRadius: 11, style: .continuous)
                    .fill(tint)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 11, style: .continuous)
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
    }

    // MARK: - Drawer & HUD Controls

    private func openDrawer(_ sheet: ActiveSheet) {
        hideControlsTask?.cancel()
        withAnimation(.spring(response: 0.32, dampingFraction: 0.86)) {
            activeSheet = sheet
        }
    }

    private func closeDrawer() {
        withAnimation(.spring(response: 0.28, dampingFraction: 0.88)) {
            activeSheet = nil
        }
        scheduleControlsHide()
    }

    // MARK: - Playback & Persistence Actions

    private func startSession(_ session: PlaybackSession) {
        didStopController = false
        copiedURL = false
        nextEpisodeError = nil
        dismissedNextEpisodePopup = false
        didTriggerAutoplayNext = false
        isScrubbing = false
        scrubTime = session.resumeSeconds
        showControls = true

        let appStore = store
        showTelemetry = appStore.showPlayerStats

        let savedStream = SavedStream(from: session.stream)
        if !session.stream.external {
            let existingDuration = appStore.historyEntry(for: session.meta, videoId: session.videoId)?.durationSeconds ?? 0
            appStore.recordProgress(
                meta: session.meta,
                episode: session.episode,
                stream: session.stream,
                positionSeconds: session.resumeSeconds,
                durationSeconds: existingDuration,
                watched: nil,
                immediateSync: false,
                lastStream: savedStream
            )
        }

        controller.ksController.configurePreferences(
            audioChannels: appStore.audioChannels,
            playbackRate: Float(appStore.defaultPlaybackSpeed),
            preferredAudioLanguages: [appStore.primaryAudioLanguage, appStore.secondaryAudioLanguage],
            preferredSubtitleLanguages: [appStore.primarySubLanguage, appStore.secondarySubLanguage],
            assStyling: appStore.assStyling
        )

        controller.load(
            session: session,
            engine: appStore.effectivePlayerEngine,
            hdrMode: appStore.hdrMode,
            fillMode: appStore.videoFillMode,
            audioLeveler: appStore.audioLeveler,
            subtitleScale: appStore.subtitleScale,
            subtitleOffset: appStore.subtitleOffset
        ) { position, duration, ended in
            appStore.recordProgress(
                meta: session.meta,
                episode: session.episode,
                stream: session.stream,
                positionSeconds: position,
                durationSeconds: duration,
                watched: ended ? true : nil,
                immediateSync: ended,
                lastStream: savedStream
            )
        }
        scheduleControlsHide()
    }

    private func persistProgress(positionOverride: Double? = nil, immediateSync: Bool) {
        let duration = controller.duration
        guard duration.isFinite, duration > 1 else { return }
        let position = positionOverride ?? controller.currentTime
        guard position.isFinite, position >= 0 else { return }
        store.recordProgress(
            meta: session.meta,
            episode: session.episode,
            stream: session.stream,
            positionSeconds: position,
            durationSeconds: duration,
            watched: nil,
            immediateSync: immediateSync,
            lastStream: SavedStream(from: session.stream)
        )
    }

    private func togglePlayPauseAndPersist() {
        let wasPlaying = controller.isPlaying
        controller.togglePlayPause()
        if wasPlaying {
            hideControlsTask?.cancel()
        } else {
            scheduleControlsHide()
        }
    }

    private func closePlayer() {
        hideControlsTask?.cancel()
        if !didStopController {
            if !controller.didEndPlayback {
                persistProgress(immediateSync: true)
            }
            controller.stop()
            didStopController = true
        }
        OrientationManager.shared.lock(.portrait)
        dismiss()
    }

    private func toggleControls() {
        withAnimation(.easeInOut(duration: 0.2)) {
            showControls.toggle()
        }
        if showControls {
            scheduleControlsHide()
        } else {
            hideControlsTask?.cancel()
        }
    }

    private func scheduleControlsHide() {
        hideControlsTask?.cancel()
        guard controller.isPlaying, !isScrubbing, !controller.hasError, activeSheet == nil else {
            return
        }
        let delaySeconds: Double = isLocked ? 2.5 : 4.0
        hideControlsTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(delaySeconds))
            guard !Task.isCancelled else { return }
            if controller.isPlaying, !isScrubbing, !controller.hasError, activeSheet == nil {
                withAnimation(.easeInOut(duration: 0.25)) {
                    showControls = false
                }
            }
        }
    }

    private func openInExternalPlayer(_ player: PreferredPlayer) {
        guard let externalURL = player.externalURL(for: session.stream.url) else { return }
        controller.pause()
        persistProgress(immediateSync: true)
        openURL(externalURL)
    }

    private func copyStreamURL() {
        UIPasteboard.general.string = session.stream.url.absoluteString
        copiedURL = true
    }

    private func switchToStream(_ chosenStream: StreamSource) {
        if chosenStream.external {
            controller.pause()
            persistProgress(immediateSync: true)
            activeSheet = nil
            openURL(chosenStream.url)
            return
        }

        let resumePosition: Double
        if controller.didEndPlayback {
            resumePosition = 0
        } else if controller.currentTime.isFinite && controller.currentTime > 1 {
            resumePosition = controller.currentTime
        } else if controller.duration <= 1,
                  session.resumeSeconds.isFinite,
                  session.resumeSeconds > 1 {
            resumePosition = session.resumeSeconds
        } else {
            resumePosition = 0
        }
        let capturedDuration = (controller.duration.isFinite && controller.duration > 1) ? controller.duration : 0

        hideControlsTask?.cancel()
        controller.stop()
        didStopController = true
        activeSheet = nil

        if resumePosition > 0 || capturedDuration > 1 {
            store.recordProgress(
                meta: session.meta,
                episode: session.episode,
                stream: chosenStream,
                positionSeconds: resumePosition,
                durationSeconds: capturedDuration,
                watched: nil,
                immediateSync: true,
                lastStream: SavedStream(from: chosenStream)
            )
        }

        store.startPlayback(meta: session.meta, episode: session.episode, stream: chosenStream)
    }

    private func switchToEpisode(_ episode: VideoEpisode) async -> String? {
        isLoadingNextEpisode = true
        nextEpisodeError = nil
        defer { isLoadingNextEpisode = false }

        do {
            let streams = try await store.fetchStreams(kind: session.meta.kind, videoId: episode.id)
            let chosen: StreamSource?
            if let bingeGroup = session.stream.bingeGroup, !bingeGroup.isEmpty {
                chosen = streams.first(where: { $0.bingeGroup == bingeGroup }) ?? streams.first
            } else {
                chosen = streams.first
            }

            guard let chosen else {
                return "No streams found for \(episode.shortCode.isEmpty ? episode.title : episode.shortCode)"
            }

            hideControlsTask?.cancel()
            persistProgress(immediateSync: true)
            controller.stop()
            didStopController = true
            store.startPlayback(meta: session.meta, episode: episode, stream: chosen)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    // MARK: - Formatting Helpers

    private func seekSymbolName(forward: Bool, seconds: Int) -> String {
        let base = forward ? "goforward" : "gobackward"
        switch seconds {
        case 5, 10, 15, 30:
            return "\(base).\(seconds)"
        default:
            return base
        }
    }

    private func nextEpisodePillLabel(_ episode: VideoEpisode) -> String {
        let code = episode.shortCode
        return code.isEmpty ? "Next Episode" : "Next · \(code)"
    }

    private func formatRate(_ rate: Float) -> String {
        if rate == floor(rate) {
            return String(format: "%.1fx", rate)
        }
        return String(format: "%gx", rate)
    }
}
