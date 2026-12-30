import SwiftUI
import UIKit

public struct PlayerView: View {
    @Environment(AppStore.self) private var store
    @Environment(\.openURL) private var openURL

    private let session: PlaybackSession
    private let onClose: @MainActor () -> Void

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

    private enum PlayerDownloadState: Equatable, Sendable {
        case none
        case inProgress
        case completed
    }

    private struct PlayerFeedbackToast: Equatable, Sendable {
        let id: UUID
        let message: String
        let systemImage: String
        let isCompleted: Bool
    }

    @State private var controller = KSPlayerController()
    @State private var showControls = true
    @State private var isLocked = false
    @State private var showTelemetry = false
    @State private var activeSheet: ActiveSheet?
    @State private var isScrubbing = false
    @State private var isChoosingSpeed = false
    @State private var hideControlsTask: Task<Void, Never>?
    @State private var isLoadingNextEpisode = false
    @State private var nextEpisodeError: String?
    @State private var dismissedNextEpisodePopup = false
    @State private var didTriggerAutoplayNext = false
    @State private var copiedURL = false
    @State private var didStopController = false
    @State private var didPersistOnClose = false
    @State private var remoteSkipSegments: [SkipSegment] = []
    @State private var skipLookupTask: Task<Void, Never>?
    @State private var recentlySkippedSegmentId: String?
    @State private var recentlySkippedAt: Date = .distantPast
    @State private var activeExternalSubtitle: SubtitleTrack?
    @State private var feedbackToast: PlayerFeedbackToast?
    @State private var feedbackDismissTask: Task<Void, Never>?
    @State private var showRating = false
    @State private var promptedForRating = false
    @State private var closeAfterRating = false
    @State private var hasMarkedWatchedThisSession = false

