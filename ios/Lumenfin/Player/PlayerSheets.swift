import SwiftUI

public enum PlayerTracksTab: String, CaseIterable, Identifiable, Sendable {
    case audio
    case subtitles

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .audio: return "Audio"
        case .subtitles: return "Subtitles"
        }
    }

    public var systemImage: String {
        switch self {
        case .audio: return "speaker.wave.2.fill"
        case .subtitles: return "captions.bubble.fill"
        }
    }
}

public typealias TracksSheetTab = PlayerTracksTab

public enum PlayerEpisodesTab: String, CaseIterable, Identifiable, Hashable, Sendable {
    case episodes
    case streams

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .episodes: return "Episodes"
        case .streams: return "Streams"
        }
    }

    public var systemImage: String {
        switch self {
        case .episodes: return "list.bullet.rectangle"
        case .streams: return "play.square.stack.fill"
        }
    }
}

// MARK: - Tracks Sheet (Audio & Subtitles)

public struct PlayerTracksSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    private let controller: KSPlayerController
    private let session: PlaybackSession
    private let initialTab: PlayerTracksTab
    private let onClose: (@MainActor () -> Void)?

    @State private var selectedTab: PlayerTracksTab
    @State private var onlineSubtitles: [SubtitleTrack] = []
    @State private var isLoadingOnlineSubtitles = false
    @State private var hasLoadedOnlineSubtitles = false
    @State private var loadedExternalURLs: Set<URL> = []

    public init(
        controller: KSPlayerController,
        session: PlaybackSession,
        initialTab: PlayerTracksTab = .audio,
        onClose: (@MainActor () -> Void)? = nil
    ) {
        self.controller = controller
        self.session = session
        self.initialTab = initialTab
        self.onClose = onClose
        self._selectedTab = State(initialValue: initialTab)
    }

    private func closeSheet() {
        if let onClose {
            onClose()
        } else {
            dismiss()
        }
    }

    public var body: some View {
        VStack(spacing: 0) {
            segmentedTabBar
                .padding(.horizontal, 16)
                .padding(.bottom, 10)

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 16) {
                    switch selectedTab {
                    case .audio:
                        audioTabContent
                    case .subtitles:
                        subtitlesTabContent
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 12)
                .padding(.bottom, 16)
            }
        }
        .modifier(PlayerSheetNavigation(title: "Audio & Subtitles", subtitle: session.displayTitle, onClose: closeSheet))
        .onChange(of: initialTab) { _, newTab in
            selectedTab = newTab
        }
        .task(id: session.videoId) {
            await loadOnlineSubtitles()
        }
    }

    private var segmentedTabBar: some View {
        Picker("Track Type", selection: $selectedTab) {
            ForEach(PlayerTracksTab.allCases) { tab in
                Text(tab.title).tag(tab)
            }
        }
        .pickerStyle(.segmented)
    }

    // MARK: Audio Tab

    @ViewBuilder
    private var audioTabContent: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("AUDIO TRACKS")

            if controller.audioTracks.isEmpty {
                emptySectionCard("No audio tracks detected for this stream yet.")
            } else {
                VStack(spacing: 6) {
                    ForEach(controller.audioTracks) { track in
                        trackRow(
                            title: track.displayName,
                            subtitle: secondarySubtitle(for: track),
                            badge: track.codec.trimmingCharacters(in: .whitespacesAndNewlines).uppercased(),
                            isExternal: track.isExternal,
                            isSelected: controller.selectedAudioTrackId == track.id
                        ) {
                            controller.selectAudioTrack(id: track.id)
                        }
                    }
                }
            }
        }

        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("AUDIO CHANNELS")

            VStack(alignment: .leading, spacing: 9) {
                Picker("Audio Channels", selection: Binding(
                    get: { store.audioChannels },
                    set: {
                        store.audioChannels = $0
                        controller.setAudioChannels($0)
                    }
                )) {
                    ForEach(AudioChannels.allCases) { channel in
                        Text(channel.label).tag(channel)
                    }
                }
                .pickerStyle(.segmented)

                Text(store.audioChannels.summary)
                    .font(.system(size: 11.5))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }
            .padding(11)
            .groupedCard(cornerRadius: 12)
        }
    }

    // MARK: Subtitles Tab

    @ViewBuilder
    private var subtitlesTabContent: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("EMBEDDED & LOADED")

            VStack(spacing: 6) {
                trackRow(
                    title: "Off",
                    subtitle: "Disable subtitles",
                    badge: "",
                    isExternal: false,
                    isSelected: controller.selectedSubtitleTrackId == nil
                ) {
                    controller.selectSubtitleTrack(id: nil)
                }

                ForEach(controller.subtitleTracks) { track in
                    trackRow(
                        title: track.displayName,
                        subtitle: secondarySubtitle(for: track),
                        badge: track.codec.trimmingCharacters(in: .whitespacesAndNewlines).uppercased(),
                        isExternal: track.isExternal,
                        isSelected: controller.selectedSubtitleTrackId == track.id
                    ) {
                        controller.selectSubtitleTrack(id: track.id)
                    }
                }
            }
        }

        VStack(alignment: .leading, spacing: 8) {
            HStack {
                sectionTitle("ONLINE ADD-ON SUBTITLES")
                Spacer()
                if isLoadingOnlineSubtitles {
                    ProgressView()
                        .controlSize(.small)
                        .tint(LumenfinTheme.accent)
                }
            }

            if isLoadingOnlineSubtitles && onlineSubtitles.isEmpty {
                emptySectionCard("Searching installed subtitle add-ons...")
            } else if onlineSubtitles.isEmpty {
                emptySectionCard(
                    hasLoadedOnlineSubtitles
                        ? "No online subtitles returned by installed add-ons."
                        : "Add-on subtitles will appear here."
                )
            } else {
                VStack(spacing: 6) {
                    ForEach(onlineSubtitles) { sub in
                        let formattedLang = PlayerTrack.formatLanguage(sub.lang)
                        let displayTitle = formattedLang.isEmpty ? "Subtitle" : formattedLang
                        let isLoaded = loadedExternalURLs.contains(sub.url)
                        trackRow(
                            title: displayTitle,
                            subtitle: sub.url.host ?? sub.url.lastPathComponent,
                            badge: subtitleFormatExtension(sub.url),
                            isExternal: true,
                            isSelected: isLoaded
                        ) {
                            controller.addExternalSubtitle(
                                url: sub.url,
                                title: displayTitle,
                                lang: sub.lang
                            )
                            loadedExternalURLs.insert(sub.url)
                        }
                    }
                }
            }
        }

        subtitleStylingSection
    }

    private var subtitleStylingSection: some View {
        let appearance = store.subtitleAppearance
        return VStack(alignment: .leading, spacing: 8) {
            sectionTitle("SUBTITLE STYLING & SYNC")

            VStack(spacing: 12) {
                subtitlePreviewBanner(appearance)

                Divider().overlay(LumenfinTheme.borderSubtle)

                // Font Size (14pt - 44pt)
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Text("Font Size")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        Text("\(Int(appearance.fontSize.rounded()))pt")
                            .font(.system(size: 12, weight: .bold).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.accent)

                        if abs(appearance.fontSize - 24.0) > 0.5 {
                            Button("Reset") {
                                updateSubtitleAppearance { $0.fontSize = 24.0 }
                            }
                            .lumenfinButton(.secondary, size: .small)
                        }
                    }

                    Stepper("Font Size", value: Binding(
                        get: { store.subtitleAppearance.fontSize },
                        set: { size in updateSubtitleAppearance { $0.fontSize = size } }
                    ), in: SubtitleAppearance.fontSizeRange, step: 2)
                    .labelsHidden()

                    Slider(
                        value: Binding(
                            get: { store.subtitleAppearance.fontSize },
                            set: { newValue in
                                updateSubtitleAppearance { $0.fontSize = newValue.rounded() }
                            }
                        ),
                        in: SubtitleAppearance.fontSizeRange,
                        step: 1.0
                    )
                    .tint(LumenfinTheme.accent)
                }

                Divider().overlay(LumenfinTheme.borderSubtle)

                // Bold Toggle & Text Color Presets
                VStack(alignment: .leading, spacing: 8) {
                    Toggle("Bold", isOn: Binding(
                        get: { store.subtitleAppearance.isBold },
                        set: { bold in updateSubtitleAppearance { $0.isBold = bold } }
                    ))
                    .tint(LumenfinTheme.accent)

                    HStack {
                        Text("Text Color")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        Picker("Text Color", selection: Binding(
                            get: { store.subtitleAppearance.color },
                            set: { value in updateSubtitleAppearance { $0.color = value } }
                        )) {
                            ForEach(SubtitleColorPreset.allCases) { preset in
                                Label {
                                    Text(preset.title)
                                } icon: {
                                    LumenfinColorSwatch.circleImage(hex: preset.hexRGB)
                                }
                                .tag(preset)
                            }
                        }
                        .pickerStyle(.menu)
                        .labelsHidden()
                        .tint(LumenfinTheme.accent)
                    }
                }

                Divider().overlay(LumenfinTheme.borderSubtle)

                // Outline Color
                VStack(alignment: .leading, spacing: 6) {
                    Text("Outline Color")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Picker("Outline Color", selection: Binding(get: { store.subtitleOutlineColor }, set: { store.subtitleOutlineColor = $0 })) {
                        ForEach(SubtitleOutlineColor.allCases) { outline in
                            Text(outline.label).tag(outline)
                        }
                    }
                    .pickerStyle(.segmented)
                }

                Divider().overlay(LumenfinTheme.borderSubtle)

                // Background Color & Opacity (0% - 85%)
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text("Background Color")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        Picker("Background Color", selection: Binding(get: { store.subtitleBackgroundColor }, set: { store.subtitleBackgroundColor = $0 })) {
                            ForEach(SubtitleBackgroundColor.allCases) { bg in
                                Text(bg.label).tag(bg)
                            }
                        }
                        .pickerStyle(.menu)
                        .labelsHidden()
                        .tint(LumenfinTheme.accent)
                    }

                    HStack(spacing: 6) {
                        Text("Background Opacity")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        Text("\(Int((appearance.backgroundOpacity * 100).rounded()))%")
                            .font(.system(size: 12, weight: .bold).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.accent)
                    }

                    Slider(
                        value: Binding(
                            get: { store.subtitleAppearance.backgroundOpacity },
                            set: { newValue in
                                let snapped = (newValue * 20).rounded() / 20
                                updateSubtitleAppearance { $0.backgroundOpacity = snapped }
                            }
                        ),
                        in: SubtitleAppearance.backgroundOpacityRange,
                        step: 0.05
                    )
                    .tint(LumenfinTheme.accent)
                }

                Divider().overlay(LumenfinTheme.borderSubtle)

                // Vertical Position (8 - 120)
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Text("Vertical Position")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        Text("\(Int(appearance.verticalMargin.rounded()))pt")
                            .font(.system(size: 12, weight: .bold).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.accent)

                        if abs(appearance.verticalMargin - 28.0) > 1.0 {
                            Button("Reset") {
                                updateSubtitleAppearance { $0.verticalMargin = 28.0 }
                            }
                            .lumenfinButton(.secondary, size: .small)
                        }
                    }

                    Slider(
                        value: Binding(
                            get: { store.subtitleAppearance.verticalMargin },
                            set: { newValue in
                                updateSubtitleAppearance { $0.verticalMargin = newValue.rounded() }
                            }
                        ),
                        in: SubtitleAppearance.verticalMarginRange,
                        step: 2.0
                    )
                    .tint(LumenfinTheme.accent)
                }

                Divider().overlay(LumenfinTheme.borderSubtle)

                // ASS/SSA Styling Toggle
                Toggle(
                    isOn: Binding(
                        get: { store.assStyling },
                        set: { newValue in
                            store.assStyling = newValue
                            controller.setAssStyling(newValue)
                        }
                    )
                ) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("ASS / Styled Subtitles")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Text("Keep embedded formatting, or strip to plain text")
                            .font(.system(size: 11))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .lineLimit(2)
                    }
                }
                .tint(LumenfinTheme.accent)

                Divider().overlay(LumenfinTheme.borderSubtle)

                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("Sync Delay")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        Text(formatDelay(controller.subtitleDelay))
                            .font(.system(size: 12, weight: .bold).monospacedDigit())
                            .foregroundStyle(
                                abs(controller.subtitleDelay) > 0.01
                                    ? LumenfinTheme.accent
                                    : LumenfinTheme.fgSecondary
                            )
                    }

                    HStack {
                        Button("Reset") { controller.setSubtitleDelay(0) }
                            .lumenfinButton(.secondary, size: .small)
                        Spacer()
                        Stepper("Sync Delay", value: Binding(
                            get: { clampDelay(controller.subtitleDelay) },
                            set: { controller.setSubtitleDelay($0) }
                        ), in: -60.0...60.0, step: 0.25)
                        .labelsHidden()
                    }

                    Slider(
                        value: Binding(
                            get: { clampDelay(controller.subtitleDelay) },
                            set: { newValue in
                                let snapped = (newValue * 4).rounded() / 4
                                controller.setSubtitleDelay(clampDelay(snapped))
                            }
                        ),
                        in: -60.0...60.0,
                        step: 0.25
                    )
                    .tint(LumenfinTheme.accent)
                }
            }
            .padding(11)
            .groupedCard(cornerRadius: 12)
        }
    }

    private func subtitlePreviewBanner(_ appearance: SubtitleAppearance) -> some View {
        let previewSize = CGFloat(min(max(appearance.fontSize * 0.72, 12.0), 24.0))
        let bgColor = store.subtitleBackgroundColor
        let presetAlpha = Double(bgColor.hexRGBA & 0xFF) / 255.0
        let hasBackdrop = bgColor != .none && appearance.backgroundOpacity > 0.01 && presetAlpha > 0.01
        let bgFill = Color(
            hex: bgColor.hexRGBA >> 8,
            alpha: min(max(presetAlpha * (appearance.backgroundOpacity / 0.70), 0.0), 0.96)
        )
        let outline = store.subtitleOutlineColor
        let outlineShadowColor: Color = outline == .none
            ? .clear
            : Color(hex: outline.hexRGBA >> 8, alpha: Double(outline.hexRGBA & 0xFF) / 255.0)

        return ZStack {
            RoundedRectangle(cornerRadius: 9, style: .continuous)
                .fill(Color.black.opacity(0.62))
                .overlay(
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )

            Text("Subtitle Preview")
                .font(.system(size: previewSize, weight: appearance.isBold ? .bold : .medium))
                .foregroundStyle(Color(hex: appearance.color.hexRGB))
                .lineLimit(1)
                .shadow(color: outlineShadowColor.opacity(0.95), radius: 1.2, x: 0, y: 1)
                .shadow(color: outlineShadowColor.opacity(0.8), radius: 2, x: 0, y: 0)
                .padding(.horizontal, hasBackdrop ? 10 : 4)
                .padding(.vertical, hasBackdrop ? 4 : 2)
                .background {
                    if hasBackdrop {
                        RoundedRectangle(cornerRadius: 6, style: .continuous)
                            .fill(bgFill)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
        }
        .frame(maxWidth: .infinity)
        .frame(minHeight: 44)
    }

    private func updateSubtitleAppearance(_ mutate: (inout SubtitleAppearance) -> Void) {
        var updated = store.subtitleAppearance
        mutate(&updated)
        store.subtitleAppearance = updated
    }

    private func trackRow(
        title: String,
        subtitle: String?,
        badge: String,
        isExternal: Bool,
        isSelected: Bool,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 5) {
                        Text(title)
                            .font(.system(size: 13.5, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .lineLimit(1)

                        if !badge.isEmpty && !title.localizedCaseInsensitiveContains(badge) {
                            Text(badge)
                                .font(.system(size: 9.5, weight: .bold, design: .monospaced))
                                .foregroundStyle(isSelected ? LumenfinTheme.accent : LumenfinTheme.fgSecondary)
                                .fixedSize()
                                .padding(.horizontal, 5)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule(style: .continuous)
                                        .fill(isSelected ? LumenfinTheme.accentSoft : LumenfinTheme.surfaceStrong)
                                )
                        }

                        if isExternal {
                            Text("ADD-ON")
                                .font(.system(size: 8.5, weight: .bold))
                                .foregroundStyle(LumenfinTheme.action)
                                .fixedSize()
                                .padding(.horizontal, 5)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule(style: .continuous)
                                        .fill(LumenfinTheme.actionSoft)
                                )
                        }
                    }

                    if let subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.system(size: 11))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(isSelected ? LumenfinTheme.accent : LumenfinTheme.fgMuted)
            }
        }
        .nativeGlassButton()
        .accessibilityAddTraits(isSelected ? .isSelected : [])
        .buttonBorderShape(.roundedRectangle(radius: 12))
    }

    private func secondarySubtitle(for track: PlayerTrack) -> String? {
        let lang = PlayerTrack.formatLanguage(track.language)
        if !lang.isEmpty, !track.displayName.localizedCaseInsensitiveContains(lang) {
            return lang
        }
        return nil
    }

    private func subtitleFormatExtension(_ url: URL) -> String {
        let ext = url.pathExtension.trimmingCharacters(in: .whitespacesAndNewlines).uppercased()
        return ext.isEmpty || ext.count > 5 ? "SUB" : ext
    }

    private func clampDelay(_ value: Double) -> Double {
        min(max(value, -60.0), 60.0)
    }

    private func formatDelay(_ seconds: Double) -> String {
        if abs(seconds) < 0.005 {
            return "0.00s"
        }
        return String(format: "%+.2fs", seconds)
    }

    private func loadOnlineSubtitles() async {
        isLoadingOnlineSubtitles = true
        defer {
            isLoadingOnlineSubtitles = false
            hasLoadedOnlineSubtitles = true
        }
        let fetched = await store.fetchSubtitles(kind: session.meta.kind, videoId: session.videoId)
        var seen = Set<String>()
        var merged: [SubtitleTrack] = []
        for sub in session.stream.subtitles + fetched {
            if seen.insert(sub.url.absoluteString).inserted {
                merged.append(sub)
            }
        }
        onlineSubtitles = merged
    }
}

// MARK: - Settings Sheet

public struct PlayerSettingsSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    private let controller: KSPlayerController
    private let session: PlaybackSession
    @Binding private var showTelemetry: Bool
    private let copiedURL: Bool
    private let onOpenExternalPlayer: @MainActor (PreferredPlayer) -> Void
    private let onCopyStreamURL: @MainActor () -> Void
    private let onClose: (@MainActor () -> Void)?

    private let seekSteps: [Int] = [5, 10, 15, 30]
    private let speedPresets: [Float] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5]

    public init(
        controller: KSPlayerController,
        session: PlaybackSession,
        showTelemetry: Binding<Bool>,
        copiedURL: Bool,
        onOpenExternalPlayer: @escaping @MainActor (PreferredPlayer) -> Void,
        onCopyStreamURL: @escaping @MainActor () -> Void,
        onClose: (@MainActor () -> Void)? = nil
    ) {
        self.controller = controller
        self.session = session
        self._showTelemetry = showTelemetry
        self.copiedURL = copiedURL
        self.onOpenExternalPlayer = onOpenExternalPlayer
        self.onCopyStreamURL = onCopyStreamURL
        self.onClose = onClose
    }

    private func closeSheet() {
        if let onClose {
            onClose()
        } else {
            dismiss()
        }
    }

    public var body: some View {
        VStack(spacing: 0) {
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 16) {
                    seekStepSection
                    playbackSpeedSection
                    videoAndColorSection
                    externalPlayersSection
                }
                .padding(.horizontal, 16)
                .padding(.top, 12)
                .padding(.bottom, 16)
            }
        }
        .modifier(PlayerSheetNavigation(title: "Playback Settings", subtitle: session.displayTitle, onClose: closeSheet))
    }

    private var seekStepSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("SEEK STEP")

            Picker("Seek Step", selection: Binding(get: { store.seekIntervalSeconds }, set: { store.seekIntervalSeconds = $0 })) {
                ForEach(seekSteps, id: \.self) { step in
                    Text("\(step)s").tag(step)
                }
            }
            .pickerStyle(.segmented)
        }
    }

    private var playbackSpeedSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("PLAYBACK SPEED")

            HStack {
                Text("Speed")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer()

                Picker("Playback Speed", selection: Binding(
                    get: { controller.playbackRate },
                    set: {
                        store.defaultPlaybackSpeed = Double($0)
                        controller.setRate($0)
                    }
                )) {
                    ForEach(speedPresets, id: \.self) { rate in
                        Text(formatRate(rate)).tag(rate)
                    }
                }
                .pickerStyle(.menu)
                .labelsHidden()
                .tint(LumenfinTheme.accent)
            }
            .padding(11)
            .groupedCard(cornerRadius: 12)
        }
    }

    private var videoAndColorSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("VIDEO & COLOR")

            VStack(alignment: .leading, spacing: 11) {
                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Aspect Ratio")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Text(controller.fillMode == .fill ? "Crop to fill screen" : "Original aspect")
                            .font(.system(size: 11))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .lineLimit(1)
                    }

                    Spacer(minLength: 6)

                    Picker("Aspect Ratio", selection: Binding(
                        get: { controller.fillMode },
                        set: {
                            store.videoFillMode = $0
                            controller.setFillMode($0)
                        }
                    )) {
                        ForEach(VideoFillMode.allCases) { mode in
                            Text(mode.label).tag(mode)
                        }
                    }
                    .pickerStyle(.segmented)
                }

                Divider().overlay(LumenfinTheme.borderSubtle)

                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("HDR & Tone-Mapping")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)

                        Spacer(minLength: 8)

                        Picker("HDR & Tone-Mapping", selection: Binding(
                            get: { controller.hdrMode },
                            set: {
                                store.hdrMode = $0
                                controller.setHDRMode($0)
                            }
                        )) {
                            ForEach(HDRMode.allCases) { mode in
                                Text(mode.label).tag(mode)
                            }
                        }
                        .pickerStyle(.menu)
                        .labelsHidden()
                        .tint(LumenfinTheme.accent)
                    }

                    Text(controller.hdrMode.summary)
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }

                Divider().overlay(LumenfinTheme.borderSubtle)

                Toggle(isOn: $showTelemetry) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Quality Stats Overlay")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Text("Resolution, decode pipeline, HDR/EDR & drops")
                            .font(.system(size: 11))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .lineLimit(2)
                    }
                }
                .tint(LumenfinTheme.accent)

                streamInfoSummaryRow
            }
            .padding(11)
            .groupedCard(cornerRadius: 12)
        }
    }

    private var streamInfoSummaryRow: some View {
        let resolution = controller.telemetry.resolutionLabel
        let addon = session.stream.addonName.trimmingCharacters(in: .whitespacesAndNewlines)

        return HStack(spacing: 8) {
            Text(resolution == "—" ? (addon.isEmpty ? "Live Stream" : addon) : "\(resolution) · \(addon.isEmpty ? "Stream" : addon)")
                .font(.system(size: 11, weight: .medium, design: .monospaced))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .lineLimit(1)
                .truncationMode(.tail)

            Spacer(minLength: 0)
        }
        .padding(.horizontal, 9)
        .padding(.vertical, 6)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(LumenfinTheme.surface)
        )
    }

    private var externalPlayersSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("EXTERNAL PLAYERS")

            VStack(spacing: 6) {
                LazyVGrid(
                    columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 2),
                    spacing: 6
                ) {
                    externalPlayerTile(title: "Infuse", icon: "play.rectangle.fill") {
                        closeSheet()
                        onOpenExternalPlayer(.infuse)
                    }
                    externalPlayerTile(title: "VLC", icon: "film.fill") {
                        closeSheet()
                        onOpenExternalPlayer(.vlc)
                    }
                    externalPlayerTile(title: "Outplayer", icon: "play.circle.fill") {
                        closeSheet()
                        onOpenExternalPlayer(.outplayer)
                    }
                    externalPlayerTile(title: "VidHub", icon: "tv.fill") {
                        closeSheet()
                        onOpenExternalPlayer(.vidhub)
                    }
                }

                externalPlayerRow(
                    title: copiedURL ? "Stream URL Copied" : "Copy Stream URL",
                    icon: copiedURL ? "checkmark.circle.fill" : "doc.on.doc",
                    accentColor: copiedURL ? LumenfinTheme.action : LumenfinTheme.fgPrimary
                ) {
                    onCopyStreamURL()
                }
            }
        }
    }

    private func externalPlayerTile(
        title: String,
        icon: String,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 7) {
                Image(systemName: icon)
                    .font(.system(size: 13.5, weight: .semibold))
                    .frame(width: 18)

                Text(title)
                    .lineLimit(1)

                Spacer(minLength: 2)

                Image(systemName: "arrow.up.right")
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }
            .frame(maxWidth: .infinity)
        }
        .lumenfinButton(.secondary, size: .small)
    }

    private func externalPlayerRow(
        title: String,
        icon: String,
        accentColor: Color = LumenfinTheme.fgPrimary,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: icon)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(accentColor)
                    .frame(width: 20)

                Text(title)
                    .foregroundStyle(accentColor)

                Spacer()

                Image(systemName: "doc.on.clipboard")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }
            .frame(maxWidth: .infinity)
        }
        .lumenfinButton(.secondary)
    }

    private func formatRate(_ rate: Float) -> String {
        if rate == floor(rate) {
            return String(format: "%.1fx", rate)
        }
        return String(format: "%gx", rate)
    }
}