    private let quickSpeedPresets: [Float] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5]

    public init(session: PlaybackSession, onClose: @escaping @MainActor () -> Void) {
        self.session = session
        self.onClose = onClose
    }

    @State private var nextEpisode: VideoEpisode?
    @State private var hydratedMeta: MediaMeta?
    @State private var metaHydrationTask: Task<Void, Never>?

    private var effectiveMeta: MediaMeta {
        if let hydratedMeta, hydratedMeta.id == session.meta.id, hydratedMeta.kind == session.meta.kind {
            return hydratedMeta
        }
        return session.meta
    }

    private var isSeriesPlayback: Bool {
        session.meta.isSeries || session.episode != nil || !session.meta.videos.isEmpty
    }

    private var isVideoDownloadable: Bool {
        session.stream.url.isHTTPOrHTTPS
    }

    private var videoDownloadState: PlayerDownloadState {
        downloadState(for: session.stream.url, kind: .video)
    }

    private func downloadState(for url: URL, kind: DownloadKind) -> PlayerDownloadState {
        let matching = store.downloadManager.items.filter { $0.kind == kind && $0.sourceURL == url }
        if matching.contains(where: { $0.status.isInProgress }) {
            return .inProgress
        }
        if matching.contains(where: { $0.status.isCompleted && store.downloadManager.fileExists(for: $0) }) {
            return .completed
        }
        return .none
    }

    private var isBufferingIndicatorVisible: Bool {
        (controller.isBuffering || controller.isPausedForCache) && !controller.hasError && !controller.isPipActive
    }

    private var isTelemetryVisible: Bool {
        (showTelemetry || store.verifyShowTelemetry) && !controller.hasError && !controller.isPipActive
    }

    private var isHUDVisible: Bool {
        !controller.hasError && !controller.isPipActive && !isLocked && showControls && activeSheet == nil
    }

    private var canAutoHide: Bool {
        showControls && controller.isPlaying && !controller.isPipActive && !controller.didEndPlayback
            && !controller.hasError && !isScrubbing && !isChoosingSpeed && activeSheet == nil
    }

    private var upNextWindowSeconds: Double {
        Double(max(0, store.nextVideoCountdownSecs))
    }

    private var effectiveSkipSegments: [SkipSegment] {
        guard store.skipSegmentsEnabled else { return [] }
        let chapterSegments = SkipSegmentResolver.segments(
            from: controller.chapters,
            duration: controller.duration
        )
        return SkipSegmentResolver.merge(
            chapterSegments: chapterSegments,
            remoteSegments: remoteSkipSegments,
            duration: controller.duration
        )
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
                return "\(code) \(title)"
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
        return (parts.prefix(2).joined(separator: " "), highlighted)
    }

    public var body: some View {
        GeometryReader { viewport in
            let drawerWidth = sideDrawerWidth(for: viewport.size)
            let drawerTrailingMargin = max(viewport.safeAreaInsets.trailing, 10)
            let subtitleTrailingObstruction: CGFloat = activeSheet != nil
                ? (drawerWidth + drawerTrailingMargin)
                : 0

            ZStack {
                LumenfinTheme.pureBlack
                    .ignoresSafeArea()

                KSPlayerSurfaceView(controller: controller)
                    .ignoresSafeArea()
                    .allowsHitTesting(false)

                if !controller.isPipActive {
                    PlayerSubtitleOverlay(
                        cueLines: controller.activeSubtitleCues,
                        image: controller.activeSubtitleImage,
                        appearance: store.subtitleAppearance,
                        backgroundColor: store.subtitleBackgroundColor,
                        outlineColor: store.subtitleOutlineColor,
                        assStyling: store.assStyling,
                        isHUDVisible: isHUDVisible,
                        trailingObstruction: subtitleTrailingObstruction
                    )
                    .allowsHitTesting(false)
                }

                if !controller.isPipActive {
                    PlayerGestureOverlay(
                        isLocked: isLocked,
                        seekInterval: store.seekIntervalSeconds,
                        onSingleTap: {
                            toggleControls()
                        },
                        onDoubleTapSeek: { delta in
                            controller.seek(by: delta)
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
                    .allowsHitTesting(activeSheet == nil)
                }

                if controller.isPipActive && !controller.isPipStopping && !controller.hasError {
                    pipActiveOverlay
                        .transition(.opacity)
                }

                if isTelemetryVisible {
                    telemetryOverlay
                        .allowsHitTesting(isHUDVisible)
                        .transition(.opacity)
                }

                if isBufferingIndicatorVisible && (!isHUDVisible) && activeSheet == nil {
                    ProgressView()
                        .progressViewStyle(.circular)
                        .tint(.white)
                        .scaleEffect(1.3)
                        .padding(20)
                        .nativeGlassSurface(in: Circle())
                        .allowsHitTesting(false)
                        .transition(.opacity)
                }

                if !controller.hasError && !controller.isPipActive && activeSheet == nil {
                    if isLocked {
                        if showControls {
                            lockedUnlockOverlay
                                .transition(.opacity.combined(with: .scale(scale: 0.94)))
                        }
                    } else if showControls {
                        hudOverlay
                            .environment(\.colorScheme, .dark)
                            .transition(.opacity)
                    }
                }

                if store.skipSegmentsEnabled,
                   !controller.hasError,
                   !controller.isPipActive,
                   !isLocked,
                   activeSheet == nil,
                   !isScrubbing,
                   !controller.didEndPlayback
                {
                    PlayerSkipSegmentOverlay(
                        controller: controller,
                        segments: effectiveSkipSegments,
                        hasNextEpisode: nextEpisode != nil && !dismissedNextEpisodePopup,
                        upNextWindowSeconds: upNextWindowSeconds,
                        recentlySkippedSegmentId: recentlySkippedSegmentId,
                        recentlySkippedAt: recentlySkippedAt,
                        isHUDVisible: isHUDVisible,
                        onSkip: { segment in
                            skipSegment(segment)
                        }
                    )
                }

                if let next = nextEpisode,
                   !dismissedNextEpisodePopup,
                   !controller.hasError,
                   !controller.isPipActive,
                   activeSheet == nil,
                   !isLocked
                {
                    PlayerUpNextOverlay(
                        controller: controller,
                        episode: next,
                        upNextWindowSeconds: upNextWindowSeconds,
                        autoplayNextEpisode: store.autoplayNextEpisode,
                        isHUDVisible: isHUDVisible,
                        isLoadingNextEpisode: isLoadingNextEpisode,
                        onDismiss: {
                            withAnimation(.spring(response: 0.26, dampingFraction: 0.86)) {
                                dismissedNextEpisodePopup = true
                            }
                        },
                        onPlayNext: {
                            Task {
                                let error = await switchToEpisode(next)
                                if let error {
                                    nextEpisodeError = error
                                    withAnimation(.easeInOut(duration: 0.2)) {
                                        showControls = true
                                    }
                                }
                            }
                        }
                    )
                }

                if controller.hasError {
                    errorOverlayCard
                        .transition(.opacity.combined(with: .scale(scale: 0.96)))
                }

                if let sheet = activeSheet {
                    sideDrawerOverlay(
                        for: sheet,
                        drawerWidth: drawerWidth,
                        safeAreaInsets: viewport.safeAreaInsets
                    )
                    .transition(.opacity)
                    .zIndex(50)
                }

                if let toast = feedbackToast {
                    downloadFeedbackBanner(toast)
                        .allowsHitTesting(false)
                        .transition(.move(edge: .top).combined(with: .opacity))
                        .zIndex(60)
                }
            }
            .animation(.spring(response: 0.28, dampingFraction: 0.88), value: activeSheet)
            .animation(.spring(response: 0.28, dampingFraction: 0.88), value: feedbackToast)
        }
        .statusBarHidden(true)
        .persistentSystemOverlays(.hidden)
        .onAppear {
            startSession(session)
        }
        .onChange(of: session.id) { _, _ in
            didPersistOnClose = false
            startSession(session)
        }
        .onChange(of: isTelemetryVisible, initial: true) { _, visible in
            controller.isLiveTelemetryEnabled = visible
        }
        .onChange(of: store.backgroundPlayEnabled) { _, enabled in
            controller.setBackgroundPlayEnabled(enabled)
        }
        .onChange(of: canAutoHide) { _, _ in
            scheduleControlsHide()
        }
        .onChange(of: controller.isPipActive) { _, isPipActive in
            if isPipActive {
                hideControlsTask?.cancel()
                activeSheet = nil
                isChoosingSpeed = false
                withAnimation(.easeInOut(duration: 0.2)) {
                    showControls = false
                }
            } else {
                withAnimation(.easeInOut(duration: 0.2)) {
                    showControls = !controller.isPlaying
                }
                if !controller.isPlaying {
                    hideControlsTask?.cancel()
                }
            }
        }
        .sheet(isPresented: $showRating, onDismiss: {
            if closeAfterRating { onClose() }
        }) {
            RatingSheet(meta: effectiveMeta, finished: true)
        }
        .onChange(of: controller.didEndPlayback) { _, didEnd in
            if didEnd {
                hideControlsTask?.cancel()
                withAnimation(.easeInOut(duration: 0.22)) {
                    showControls = true
                }
                if store.shouldPromptRating(for: effectiveMeta, videoId: session.videoId, completed: hasMarkedWatchedThisSession) {
                    promptedForRating = true
                    showRating = true
                } else if store.autoplayNextEpisode,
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
        .onDisappear {
            hideControlsTask?.cancel()
            skipLookupTask?.cancel()
            metaHydrationTask?.cancel()
            feedbackDismissTask?.cancel()
            if !didStopController {
                if !controller.didEndPlayback && !didPersistOnClose {
                    didPersistOnClose = true
                    persistProgress()
                }
                controller.stop()
                didStopController = true
            }
        }
    }

    private var telemetryOverlay: some View {
        GeometryReader { proxy in
            let hInset = max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing, 24)
            let leadingPad = max(0, hInset - proxy.safeAreaInsets.leading)

            VStack {
                HStack {
                    PlayerTelemetryOverlay(
                        telemetry: controller.telemetry,
                        snapshot: controller.telemetrySnapshot,
                        streamLabel: session.stream.label,
                        allowCopyButton: isHUDVisible
                    )
                    .padding(.leading, leadingPad)
                    .padding(.top, isHUDVisible ? 64 : 16)
                    Spacer()
                }
                Spacer()
            }
            .animation(.easeInOut(duration: 0.22), value: isHUDVisible)
        }
    }

    private func sideDrawerWidth(for viewportSize: CGSize) -> CGFloat {
        let totalWidth = viewportSize.width
        let preferred = totalWidth * 0.47
        return min(max(preferred, 336), 400)
    }

    private func sideDrawerOverlay(
        for sheet: ActiveSheet,
        drawerWidth: CGFloat,
        safeAreaInsets: EdgeInsets
    ) -> some View {
        let trailingPad = max(12 - safeAreaInsets.trailing, 4)

        return ZStack(alignment: .trailing) {
            Color.black.opacity(0.28)
                .ignoresSafeArea()
                .onTapGesture {
                    dismissSideDrawer()
                }
                .accessibilityHidden(true)

            playerSheet(for: sheet)
                .tint(LumenfinTheme.accent)
                .frame(width: drawerWidth)
                .frame(maxHeight: .infinity)
                .background {
                    RoundedRectangle(cornerRadius: 22, style: .continuous)
                        .fill(.ultraThinMaterial)
                        .overlay(
                            RoundedRectangle(cornerRadius: 22, style: .continuous)
                                .fill(LumenfinTheme.overlayPanel)
                        )
                }
                .clipShape(RoundedRectangle(cornerRadius: 22, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 22, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.55), radius: 24, x: -6, y: 0)
                .padding(.top, 10)
                .padding(.bottom, 10)
                .padding(.trailing, trailingPad)
                .transition(.move(edge: .trailing).combined(with: .opacity))
        }
    }

    private func dismissSideDrawer() {
        withAnimation(.spring(response: 0.26, dampingFraction: 0.88)) {
            activeSheet = nil
        }
        if showControls {
            scheduleControlsHide()
        }
    }

    @ViewBuilder
    private func playerSheet(for sheet: ActiveSheet) -> some View {
        switch sheet {
        case .tracks(let initialTab):
            PlayerTracksSheet(
                controller: controller,
                session: session,
                initialTab: initialTab,
                onClose: {
                    dismissSideDrawer()
                },
                activeExternalSubtitle: activeExternalSubtitle,
                onSelectExternalSubtitle: { track in
                    activeExternalSubtitle = track
                },
                onDownloadSubtitle: { track in
                    downloadSubtitle(track)
                }
            )
        case .settings:
            PlayerSettingsSheet(
                controller: controller,
                session: session,
                showTelemetry: $showTelemetry,
                copiedURL: copiedURL,
                onOpenExternalPlayer: { player in
                    openInExternalPlayer(player)
                },
                onCopyStreamURL: {
                    copyStreamURL()
                },
                onClose: {
                    dismissSideDrawer()
                },
                activeExternalSubtitle: activeExternalSubtitle,
                onDownloadVideo: {
                    downloadCurrentVideo()
                },
                onDownloadSubtitle: { track in
                    downloadSubtitle(track)
                }
            )
        case .episodes(let initialTab):
            PlayerEpisodesSheet(
                session: session,
                initialTab: initialTab,
                onClose: {
                    dismissSideDrawer()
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

    private var pipActiveOverlay: some View {
        GeometryReader { proxy in
            let hInset = max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing, 24)
            let bottomInset = max(proxy.safeAreaInsets.bottom, 14)
            let leadingPad = max(0, hInset - proxy.safeAreaInsets.leading)
            let bottomPad = max(0, bottomInset - proxy.safeAreaInsets.bottom)

            ZStack {
                VStack {
                    HStack {
                        Button("Close Player", systemImage: "chevron.left", action: closePlayer)
                            .lumenfinIconButton(size: .large)
                            .padding(.leading, leadingPad)
                            .padding(.top, 16)
                        Spacer()
                    }
                    Spacer()
                    Button {
                        controller.stopPictureInPicture()
                    } label: {
                        Label("Return to Full Screen", systemImage: "pip.exit")
                    }
                    .lumenfinButton(.secondary, size: .large)
                    .padding(.bottom, bottomPad + 16)
                    .accessibilityLabel("Return to Full Screen")
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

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
                    Label("Unlock", systemImage: "lock.fill")
                }
                .lumenfinButton(.secondary, size: .large)
                .padding(.bottom, bottomPad + 10)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var hudOverlay: some View {
        ZStack {
            Color.black.opacity(0.22)
                .ignoresSafeArea()
                .allowsHitTesting(false)

            VStack(spacing: 0) {
                LumenfinTheme.playerTopScrim
                    .frame(height: 130)
                Spacer(minLength: 0)
                LumenfinTheme.playerBottomScrim
                    .frame(height: 180)
            }
            .ignoresSafeArea()
            .allowsHitTesting(false)

            GeometryReader { proxy in
                let hInset = max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing, 24)
                let bottomInset = max(proxy.safeAreaInsets.bottom, 14)
                let leadingPad = max(0, hInset - proxy.safeAreaInsets.leading)
                let trailingPad = max(0, hInset - proxy.safeAreaInsets.trailing)
                let bottomPad = max(0, bottomInset - proxy.safeAreaInsets.bottom)

                ZStack {
                    VStack(spacing: 0) {
                        topBar
                            .padding(.top, 16)
                        Spacer(minLength: 0)
                        bottomBar
                            .padding(.bottom, bottomPad)
                    }
                    .padding(.leading, leadingPad)
                    .padding(.trailing, trailingPad)

                    centerControls
                        .offset(y: proxy.safeAreaInsets.bottom / 2)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }

    private var topBar: some View {
        HStack(spacing: 10) {
            Button("Close Player", systemImage: "chevron.left", action: closePlayer)
                .lumenfinIconButton(size: .large, foreground: .white)

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 8) {
                    Text(session.meta.name)
                        .font(.system(size: 18, weight: .semibold))
                        .foregroundStyle(Color.white)
                        .lineLimit(1)

                    if let quality = liveQualityBadge {
                        Text(quality.text)
                            .font(.system(size: 10, weight: .bold))
                            .foregroundStyle(Color.white)
                            .fixedSize()
                            .padding(.horizontal, 7)
                            .padding(.vertical, 3)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(Color.black.opacity(0.65))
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
                        .foregroundStyle(Color.white.opacity(0.85))
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            if store.showPlayerClock {
                wallClockPill
            }

            HStack(spacing: 0) {
                AirPlayRoutePickerButton()
                    .frame(width: 44, height: 44)
                    .accessibilityLabel("AirPlay")

                if isVideoDownloadable {
                    hudIconButton(
                        systemImage: videoDownloadState == .none ? "arrow.down.circle" : "checkmark.circle.fill",
                        isActive: videoDownloadState != .none,
                        accessibilityLabel: L10n.tr(.playerDownloadVideo)
                    ) {
                        downloadCurrentVideo()
                        scheduleControlsHide()
                    }
                }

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

                hudIconButton(systemImage: "lock.open", accessibilityLabel: "Lock Screen") {
                    withAnimation(.easeInOut(duration: 0.2)) {
                        isLocked = true
                        showControls = true
                    }
                    scheduleControlsHide()
                }

                hudIconButton(systemImage: "gearshape.fill", accessibilityLabel: "Playback Settings") {
                    activeSheet = .settings
                }
            }
            .nativeGlassSurface(in: Capsule())
        }
    }

    private var wallClockPill: some View {
        TimelineView(.periodic(from: .now, by: 15)) { context in
            Text(context.date.formatted(.dateTime.hour(.twoDigits(amPM: .omitted)).minute(.twoDigits)))
                .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                .monospacedDigit()
                .foregroundStyle(Color.white)
                .padding(.horizontal, 10)
                .padding(.vertical, 7)
                .nativeGlassSurface(in: Capsule())
        }
        .accessibilityHint("Current time")
    }

    private var centerControls: some View {
        HStack(spacing: 16) {
            seekButton(forward: false)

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
                .frame(width: 46, height: 46)
            }
            .buttonBorderShape(.circle)
            .nativeGlassButton()
            .accessibilityLabel(controller.isPlaying ? "Pause" : "Play")

            seekButton(forward: true)
        }
        .overlay(alignment: .trailing) {
            if let nextEpisode {
                Button {
                    Task {
                        nextEpisodeError = await switchToEpisode(nextEpisode)
                    }
                } label: {
                    ZStack {
                        if isLoadingNextEpisode {
                            ProgressView().tint(.white)
                        } else {
                            Image(systemName: "forward.end.fill")
                                .font(.system(size: 23))
                                .foregroundStyle(.white)
                        }
                    }
                    .frame(width: 36, height: 36)
                }
                .buttonBorderShape(.circle)
                .nativeGlassButton()
                .disabled(isLoadingNextEpisode)
                .accessibilityLabel(nextEpisodePillLabel(nextEpisode))
                .offset(x: 72)
            }
        }
    }

    private func seekButton(forward: Bool) -> some View {
        let seconds = store.seekIntervalSeconds
        return Button {
            controller.seek(by: Double(forward ? seconds : -seconds))
            scheduleControlsHide()
        } label: {
            Image(systemName: seekSymbolName(forward: forward, seconds: seconds))
                .font(.system(size: 26, weight: .medium))
                .foregroundStyle(.white)
                .frame(width: 36, height: 36)
        }
        .buttonBorderShape(.circle)
        .nativeGlassButton()
        .opacity(isBufferingIndicatorVisible ? 0.55 : 1)
        .accessibilityLabel(forward ? "Forward \(seconds) seconds" : "Rewind \(seconds) seconds")
    }

    private var bottomBar: some View {
        VStack(spacing: 4) {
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
                            .frame(width: 44, height: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Dismiss error")
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 2)
                .background(
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.overlayPanel)
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(LumenfinTheme.danger.opacity(0.45), lineWidth: 1)
                        )
                )
            }

            PlayerTimelineRow(
                controller: controller,
                seekInterval: store.seekIntervalSeconds,
                skipSegments: effectiveSkipSegments,
                isScrubbing: $isScrubbing,
                onCancelAutoHide: { hideControlsTask?.cancel() },
                onScheduleAutoHide: { scheduleControlsHide() }
            )

            playbackToolbar
        }
    }

    private var speedButton: some View {
        Button {
            isChoosingSpeed = true
        } label: {
            Group {
                if isNonDefaultSpeed {
                    Text(speedPillTitle).font(.system(size: 13, weight: .semibold))
                } else {
                    Image(systemName: "speedometer")
                }
            }
            .foregroundStyle(.white)
            .frame(width: 44, height: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .accessibilityLabel("Playback Speed")
        .accessibilityValue(speedPillTitle)
        .popover(isPresented: $isChoosingSpeed) {
            LazyVGrid(columns: Array(repeating: GridItem(.fixed(72), spacing: 8), count: 3), spacing: 8) {
                ForEach(quickSpeedPresets, id: \.self) { rate in
                    let selected = abs(controller.playbackRate - rate) < 0.01
                    Button {
                        store.defaultPlaybackSpeed = Double(rate)
                        controller.setRate(rate)
                        isChoosingSpeed = false
                    } label: {
                        Text(formatRate(rate))
                            .font(.system(size: 15, weight: .semibold).monospacedDigit())
                            .frame(minHeight: 30)
                    }
                    .lumenfinButton(selected ? .primary : .secondary)
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
            .frame(width: 232)
            .padding(12)
            .presentationCompactAdaptation(.popover)
        }
    }

    private var playbackToolbar: some View {
        HStack(spacing: 2) {
            HStack(spacing: 0) {
                speedButton
                hudIconButton(
                    systemImage: "captions.bubble",
                    isActive: controller.selectedSubtitleTrackId != nil,
                    accessibilityLabel: "Subtitles"
                ) {
                    activeSheet = .tracks(.subtitles)
                }
                .accessibilityValue(selectedSubtitlePillTitle)

                hudIconButton(systemImage: "waveform", accessibilityLabel: "Audio") {
                    activeSheet = .tracks(.audio)
                }
                .accessibilityValue(selectedAudioPillTitle)

                if controller.isPipSupported {
                    hudIconButton(
                        systemImage: controller.isPipActive ? "pip.exit" : "pip.enter",
                        isActive: controller.isPipActive,
                        accessibilityLabel: L10n.tr(.playerPip)
                    ) {
                        controller.togglePictureInPicture()
                        scheduleControlsHide()
                    }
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

                hudIconButton(
                    systemImage: isSeriesPlayback ? "list.bullet.rectangle" : "play.square.stack",
                    accessibilityLabel: isSeriesPlayback ? "Episodes" : "Streams"
                ) {
                    activeSheet = .episodes(isSeriesPlayback ? .episodes : .streams)
                }
            }
            .nativeGlassSurface(in: Capsule())
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .onDisappear { isChoosingSpeed = false }
    }

    private func skipSegment(_ segment: SkipSegment) {
        let target: Double
        if controller.duration.isFinite && controller.duration > 1 {
            target = min(segment.endTime, max(0, controller.duration - 0.5))
        } else {
            target = segment.endTime
        }
        recentlySkippedSegmentId = segment.id
        recentlySkippedAt = Date()
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        controller.seek(to: target)
        if showControls {
            scheduleControlsHide()
        }
    }

    private func loadSkipSegments(for session: PlaybackSession) {
        skipLookupTask?.cancel()
        remoteSkipSegments = []
        recentlySkippedSegmentId = nil
        recentlySkippedAt = .distantPast

        guard store.skipSegmentsEnabled else { return }

        let query = SkipLookupQuery.parse(
            metaId: session.meta.id,
            metaKind: session.meta.kind,
            videoId: session.videoId,
            season: session.episode?.season,
            episode: session.episode?.episode
        )
        guard query.hasRemoteLookupKey else { return }

        let sessionId = session.id
        skipLookupTask = Task {
            let stream = await SkipSegmentService.shared.streamSegments(for: query)
            for await fetched in stream {
                guard !Task.isCancelled else { break }
                await MainActor.run {
                    guard self.session.id == sessionId else { return }
                    self.remoteSkipSegments = fetched
                }
            }
        }
    }

    private func hudIconButton(
        systemImage: String,
        isActive: Bool = false,
        accessibilityLabel: String,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: systemImage)
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(isActive ? Color.black : Color.white)
                .frame(width: 32, height: 32)
                .background(isActive ? Color.white : Color.clear, in: Circle())
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.borderless)
        .accessibilityLabel(accessibilityLabel)
        .accessibilityAddTraits(isActive ? .isSelected : [])
    }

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

                Button("Close", systemImage: "xmark", action: closePlayer)
                    .lumenfinIconButton(size: .small, foreground: LumenfinTheme.fgSecondary)
            }

            VStack(spacing: 8) {
                Button {
                    startSession(session)
                } label: {
                    Label("Retry", systemImage: "arrow.clockwise")
                        .frame(maxWidth: .infinity)
                }
                .lumenfinButton(.primary)

                Button {
                    activeSheet = .episodes(.streams)
                } label: {
                    Label("Choose Another Stream", systemImage: "play.square.stack.fill")
                        .frame(maxWidth: .infinity)
                }
                .lumenfinButton(.secondary)

                LazyVGrid(
                    columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 2),
                    spacing: 8
                ) {
                    externalFallbackButton("Infuse", icon: "play.rectangle.fill") {
                        openInExternalPlayer(.infuse)
                    }
                    externalFallbackButton("VLC", icon: "film.fill") {
                        openInExternalPlayer(.vlc)
                    }
                    externalFallbackButton("Outplayer", icon: "play.circle.fill") {
                        openInExternalPlayer(.outplayer)
                    }
                    externalFallbackButton("VidHub", icon: "tv.fill") {
                        openInExternalPlayer(.vidhub)
                    }
                }

                Button {
                    copyStreamURL()
                } label: {
                    Label(
                        copiedURL ? "Stream URL Copied" : "Copy Stream URL",
                        systemImage: copiedURL ? "checkmark.circle.fill" : "doc.on.doc"
                    )
                    .foregroundStyle(copiedURL ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                    .frame(maxWidth: .infinity)
                }
                .lumenfinButton(.secondary)
            }
        }
        .padding(18)
        .frame(maxWidth: 460)
        .groupedCard(cornerRadius: 20)
        .padding(.horizontal, 24)
    }

    private func externalFallbackButton(
        _ title: String,
        icon: String,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: icon)
                    .font(.system(size: 13.5, weight: .semibold))
                Text(title)
                    .lineLimit(1)
                Spacer(minLength: 4)
                Image(systemName: "arrow.up.right")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }
            .frame(maxWidth: .infinity)
        }
        .lumenfinButton(.secondary, size: .small)
    }

    private func startSession(_ session: PlaybackSession) {
        metaHydrationTask?.cancel()
        if hydratedMeta?.id != session.meta.id || hydratedMeta?.kind != session.meta.kind {
            hydratedMeta = session.meta.videos.isEmpty ? nil : session.meta
        } else if !session.meta.videos.isEmpty {
            hydratedMeta = session.meta
        }
        let resolvedMeta = effectiveMeta
        nextEpisode = store.nextEpisode(for: resolvedMeta, after: session.episode)
        if isSeriesPlayback && resolvedMeta.videos.isEmpty {
            let sessionId = session.id
            let targetMeta = session.meta
            let currentEpisode = session.episode
            metaHydrationTask = Task {
                guard let loaded = try? await store.fetchFullMeta(for: targetMeta),
                      !Task.isCancelled,
                      !loaded.videos.isEmpty
                else {
                    return
                }
                await MainActor.run {
                    guard self.session.id == sessionId else { return }
                    self.hydratedMeta = loaded
                    self.nextEpisode = self.store.nextEpisode(for: loaded, after: currentEpisode)
                }
            }
        }
        didStopController = false
        promptedForRating = false
        hasMarkedWatchedThisSession = false
        copiedURL = false
        nextEpisodeError = nil
        dismissedNextEpisodePopup = false
        didTriggerAutoplayNext = false
        isScrubbing = false
        showControls = true
        activeExternalSubtitle = nil
        feedbackDismissTask?.cancel()
        feedbackToast = nil
        loadSkipSegments(for: session)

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

        controller.configurePreferences(
            audioChannels: appStore.audioChannels,
            playbackRate: Float(appStore.defaultPlaybackSpeed),
            preferredAudioLanguages: [appStore.primaryAudioLanguage, appStore.secondaryAudioLanguage],
            preferredSubtitleLanguages: [appStore.primarySubLanguage, appStore.secondarySubLanguage],
            assStyling: appStore.assStyling,
            backgroundPlayEnabled: appStore.backgroundPlayEnabled
        )

        let isSeriesSession = isSeriesPlayback
        controller.load(
            session: session,
            hdrMode: appStore.hdrMode,
            fillMode: appStore.videoFillMode
        ) { position, duration, ended in
            let autoWatched = WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: position,
                durationSeconds: duration,
                isSeriesEpisode: isSeriesSession,
                ended: ended
            )
            let shouldIncrement = autoWatched && !hasMarkedWatchedThisSession
            if shouldIncrement {
                hasMarkedWatchedThisSession = true
            }
            let resolvedWatched: Bool?
            if autoWatched {
                resolvedWatched = true
            } else if !hasMarkedWatchedThisSession && position > 1 {
                resolvedWatched = false
            } else {
                resolvedWatched = nil
            }
            appStore.recordProgress(
                meta: session.meta,
                episode: session.episode,
                stream: session.stream,
                positionSeconds: position,
                durationSeconds: duration,
                watched: resolvedWatched,
                incrementCompletion: shouldIncrement,
                immediateSync: ended || autoWatched,
                lastStream: savedStream
            )
        }
        scheduleControlsHide()
    }

    private func persistProgress(advancingToNextEpisode: Bool = false) {
        let duration = controller.duration
        guard duration.isFinite, duration > 1 else { return }
        let position = controller.currentTime
        guard position.isFinite, position >= 0 else { return }
        let autoWatched = advancingToNextEpisode
            ? WatchCompletionPolicy.shouldMarkWatchedWhenAdvancingNext(
                positionSeconds: position,
                durationSeconds: duration,
                ended: controller.didEndPlayback
            )
            : WatchCompletionPolicy.shouldMarkWatched(
                positionSeconds: position,
                durationSeconds: duration,
                isSeriesEpisode: isSeriesPlayback,
                ended: controller.didEndPlayback
            )
        let shouldIncrement = autoWatched && !hasMarkedWatchedThisSession
        if shouldIncrement {
            hasMarkedWatchedThisSession = true
        }
        let resolvedWatched: Bool?
        if autoWatched {
            resolvedWatched = true
        } else if !hasMarkedWatchedThisSession && position > 1 {
            resolvedWatched = false
        } else {
            resolvedWatched = nil
        }
        store.recordProgress(
            meta: session.meta,
            episode: session.episode,
            stream: session.stream,
            positionSeconds: position,
            durationSeconds: duration,
            watched: resolvedWatched,
            incrementCompletion: shouldIncrement,
            immediateSync: true,
            lastStream: SavedStream(from: session.stream)
        )
    }

    private func togglePlayPauseAndPersist() {
        let wasPlaying = controller.isPlaying
        controller.togglePlayPause()
        if wasPlaying {
            withAnimation(.easeInOut(duration: 0.2)) {
                showControls = true
            }
            hideControlsTask?.cancel()
        } else {
            scheduleControlsHide()
        }
    }

    private func closePlayer() {
        hideControlsTask?.cancel()
        if controller.isPipActive {
            controller.stopPictureInPicture()
        }
        if !didStopController {
            controller.pause()
            if !controller.didEndPlayback && !didPersistOnClose {
                didPersistOnClose = true
                persistProgress()
            }
        }
        if !promptedForRating && store.shouldPromptRating(
            for: effectiveMeta, videoId: session.videoId, completed: hasMarkedWatchedThisSession
        ) {
            closeAfterRating = true
            showRating = true
        } else {
            onClose()
        }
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
        guard canAutoHide else { return }
        let delaySeconds: Double = isLocked ? 2.5 : 4.0
        hideControlsTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(delaySeconds))
            guard !Task.isCancelled else { return }
            if canAutoHide {
                withAnimation(.easeInOut(duration: 0.25)) {
                    showControls = false
                }
            }
        }
    }

    private func openInExternalPlayer(_ player: PreferredPlayer) {
        guard let externalURL = player.externalURL(for: session.stream.url) else { return }
        controller.pause()
        persistProgress()
        openURL(externalURL)
    }

    private func copyStreamURL() {
        UIPasteboard.general.string = session.stream.url.absoluteString
        copiedURL = true
    }

    private func downloadCurrentVideo() {
        guard isVideoDownloadable else { return }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        let state = videoDownloadState
        if state == .completed {
            showDownloadFeedback(
                "Already downloaded",
                systemImage: "checkmark.circle.fill",
                isCompleted: true
            )
            return
        }
        if store.downloadManager.startVideoDownload(
            meta: effectiveMeta,
            episode: session.episode,
            stream: session.stream
        ) != nil {
            showDownloadFeedback(
                "Downloading video…",
                systemImage: "arrow.down.circle.fill",
                isCompleted: false
            )
        }
    }

    private func downloadSubtitle(_ track: SubtitleTrack) {
        guard track.url.isHTTPOrHTTPS else { return }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        let state = downloadState(for: track.url, kind: .subtitle)
        if state == .completed {
            showDownloadFeedback(
                "Subtitles already downloaded",
                systemImage: "checkmark.circle.fill",
                isCompleted: true
            )
            return
        }
        if store.downloadManager.startSubtitleDownload(
            meta: effectiveMeta,
            episode: session.episode,
            subtitle: track
        ) != nil {
            showDownloadFeedback(
                "Downloading subtitles…",
                systemImage: "arrow.down.circle.fill",
                isCompleted: false
            )
        }
    }

    private func showDownloadFeedback(
        _ message: String,
        systemImage: String,
        isCompleted: Bool
    ) {
        feedbackDismissTask?.cancel()
        let toast = PlayerFeedbackToast(
            id: UUID(),
            message: message,
            systemImage: systemImage,
            isCompleted: isCompleted
        )
        withAnimation(.spring(response: 0.28, dampingFraction: 0.86)) {
            feedbackToast = toast
        }
        let toastId = toast.id
        feedbackDismissTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(2.4))
            guard !Task.isCancelled else { return }
            if feedbackToast?.id == toastId {
                withAnimation(.easeInOut(duration: 0.22)) {
                    feedbackToast = nil
                }
            }
        }
    }

    private func downloadFeedbackBanner(_ toast: PlayerFeedbackToast) -> some View {
        VStack {
            HStack(spacing: 8) {
                Image(systemName: toast.systemImage)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(toast.isCompleted ? LumenfinTheme.action : LumenfinTheme.accent)

                Text(toast.message)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
            .nativeGlassSurface(in: Capsule())
            .shadow(color: Color.black.opacity(0.4), radius: 12, y: 4)
            .padding(.top, isHUDVisible ? 68 : 20)
            .animation(.easeInOut(duration: 0.2), value: isHUDVisible)

            Spacer(minLength: 0)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func switchToStream(_ chosenStream: StreamSource) {
        if chosenStream.external {
            controller.pause()
            persistProgress()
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

        store.startPlayback(meta: effectiveMeta, episode: session.episode, stream: chosenStream)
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

            let isAdvancingToNext = (episode.id == nextEpisode?.id)
            hideControlsTask?.cancel()
            persistProgress(advancingToNextEpisode: isAdvancingToNext)
            controller.stop()
            didStopController = true
            store.startPlayback(meta: effectiveMeta, episode: episode, stream: chosen)
            return nil
        } catch {
            return error.localizedDescription
        }
    }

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
        return code.isEmpty ? "Next Episode" : "Next \(code)"
    }

    private func formatRate(_ rate: Float) -> String {
        if rate == floor(rate) {
            return String(format: "%.1fx", rate)
        }
        return String(format: "%gx", rate)
    }
}

private struct PlayerTimelineRow: View {
    let controller: KSPlayerController
    let seekInterval: Int
    let skipSegments: [SkipSegment]
    @Binding var isScrubbing: Bool
    let onCancelAutoHide: () -> Void
    let onScheduleAutoHide: () -> Void

    @State private var scrubTime: Double = 0
    @State private var showTotalDuration = false

    private var displayedTime: Double {
        isScrubbing ? scrubTime : controller.currentTime
    }

    var body: some View {
        let duration = controller.duration
        let timeWidth: CGFloat = duration >= 3600 ? 72 : 48
        let remaining = max(duration - displayedTime, 0)

        HStack(spacing: 16) {
            Text(PlayerTimeFormatter.clock(displayedTime))
                .foregroundStyle(Color.white)
                .frame(width: timeWidth, alignment: .leading)

            PlayerScrubBar(
                currentTime: displayedTime,
                duration: duration,
                bufferedTime: controller.bufferedTime,
                seekInterval: seekInterval,
                skipSegments: skipSegments,
                onScrubStart: {
                    isScrubbing = true
                    scrubTime = controller.currentTime
                    onCancelAutoHide()
                },
                onScrubChange: { newTime in
                    scrubTime = newTime
                },
                onScrubCancel: {
                    isScrubbing = false
                    onScheduleAutoHide()
                },
                onScrubEnd: { finalTime in
                    isScrubbing = false
                    scrubTime = finalTime
                    controller.seek(to: finalTime)
                    onScheduleAutoHide()
                }
            )

            Button {
                showTotalDuration.toggle()
                onScheduleAutoHide()
            } label: {
                Text(
                    showTotalDuration
                        ? PlayerTimeFormatter.clock(duration)
                        : "-\(PlayerTimeFormatter.clock(remaining))"
                )
                .foregroundStyle(Color.white.opacity(0.9))
                .frame(width: timeWidth, height: 44, alignment: .trailing)
                .contentShape(Rectangle())
            }
            .buttonStyle(.borderless)
            .accessibilityLabel(showTotalDuration ? "Total Duration" : "Time Remaining")
            .accessibilityValue(PlayerTimeFormatter.clock(showTotalDuration ? duration : remaining))
            .accessibilityHint(showTotalDuration ? "Show time remaining" : "Show total duration")
        }
        .font(.system(size: 13, weight: .medium).monospacedDigit())
        .lineLimit(1)
    }
}

private struct PlayerSkipSegmentOverlay: View {
    let controller: KSPlayerController
    let segments: [SkipSegment]
    let hasNextEpisode: Bool
    let upNextWindowSeconds: Double
    let recentlySkippedSegmentId: String?
    let recentlySkippedAt: Date
    let isHUDVisible: Bool
    let onSkip: (SkipSegment) -> Void

    private var isUpNextActive: Bool {
        guard hasNextEpisode else { return false }
        if controller.didEndPlayback { return true }
        guard upNextWindowSeconds > 0 else { return false }
        return controller.duration > max(upNextWindowSeconds, 20)
            && controller.currentTime > 0
            && (controller.duration - controller.currentTime) <= upNextWindowSeconds
    }

    private var activeSegment: SkipSegment? {
        guard !isUpNextActive, !segments.isEmpty else { return nil }
        guard let segment = SkipSegmentResolver.activeSegment(
            in: segments,
            at: controller.currentTime
        ) else {
            return nil
        }
        if segment.id == recentlySkippedSegmentId,
           Date().timeIntervalSince(recentlySkippedAt) < 1.2 {
            return nil
        }
        return segment
    }

    var body: some View {
        let segment = activeSegment
        ZStack {
            if let segment {
                GeometryReader { proxy in
                    let hInset = max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing, 24)
                    let bottomInset = max(proxy.safeAreaInsets.bottom, 14)
                    let trailingPad = max(0, hInset - proxy.safeAreaInsets.trailing)
                    let bottomPad = max(0, bottomInset - proxy.safeAreaInsets.bottom)
                    let bottomOffset = isHUDVisible ? (bottomPad + 114) : (bottomPad + 22)

                    VStack {
                        Spacer(minLength: 0)
                        HStack {
                            Spacer(minLength: 0)
                            Button {
                                onSkip(segment)
                            } label: {
                                HStack(spacing: 8) {
                                    Text(segment.kind.buttonTitle)
                                        .font(.system(size: 14.5, weight: .bold))
                                        .foregroundStyle(LumenfinTheme.fgPrimary)

                                    Image(systemName: "forward.end.fill")
                                        .font(.system(size: 13, weight: .bold))
                                        .foregroundStyle(LumenfinTheme.fgPrimary)
                                }
                                .padding(.horizontal, 18)
                                .frame(minHeight: 44)
                                .nativeGlassSurface(in: Capsule())
                                .shadow(color: Color.black.opacity(0.35), radius: 10, y: 4)
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("skip-segment-button")
                            .accessibilityLabel(segment.kind.buttonTitle)
                            .padding(.trailing, trailingPad)
                            .padding(.bottom, bottomOffset)
                        }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .animation(.easeInOut(duration: 0.22), value: isHUDVisible)
                }
                .transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .animation(.spring(response: 0.28, dampingFraction: 0.86), value: segment?.id)
    }
}

private struct PlayerUpNextOverlay: View {
    let controller: KSPlayerController
    let episode: VideoEpisode
    let upNextWindowSeconds: Double
    let autoplayNextEpisode: Bool
    let isHUDVisible: Bool
    let isLoadingNextEpisode: Bool
    let onDismiss: () -> Void
    let onPlayNext: () -> Void

    private var isVisible: Bool {
        if controller.didEndPlayback {
            return true
        }
        guard upNextWindowSeconds > 0 else { return false }
        return controller.duration > max(upNextWindowSeconds, 20)
            && controller.currentTime > 0
            && (controller.duration - controller.currentTime) <= upNextWindowSeconds
    }

    private var countdownSeconds: Int {
        guard !controller.didEndPlayback, controller.duration.isFinite, controller.currentTime.isFinite else {
            return 0
        }
        return max(0, Int(ceil(controller.duration - controller.currentTime)))
    }

    var body: some View {
        let visible = isVisible
        ZStack {
            if visible {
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
                            popupCard
                                .padding(.trailing, trailingPad)
                                .padding(.bottom, popupBottomOffset)
                        }
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .animation(.easeInOut(duration: 0.22), value: isHUDVisible)
                }
                .transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .animation(.spring(response: 0.30, dampingFraction: 0.86), value: visible)
    }

    private var popupCard: some View {
        let code = episode.shortCode
        let trimmedTitle = episode.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let episodeDisplayTitle: String = {
            if !trimmedTitle.isEmpty {
                return trimmedTitle
            }
            return episode.episode > 0 ? "Episode \(episode.episode)" : "Next Episode"
        }()

        let countdownBadgeText: String = {
            if autoplayNextEpisode {
                if controller.didEndPlayback || countdownSeconds == 0 {
                    return isLoadingNextEpisode ? "Starting..." : "Playing next"
                }
                return "Playing in \(countdownSeconds)s"
            }
            return "Next Episode"
        }()

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                HStack(spacing: 5) {
                    Text(countdownBadgeText)
                        .font(.system(size: 10, weight: .bold).monospacedDigit())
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

                Button(action: onDismiss) {
                    Image(systemName: "xmark")
                        .font(.system(size: 10, weight: .bold))
                        .frame(width: 24, height: 24)
                }
                .lumenfinIconButton(size: .small, foreground: LumenfinTheme.fgSecondary)
                .accessibilityLabel("Dismiss Up Next")
            }

            Text(episodeDisplayTitle)
                .font(.system(size: 13.5, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)

            Button(action: onPlayNext) {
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
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity)
            }
            .lumenfinButton(.primary, size: .small)
            .disabled(isLoadingNextEpisode)
        }
        .padding(12)
        .frame(maxWidth: 276, alignment: .leading)
        .nativeGlassSurface(in: RoundedRectangle(cornerRadius: 16))
    }
}