// MARK: - Episodes & Streams Side Sheet

public struct PlayerEpisodesSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    private enum StreamFilter: Hashable {
        case all
        case torbox
    }

    private enum StreamLoadState {
        case idle
        case loading
        case loaded([StreamSource])
        case failed(String)
    }

    private let session: PlaybackSession
    private let initialTab: PlayerEpisodesTab
    private let onClose: (@MainActor () -> Void)?
    private let onSelectEpisode: @MainActor (VideoEpisode) async -> String?
    private let onSelectStream: @MainActor (StreamSource) -> Void

    @State private var selectedTab: PlayerEpisodesTab
    @State private var fullMeta: MediaMeta
    @State private var selectedSeason: Int?
    @State private var loadingEpisodeId: String?
    @State private var errorMessage: String?

    @State private var streamLoadState: StreamLoadState = .idle
    @State private var loadedStreamsVideoId: String?
    @State private var streamFilter: StreamFilter = .all
    @State private var streamReloadToken = UUID()

    public init(
        session: PlaybackSession,
        initialTab: PlayerEpisodesTab = .episodes,
        onClose: (@MainActor () -> Void)? = nil,
        onSelectEpisode: @escaping @MainActor (VideoEpisode) async -> String?,
        onSelectStream: @escaping @MainActor (StreamSource) -> Void
    ) {
        self.session = session
        self.initialTab = initialTab
        self.onClose = onClose
        self.onSelectEpisode = onSelectEpisode
        self.onSelectStream = onSelectStream
        let startsAsSeries = session.meta.isSeries || session.episode != nil || !session.meta.videos.isEmpty
        self._selectedTab = State(initialValue: startsAsSeries ? initialTab : .streams)
        self._fullMeta = State(initialValue: session.meta)
        self._selectedSeason = State(initialValue: session.episode?.season ?? session.meta.seasons.first)
    }

    private var isSeries: Bool {
        fullMeta.isSeries || session.episode != nil || !fullMeta.videos.isEmpty
    }

    private var effectiveTab: PlayerEpisodesTab {
        isSeries ? selectedTab : .streams
    }

    private var activeSeason: Int? {
        if let selectedSeason, fullMeta.seasons.contains(selectedSeason) {
            return selectedSeason
        }
        return session.episode?.season ?? fullMeta.seasons.first
    }

    private var allStreams: [StreamSource] {
        if case .loaded(let streams) = streamLoadState {
            return streams
        }
        return []
    }

    private var torBoxStreams: [StreamSource] {
        allStreams.filter(\.isTorBox)
    }

    private var filteredStreams: [StreamSource] {
        switch streamFilter {
        case .all:
            return allStreams
        case .torbox:
            return torBoxStreams
        }
    }

    private var streamsTaskKey: String {
        "\(session.videoId)::\(effectiveTab.rawValue)::\(streamReloadToken.uuidString)"
    }

    private func closeSheet() {
        if let onClose {
            onClose()
        } else {
            dismiss()
        }
    }

    public var body: some View {
        VStack(spacing: 0) {
            if isSeries {
                browsePicker
                    .padding(.horizontal, 16)
                    .padding(.bottom, 10)
            }

            if effectiveTab == .episodes {
                if !fullMeta.seasons.isEmpty {
                    seasonPicker
                        .padding(.horizontal, 16)
                        .padding(.bottom, 10)
                }

                if let errorMessage {
                    HStack(spacing: 8) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .font(.caption)
                            .foregroundStyle(LumenfinTheme.warning)
                        Text(errorMessage)
                            .font(.system(size: 11.5))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .lineLimit(2)
                        Spacer()
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .background(LumenfinTheme.dangerSoft)
                }
            } else if !torBoxStreams.isEmpty {
                streamFilterBar
                    .padding(.horizontal, 16)
                    .padding(.bottom, 10)
            }

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

            switch effectiveTab {
            case .episodes:
                episodesTabContent
            case .streams:
                streamsTabContent
            }
        }
        .modifier(PlayerSheetNavigation(title: effectiveTab.title, subtitle: session.displayTitle, onClose: closeSheet))
        .onChange(of: initialTab) { _, newTab in
            selectedTab = isSeries ? newTab : .streams
        }
        .task(id: session.meta.id) {
            guard isSeries, fullMeta.videos.isEmpty else { return }
            if let loaded = try? await store.fetchFullMeta(for: session.meta), !loaded.videos.isEmpty {
                fullMeta = loaded
                if selectedSeason == nil {
                    selectedSeason = session.episode?.season ?? loaded.seasons.first
                }
            }
        }
        .task(id: streamsTaskKey) {
            guard effectiveTab == .streams else { return }
            if loadedStreamsVideoId == session.videoId, case .loaded = streamLoadState {
                return
            }
            await loadStreams()
        }
    }

    private var browsePicker: some View {
        Picker("Browse", selection: $selectedTab) {
            ForEach(PlayerEpisodesTab.allCases) { tab in
                Text(tab.title).tag(tab)
            }
        }
        .pickerStyle(.segmented)
    }

    @ViewBuilder
    private var episodesTabContent: some View {
        if let season = activeSeason {
            let episodes = fullMeta.episodes(in: season)
            ScrollView(.vertical, showsIndicators: false) {
                LazyVStack(spacing: 8) {
                    ForEach(episodes) { episode in
                        episodeRow(episode)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 12)
                .padding(.bottom, 16)
            }
        } else {
            VStack(spacing: 8) {
                Image(systemName: "film.stack")
                    .font(.system(size: 26, weight: .light))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                Text("No episodes available.")
                    .font(.system(size: 13))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .padding(.horizontal, 16)
        }
    }

    // MARK: Streams Tab

    private var streamFilterBar: some View {
        Picker("Stream Filter", selection: $streamFilter) {
            Text("All (\(allStreams.count))").tag(StreamFilter.all)
            Text("TorBox (\(torBoxStreams.count))").tag(StreamFilter.torbox)
        }
        .pickerStyle(.segmented)
    }

    @ViewBuilder
    private var streamsTabContent: some View {
        switch streamLoadState {
        case .idle, .loading:
            VStack(spacing: 10) {
                ProgressView()
                    .controlSize(.regular)
                    .tint(LumenfinTheme.accent)
                Text("Fetching streams from add-ons...")
                    .font(.system(size: 12.5))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .padding(.horizontal, 16)

        case .failed(let message):
            VStack(spacing: 10) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.system(size: 24))
                    .foregroundStyle(LumenfinTheme.warning)
                Text("Failed to Load Streams")
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                Text(message)
                    .font(.system(size: 11.5))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .multilineTextAlignment(.center)
                    .lineLimit(3)
                retryStreamsButton
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .padding(.horizontal, 16)

        case .loaded:
            if filteredStreams.isEmpty {
                VStack(spacing: 10) {
                    Image(systemName: "play.square.stack")
                        .font(.system(size: 26, weight: .light))
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                    Text("No Streams Available")
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text("Installed add-ons returned no matching streams.")
                        .font(.system(size: 11.5))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .multilineTextAlignment(.center)
                    retryStreamsButton
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .padding(.horizontal, 16)
            } else {
                ScrollView(.vertical, showsIndicators: false) {
                    LazyVStack(spacing: 8) {
                        ForEach(filteredStreams) { stream in
                            streamRow(stream)
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
                    .padding(.bottom, 16)
                }
            }
        }
    }

    private var retryStreamsButton: some View {
        Button {
            loadedStreamsVideoId = nil
            streamReloadToken = UUID()
        } label: {
            Label("Retry", systemImage: "arrow.clockwise")
        }
        .lumenfinButton(.secondary, size: .small)
    }

    private func streamRow(_ stream: StreamSource) -> some View {
        let isCurrent = stream.url == session.stream.url
        let trimmedName = stream.name.trimmingCharacters(in: .whitespacesAndNewlines)
        let formattedDesc = formatStreamDescription(stream.description)

        return Button {
            guard !isCurrent else {
                closeSheet()
                return
            }
            onSelectStream(stream)
            closeSheet()
        } label: {
            HStack(alignment: .center, spacing: 10) {
                VStack(alignment: .leading, spacing: 5) {
                    streamBadgeRow(for: stream, isCurrent: isCurrent)

                    if !trimmedName.isEmpty {
                        Text(trimmedName)
                            .font(.system(size: 13, weight: .bold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                    }

                    if !formattedDesc.isEmpty {
                        Text(formattedDesc)
                            .font(.system(size: 11))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(3)
                            .multilineTextAlignment(.leading)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                Image(systemName: isCurrent ? "waveform" : (stream.external ? "arrow.up.right" : "play.fill"))
                    .font(.system(size: isCurrent ? 12 : 12.5, weight: .bold))
                    .foregroundStyle(
                        isCurrent
                            ? LumenfinTheme.accent
                            : (stream.external ? LumenfinTheme.fgPrimary : LumenfinTheme.action)
                    )
                    .frame(width: 30, height: 30)
                    .background(
                        Circle()
                            .fill(
                                isCurrent
                                    ? LumenfinTheme.accentSoft
                                    : (stream.external ? LumenfinTheme.surface : LumenfinTheme.actionSoft)
                            )
                            .overlay(
                                Circle()
                                    .strokeBorder(
                                        isCurrent
                                            ? LumenfinTheme.accentBorder
                                            : (stream.external ? LumenfinTheme.borderMedium : LumenfinTheme.actionBorder),
                                        lineWidth: 1
                                    )
                            )
                    )
            }
        }
        .nativeGlassButton()
        .accessibilityAddTraits(isCurrent ? .isSelected : [])
        .buttonBorderShape(.roundedRectangle(radius: 12))
    }

    private func streamBadgeRow(for stream: StreamSource, isCurrent: Bool) -> some View {
        HStack(spacing: 5) {
            if isCurrent {
                Text("PLAYING")
                    .font(.system(size: 8.5, weight: .bold))
                    .foregroundStyle(Color.white)
                    .fixedSize()
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.accent)
                    )
            }

            ForEach(stream.qualityBadges, id: \.self) { badge in
                let style = streamBadgeStyle(for: badge)
                Text(badge)
                    .font(.system(size: 9.5, weight: .bold))
                    .foregroundStyle(style.fg)
                    .fixedSize()
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(
                        Capsule(style: .continuous)
                            .fill(style.bg)
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(style.border, lineWidth: 1)
                            )
                    )
            }

            if !stream.addonName.isEmpty {
                Text(stream.addonName)
                    .font(.system(size: 9.5, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .lineLimit(1)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.surfaceStrong)
                    )
            }

            Spacer(minLength: 0)
        }
    }

    private func streamBadgeStyle(for badge: String) -> (fg: Color, bg: Color, border: Color) {
        switch badge {
        case "4K", "DV", "HDR10+", "HDR":
            return (LumenfinTheme.accent, LumenfinTheme.accentSoft, LumenfinTheme.accentBorder)
        case "TorBox":
            return (LumenfinTheme.action, LumenfinTheme.actionSoft, LumenfinTheme.actionBorder)
        default:
            return (LumenfinTheme.fgPrimary, LumenfinTheme.surfaceStrong, LumenfinTheme.borderSubtle)
        }
    }

    private func formatStreamDescription(_ raw: String) -> String {
        raw
            .split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
            .joined(separator: "\n")
    }

    private func loadStreams() async {
        streamLoadState = .loading
        streamFilter = .all
        do {
            let fetched = try await store.fetchStreams(kind: session.meta.kind, videoId: session.videoId)
            loadedStreamsVideoId = session.videoId
            streamLoadState = .loaded(fetched)
        } catch is CancellationError {
            return
        } catch {
            streamLoadState = .failed(error.localizedDescription)
        }
    }

    private var seasonPicker: some View {
        Picker("Season", selection: Binding(
            get: { activeSeason },
            set: { selectedSeason = $0 }
        )) {
            ForEach(fullMeta.seasons, id: \.self) { season in
                Text(season == 0 ? "Specials" : "Season \(season)").tag(Optional(season))
            }
        }
        .pickerStyle(.menu)
        .lumenfinButton(.secondary, size: .small)
    }

    private func episodeRow(_ episode: VideoEpisode) -> some View {
        let isCurrent = episode.id == session.episode?.id
        let isWatched = store.isEpisodeWatched(metaId: fullMeta.id, videoId: episode.id)
        let isLoading = loadingEpisodeId == episode.id

        return Button {
            guard !isCurrent, loadingEpisodeId == nil else { return }
            Task {
                loadingEpisodeId = episode.id
                errorMessage = nil
                let failure = await onSelectEpisode(episode)
                loadingEpisodeId = nil
                if let failure {
                    errorMessage = failure
                } else {
                    closeSheet()
                }
            }
        } label: {
            HStack(alignment: .center, spacing: 10) {
                episodeThumbnail(episode, isCurrent: isCurrent, isLoading: isLoading)

                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 5) {
                        Text(String(format: "E%02d", episode.episode))
                            .font(.system(size: 10, weight: .bold).monospacedDigit())
                            .foregroundStyle(isCurrent ? Color.white : LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 5.5)
                            .padding(.vertical, 2)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(isCurrent ? LumenfinTheme.accent : LumenfinTheme.surfaceStrong)
                            )

                        if isCurrent {
                            Text("PLAYING")
                                .font(.system(size: 8.5, weight: .bold))
                                .foregroundStyle(LumenfinTheme.accent)
                                .padding(.horizontal, 5.5)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule(style: .continuous)
                                        .fill(LumenfinTheme.accentSoft)
                                )
                        }

                        if isWatched {
                            Image(systemName: "checkmark.circle.fill")
                                .font(.system(size: 11.5))
                                .foregroundStyle(LumenfinTheme.action)
                                .accessibilityLabel("Watched")
                        }
                    }

                    Text(episode.title.isEmpty ? "Episode \(episode.episode)" : episode.title)
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)

                    if let desc = episode.description?.trimmingCharacters(in: .whitespacesAndNewlines),
                       !desc.isEmpty {
                        Text(desc)
                            .font(.system(size: 11))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .nativeGlassButton()
        .accessibilityAddTraits(isCurrent ? .isSelected : [])
        .buttonBorderShape(.roundedRectangle(radius: 12))
        .disabled(loadingEpisodeId != nil && !isLoading)
    }

    private func episodeThumbnail(_ episode: VideoEpisode, isCurrent: Bool, isLoading: Bool) -> some View {
        let thumbURL = episode.thumbnail ?? fullMeta.background ?? fullMeta.poster
        return Color.clear
            .frame(width: 88, height: 50)
            .overlay {
                if let thumbURL {
                    AsyncImage(url: thumbURL) { phase in
                        switch phase {
                        case .success(let image):
                            image
                                .resizable()
                                .scaledToFill()
                        case .failure, .empty:
                            LumenfinTheme.cardBg
                        @unknown default:
                            LumenfinTheme.cardBg
                        }
                    }
                } else {
                    LumenfinTheme.cardBg
                }
            }
            .overlay {
                Circle()
                    .fill(LumenfinTheme.overlayBadge)
                    .frame(width: 24, height: 24)
                    .overlay {
                        if isLoading {
                            ProgressView()
                                .controlSize(.mini)
                                .tint(.white)
                        } else {
                            Image(systemName: isCurrent ? "waveform" : "play.fill")
                                .font(.system(size: 10, weight: .bold))
                                .foregroundStyle(isCurrent ? LumenfinTheme.accent : LumenfinTheme.fgPrimary)
                                .offset(x: isCurrent ? 0 : 1)
                        }
                    }
            }
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .strokeBorder(isCurrent ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle, lineWidth: 1)
            )
    }
}

private struct PlayerSheetNavigation: ViewModifier {
    let title: String
    let subtitle: String
    let onClose: @MainActor () -> Void

    func body(content: Content) -> some View {
        NavigationStack {
            Group {
                if #available(iOS 26, *) {
                    content.navigationSubtitle(subtitle)
                } else {
                    VStack {
                        Text(subtitle).font(.caption).lineLimit(1)
                        content
                    }
                }
            }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close", systemImage: "xmark", action: onClose)
                        .tint(LumenfinTheme.fgPrimary)
                }
            }
        }
        .tint(LumenfinTheme.accent)
        .preferredColorScheme(.dark)
    }
}

@MainActor
private func sectionTitle(_ title: String) -> some View {
    Text(title)
        .font(.system(size: 10.5, weight: .bold))
        .tracking(0.8)
        .foregroundStyle(LumenfinTheme.fgTertiary)
}

@MainActor
private func emptySectionCard(_ message: String) -> some View {
    Text(message)
        .font(.system(size: 12.5))
        .foregroundStyle(LumenfinTheme.fgSecondary)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(11)
        .groupedCard(cornerRadius: 11)
}
