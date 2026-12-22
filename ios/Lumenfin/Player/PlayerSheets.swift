import SwiftUI
import UIKit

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
}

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
}

private enum SubtitlePanelSection: String, CaseIterable, Identifiable {
    case tracks
    case style
    case sync

    var id: String { rawValue }

    var title: String {
        switch self {
        case .tracks: return "Tracks"
        case .style: return "Style"
        case .sync: return "Sync"
        }
    }

    var systemImage: String {
        switch self {
        case .tracks: return "captions.bubble"
        case .style: return "textformat.size"
        case .sync: return "clock.arrow.2.circlepath"
        }
    }
}

public struct PlayerTracksSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    private let controller: KSPlayerController
    private let session: PlaybackSession
    private let initialTab: PlayerTracksTab
    private let onClose: (@MainActor () -> Void)?
    private let activeExternalSubtitle: SubtitleTrack?
    private let onSelectExternalSubtitle: (@MainActor (SubtitleTrack) -> Void)?
    private let onDownloadSubtitle: (@MainActor (SubtitleTrack) -> Void)?

    @State private var selectedTab: PlayerTracksTab
    @State private var subtitleSection: SubtitlePanelSection = .tracks
    @State private var selectedOnlineLanguage: String = "All"
    @State private var onlineSubtitles: [SubtitleTrack] = []
    @State private var isLoadingOnlineSubtitles = false
    @State private var hasLoadedOnlineSubtitles = false
    @State private var loadedExternalURLs: Set<URL> = []
    @State private var selectedExternalSubtitle: SubtitleTrack?
    @State private var localFeedbackMessage: String?
    @State private var localFeedbackTask: Task<Void, Never>?

    public init(
        controller: KSPlayerController,
        session: PlaybackSession,
        initialTab: PlayerTracksTab = .audio,
        onClose: (@MainActor () -> Void)? = nil,
        activeExternalSubtitle: SubtitleTrack? = nil,
        onSelectExternalSubtitle: (@MainActor (SubtitleTrack) -> Void)? = nil,
        onDownloadSubtitle: (@MainActor (SubtitleTrack) -> Void)? = nil
    ) {
        self.controller = controller
        self.session = session
        self.initialTab = initialTab
        self.onClose = onClose
        self.activeExternalSubtitle = activeExternalSubtitle
        self.onSelectExternalSubtitle = onSelectExternalSubtitle
        self.onDownloadSubtitle = onDownloadSubtitle
        self._selectedTab = State(initialValue: initialTab)
        self._selectedExternalSubtitle = State(initialValue: activeExternalSubtitle)
        var seen = Set<String>()
        var initialSubtitles: [SubtitleTrack] = []
        for sub in session.stream.subtitles {
            if seen.insert(sub.url.absoluteString).inserted {
                initialSubtitles.append(sub)
            }
        }
        self._onlineSubtitles = State(initialValue: initialSubtitles)
    }

    private func closeSheet() {
        if let onClose {
            onClose()
        } else {
            dismiss()
        }
    }

    private var onlineLanguages: [String] {
        var langs: [String] = []
        var seen = Set<String>()
        for sub in onlineSubtitles {
            let formatted = PlayerTrack.formatLanguage(sub.lang)
            let label = formatted.isEmpty ? "Other" : formatted
            if seen.insert(label).inserted {
                langs.append(label)
            }
        }
        return langs.count > 1 ? ["All"] + langs : []
    }

    private var filteredOnlineSubtitles: [SubtitleTrack] {
        guard selectedOnlineLanguage != "All" else { return onlineSubtitles }
        return onlineSubtitles.filter { sub in
            let formatted = PlayerTrack.formatLanguage(sub.lang)
            let label = formatted.isEmpty ? "Other" : formatted
            return label == selectedOnlineLanguage
        }
    }

    private var downloadableSubtitleTarget: SubtitleTrack? {
        if let selectedExternalSubtitle, isHTTPDownloadableURL(selectedExternalSubtitle.url) {
            return selectedExternalSubtitle
        }
        if let activeExternalSubtitle, isHTTPDownloadableURL(activeExternalSubtitle.url) {
            return activeExternalSubtitle
        }
        if let firstFiltered = filteredOnlineSubtitles.first(where: { isHTTPDownloadableURL($0.url) }) {
            return firstFiltered
        }
        return onlineSubtitles.first(where: { isHTTPDownloadableURL($0.url) })
    }

    public var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 7) {
                segmentedTabBar

                if selectedTab == .subtitles {
                    subtitleSubTabBar
                }
            }
            .padding(.horizontal, 14)
            .padding(.top, 0)
            .padding(.bottom, 8)

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 14) {
                    switch selectedTab {
                    case .audio:
                        audioTabContent
                    case .subtitles:
                        switch subtitleSection {
                        case .tracks:
                            subtitleTracksContent
                        case .style:
                            subtitleStyleContent
                        case .sync:
                            subtitleSyncContent
                        }
                    }
                }
                .padding(.horizontal, 14)
                .padding(.top, 12)
                .padding(.bottom, 18)
            }
        }
        .modifier(PlayerSheetNavigation(title: "Audio & Subtitles", onClose: closeSheet))
        .onChange(of: initialTab) { _, newTab in
            selectedTab = newTab
        }
        .onChange(of: activeExternalSubtitle) { _, newTrack in
            if let newTrack {
                selectedExternalSubtitle = newTrack
            }
        }
        .onDisappear {
            localFeedbackTask?.cancel()
        }
        .task(id: "\(session.videoId)::\(selectedTab == .subtitles)") {
            guard selectedTab == .subtitles, !hasLoadedOnlineSubtitles else { return }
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

    private var subtitleSubTabBar: some View {
        HStack(spacing: 6) {
            ForEach(SubtitlePanelSection.allCases) { section in
                let isSelected = subtitleSection == section
                Button {
                    withAnimation(.snappy(duration: 0.18)) {
                        subtitleSection = section
                    }
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: section.systemImage)
                            .font(.system(size: 11, weight: .semibold))
                        Text(section.title)
                            .font(.system(size: 12, weight: .semibold))
                            .lineLimit(1)
                    }
                    .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgSecondary)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 7)
                    .background(
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .fill(isSelected ? LumenfinTheme.accent : Color.white.opacity(0.06))
                            .overlay(
                                RoundedRectangle(cornerRadius: 9, style: .continuous)
                                    .strokeBorder(
                                        isSelected ? LumenfinTheme.accentHover : LumenfinTheme.borderSubtle,
                                        lineWidth: 1
                                    )
                            )
                    )
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
        }
    }

    @ViewBuilder
    private var audioTabContent: some View {
        VStack(alignment: .leading, spacing: 7) {
            sectionTitle("AUDIO TRACKS")

            if controller.audioTracks.isEmpty {
                emptySectionCard("No audio tracks detected for this stream yet.")
            } else {
                drawerGroupedCard {
                    ForEach(Array(controller.audioTracks.enumerated()), id: \.element.id) { index, track in
                        if index > 0 {
                            drawerRowDivider
                        }
                        drawerTrackRow(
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

        VStack(alignment: .leading, spacing: 7) {
            sectionTitle("AUDIO CHANNELS")

            VStack(alignment: .leading, spacing: 8) {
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
                    .font(.system(size: 11))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }
            .padding(11)
            .drawerCardSurface()
        }
    }

    @ViewBuilder
    private var subtitleTracksContent: some View {
        VStack(alignment: .leading, spacing: 7) {
            sectionTitle("EMBEDDED & LOADED")

            drawerGroupedCard {
                drawerTrackRow(
                    title: "Off",
                    subtitle: "Disable subtitles",
                    badge: "",
                    isExternal: false,
                    isSelected: controller.selectedSubtitleTrackId == nil
                ) {
                    controller.selectSubtitleTrack(id: nil)
                }

                ForEach(controller.subtitleTracks) { track in
                    drawerRowDivider
                    drawerTrackRow(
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

        VStack(alignment: .leading, spacing: 7) {
            HStack {
                sectionTitle("ONLINE SUBTITLES")
                Spacer()
                if isLoadingOnlineSubtitles {
                    ProgressView()
                        .controlSize(.small)
                        .tint(LumenfinTheme.accent)
                }
            }

            if !onlineLanguages.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(onlineLanguages, id: \.self) { lang in
                            let selected = selectedOnlineLanguage == lang
                            Button {
                                selectedOnlineLanguage = lang
                            } label: {
                                Text(lang)
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(selected ? Color.white : LumenfinTheme.fgSecondary)
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 5)
                                    .background(
                                        Capsule(style: .continuous)
                                            .fill(selected ? LumenfinTheme.accent : Color.white.opacity(0.06))
                                            .overlay(
                                                Capsule(style: .continuous)
                                                    .strokeBorder(
                                                        selected ? LumenfinTheme.accentHover : LumenfinTheme.borderSubtle,
                                                        lineWidth: 1
                                                    )
                                            )
                                    )
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }

            if let localFeedbackMessage {
                HStack(spacing: 6) {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.action)
                    Text(localFeedbackMessage)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 11)
                .padding(.vertical, 8)
                .drawerCardSurface()
            }

            if let target = downloadableSubtitleTarget {
                let targetState = subtitleDownloadState(for: target.url)
                let targetLang = PlayerTrack.formatLanguage(target.lang)
                let targetTitle = targetLang.isEmpty ? subtitleFormatExtension(target.url) : "\(targetLang) · \(subtitleFormatExtension(target.url))"
                Button {
                    triggerSubtitleDownload(target)
                } label: {
                    HStack(spacing: 9) {
                        Image(systemName: targetState == .none ? "arrow.down.circle" : "checkmark.circle.fill")
                            .font(.system(size: 15, weight: .semibold))
                            .foregroundStyle(downloadStateTint(targetState))
                            .frame(width: 20)

                        VStack(alignment: .leading, spacing: 1.5) {
                            Text(L10n.tr(.playerDownloadSubtitles))
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .lineLimit(1)
                            Text(targetTitle)
                                .font(.system(size: 11))
                                .foregroundStyle(LumenfinTheme.fgTertiary)
                                .lineLimit(1)
                        }

                        Spacer(minLength: 6)

                        if targetState == .completed {
                            Text(L10n.tr(.downloadsCompleted))
                                .font(.system(size: 10.5, weight: .semibold))
                                .foregroundStyle(LumenfinTheme.action)
                        } else if targetState == .inProgress {
                            Text(L10n.tr(.downloadsInProgress))
                                .font(.system(size: 10.5, weight: .semibold))
                                .foregroundStyle(LumenfinTheme.accent)
                        } else {
                            Image(systemName: "arrow.down")
                                .font(.system(size: 11, weight: .semibold))
                                .foregroundStyle(LumenfinTheme.fgTertiary)
                        }
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 9)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .drawerCardSurface()
            }

            if isLoadingOnlineSubtitles && onlineSubtitles.isEmpty {
                emptySectionCard("Searching installed subtitle add-ons...")
            } else if filteredOnlineSubtitles.isEmpty {
                emptySectionCard(
                    hasLoadedOnlineSubtitles
                        ? "No online subtitles returned by installed add-ons."
                        : "Add-on subtitles will appear here."
                )
            } else {
                drawerGroupedCard {
                    ForEach(Array(filteredOnlineSubtitles.enumerated()), id: \.element.id) { index, sub in
                        if index > 0 {
                            drawerRowDivider
                        }
                        onlineSubtitleRow(sub)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var subtitleStyleContent: some View {
        SubtitlePreviewStage(
            appearance: store.subtitleAppearance,
            backgroundColor: store.subtitleBackgroundColor,
            outlineColor: store.subtitleOutlineColor,
            assStyling: store.assStyling,
            compact: true
        )

        SubtitleStyleEditor(compact: true) { newValue in
            controller.setAssStyling(newValue)
        }
    }

    @ViewBuilder
    private var subtitleSyncContent: some View {
        let delay = controller.subtitleDelay
        let isOffset = abs(delay) > 0.005

        VStack(spacing: 10) {
            VStack(spacing: 3) {
                Text(formatDelay(delay))
                    .font(.system(size: 26, weight: .bold, design: .rounded).monospacedDigit())
                    .foregroundStyle(isOffset ? LumenfinTheme.accent : LumenfinTheme.fgPrimary)

                Text(syncStatusDescription(for: delay))
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }
            .frame(maxWidth: .infinity)
            .padding(.vertical, 2)

            HStack(spacing: 6) {
                syncNudgeButton("-1.0s") {
                    controller.setSubtitleDelay(clampDelay(delay - 1.0))
                }
                syncNudgeButton("-0.25s") {
                    controller.setSubtitleDelay(clampDelay(delay - 0.25))
                }
                syncNudgeButton("Reset", highlighted: isOffset) {
                    controller.setSubtitleDelay(0)
                }
                .disabled(!isOffset)
                syncNudgeButton("+0.25s") {
                    controller.setSubtitleDelay(clampDelay(delay + 0.25))
                }
                syncNudgeButton("+1.0s") {
                    controller.setSubtitleDelay(clampDelay(delay + 1.0))
                }
            }

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("Fine Adjust")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                    Spacer()
                    Text("-60s to +60s")
                        .font(.system(size: 10.5, weight: .medium).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgTertiary)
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
        .padding(13)
        .drawerCardSurface()
    }

    private func syncNudgeButton(
        _ title: String,
        highlighted: Bool = false,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 11.5, weight: .semibold).monospacedDigit())
                .foregroundStyle(highlighted ? Color.white : LumenfinTheme.fgPrimary)
                .lineLimit(1)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 8)
                .background(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(highlighted ? LumenfinTheme.accent : LumenfinTheme.surface)
                        .overlay(
                            RoundedRectangle(cornerRadius: 8, style: .continuous)
                                .strokeBorder(
                                    highlighted ? LumenfinTheme.accentHover : LumenfinTheme.borderSubtle,
                                    lineWidth: 1
                                )
                        )
                )
        }
        .buttonStyle(.plain)
    }

    private func syncStatusDescription(for seconds: Double) -> String {
        if abs(seconds) < 0.005 {
            return "Subtitles are in sync"
        }
        return seconds > 0
            ? "Subtitles appear later than audio"
            : "Subtitles appear earlier than audio"
    }

    private func onlineSubtitleRow(_ sub: SubtitleTrack) -> some View {
        let formattedLang = PlayerTrack.formatLanguage(sub.lang)
        let displayTitle = formattedLang.isEmpty ? "Subtitle" : formattedLang
        let isLoaded = loadedExternalURLs.contains(sub.url) || selectedExternalSubtitle?.url == sub.url
        let canDownload = isHTTPDownloadableURL(sub.url)
        let dlState: PlayerSheetDownloadState = canDownload ? subtitleDownloadState(for: sub.url) : .none

        return HStack(spacing: 0) {
            drawerTrackRow(
                title: displayTitle,
                subtitle: sub.url.host ?? sub.url.lastPathComponent,
                badge: subtitleFormatExtension(sub.url),
                isExternal: true,
                isSelected: isLoaded,
                applySelectionBackground: false
            ) {
                controller.addExternalSubtitle(
                    url: sub.url,
                    title: displayTitle,
                    lang: sub.lang
                )
                loadedExternalURLs.insert(sub.url)
                selectedExternalSubtitle = sub
                onSelectExternalSubtitle?(sub)
            }

            if canDownload {
                Button {
                    triggerSubtitleDownload(sub)
                } label: {
                    Image(systemName: dlState == .none ? "arrow.down.circle" : "checkmark.circle.fill")
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(downloadStateTint(dlState))
                        .frame(width: 38, height: 42)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.trailing, 4)
                .accessibilityLabel("\(L10n.tr(.playerDownloadSubtitles)): \(displayTitle)")
            }
        }
        .background(isLoaded ? LumenfinTheme.accentSoft.opacity(0.65) : Color.clear)
    }

    private func subtitleDownloadState(for url: URL) -> PlayerSheetDownloadState {
        sheetDownloadState(for: url, kind: .subtitle, in: store.downloadManager)
    }

    private func triggerSubtitleDownload(_ track: SubtitleTrack) {
        if let onDownloadSubtitle {
            onDownloadSubtitle(track)
            return
        }
        guard isHTTPDownloadableURL(track.url) else { return }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        if subtitleDownloadState(for: track.url) == .completed {
            showLocalFeedback("Subtitles already downloaded")
            return
        }
        if store.downloadManager.startSubtitleDownload(
            meta: session.meta,
            episode: session.episode,
            subtitle: track
        ) != nil {
            showLocalFeedback("Downloading subtitles…")
        }
    }

    private func showLocalFeedback(_ message: String) {
        localFeedbackTask?.cancel()
        withAnimation(.easeInOut(duration: 0.2)) {
            localFeedbackMessage = message
        }
        localFeedbackTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(2.4))
            guard !Task.isCancelled else { return }
            withAnimation(.easeInOut(duration: 0.2)) {
                localFeedbackMessage = nil
            }
        }
    }

    private func drawerTrackRow(
        title: String,
        subtitle: String?,
        badge: String,
        isExternal: Bool,
        isSelected: Bool,
        applySelectionBackground: Bool = true,
        action: @escaping @MainActor () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 5) {
                        Text(title)
                            .font(.system(size: 13.5, weight: isSelected ? .semibold : .medium))
                            .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgPrimary)
                            .lineLimit(1)

                        if !badge.isEmpty && !title.localizedCaseInsensitiveContains(badge) {
                            Text(badge)
                                .font(.system(size: 9, weight: .bold, design: .monospaced))
                                .foregroundStyle(isSelected ? LumenfinTheme.accent : LumenfinTheme.fgSecondary)
                                .fixedSize()
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1.5)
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
                                .padding(.vertical, 1.5)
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
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .background((applySelectionBackground && isSelected) ? LumenfinTheme.accentSoft.opacity(0.65) : Color.clear)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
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
    private let activeExternalSubtitle: SubtitleTrack?
    private let onDownloadVideo: (@MainActor () -> Void)?
    private let onDownloadSubtitle: (@MainActor (SubtitleTrack) -> Void)?

    @State private var localFeedbackMessage: String?
    @State private var localFeedbackTask: Task<Void, Never>?

    private let seekSteps: [Int] = [5, 10, 15, 30]
    private let speedPresets: [Float] = [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5]

    public init(
        controller: KSPlayerController,
        session: PlaybackSession,
        showTelemetry: Binding<Bool>,
        copiedURL: Bool,
        onOpenExternalPlayer: @escaping @MainActor (PreferredPlayer) -> Void,
        onCopyStreamURL: @escaping @MainActor () -> Void,
        onClose: (@MainActor () -> Void)? = nil,
        activeExternalSubtitle: SubtitleTrack? = nil,
        onDownloadVideo: (@MainActor () -> Void)? = nil,
        onDownloadSubtitle: (@MainActor (SubtitleTrack) -> Void)? = nil
    ) {
        self.controller = controller
        self.session = session
        self._showTelemetry = showTelemetry
        self.copiedURL = copiedURL
        self.onOpenExternalPlayer = onOpenExternalPlayer
        self.onCopyStreamURL = onCopyStreamURL
        self.onClose = onClose
        self.activeExternalSubtitle = activeExternalSubtitle
        self.onDownloadVideo = onDownloadVideo
        self.onDownloadSubtitle = onDownloadSubtitle
    }

    private var isVideoDownloadable: Bool {
        isHTTPDownloadableURL(session.stream.url)
    }

    private var downloadableSubtitleTarget: SubtitleTrack? {
        if let activeExternalSubtitle, isHTTPDownloadableURL(activeExternalSubtitle.url) {
            return activeExternalSubtitle
        }
        return session.stream.subtitles.first(where: { isHTTPDownloadableURL($0.url) })
    }

    private func closeSheet() {
        if let onClose {
            onClose()
        } else {
            dismiss()
        }
    }

    public var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 14) {
                playbackSpeedSection
                seekStepSection
                videoAndColorSection
                if isVideoDownloadable || downloadableSubtitleTarget != nil {
                    downloadsSection
                }
                externalPlayersSection
            }
            .padding(.horizontal, 14)
            .padding(.top, 10)
            .padding(.bottom, 18)
        }
        .modifier(PlayerSheetNavigation(title: "Playback Settings", onClose: closeSheet))
        .onDisappear {
            localFeedbackTask?.cancel()
        }
    }

    private var playbackSpeedSection: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                sectionTitle("PLAYBACK SPEED")
                Spacer()
                Text(formatRate(controller.playbackRate))
                    .font(.system(size: 11.5, weight: .bold).monospacedDigit())
                    .foregroundStyle(LumenfinTheme.accent)
            }

            LazyVGrid(
                columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 4),
                spacing: 6
            ) {
                ForEach(speedPresets, id: \.self) { rate in
                    let selected = abs(controller.playbackRate - rate) < 0.01
                    Button {
                        store.defaultPlaybackSpeed = Double(rate)
                        controller.setRate(rate)
                    } label: {
                        Text(formatRate(rate))
                            .font(.system(size: 12, weight: .semibold).monospacedDigit())
                            .foregroundStyle(selected ? Color.white : LumenfinTheme.fgPrimary)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 8)
                            .background(
                                RoundedRectangle(cornerRadius: 8, style: .continuous)
                                    .fill(selected ? LumenfinTheme.accent : LumenfinTheme.surface)
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                                            .strokeBorder(
                                                selected ? LumenfinTheme.accentHover : LumenfinTheme.borderSubtle,
                                                lineWidth: 1
                                            )
                                    )
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(selected ? .isSelected : [])
                }
            }
            .padding(10)
            .drawerCardSurface()
        }
    }

    private var seekStepSection: some View {
        VStack(alignment: .leading, spacing: 7) {
            sectionTitle("SEEK STEP")

            Picker("Seek Step", selection: Binding(get: { store.seekIntervalSeconds }, set: { store.seekIntervalSeconds = $0 })) {
                ForEach(seekSteps, id: \.self) { step in
                    Text("\(step)s").tag(step)
                }
            }
            .pickerStyle(.segmented)
        }
    }

    private var videoAndColorSection: some View {
        VStack(alignment: .leading, spacing: 7) {
            sectionTitle("VIDEO & DISPLAY")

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

                    Spacer(minLength: 8)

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
                    .frame(width: 136)
                }

                Divider().overlay(LumenfinTheme.borderSubtle)

                VStack(alignment: .leading, spacing: 5) {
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
                        .font(.system(size: 11))
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }

                Divider().overlay(LumenfinTheme.borderSubtle)

                Toggle(isOn: Binding(
                    get: { store.backgroundPlayEnabled },
                    set: {
                        store.backgroundPlayEnabled = $0
                        controller.setBackgroundPlayEnabled($0)
                    }
                )) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Background Play")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Text("Continue audio when backgrounded or screen is locked")
                            .font(.system(size: 11))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .lineLimit(2)
                    }
                }
                .tint(LumenfinTheme.accent)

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
            .drawerCardSurface()
        }
    }

    private var streamInfoSummaryRow: some View {
        let resolution = controller.telemetry.resolutionLabel
        let addon = session.stream.addonName.trimmingCharacters(in: .whitespacesAndNewlines)

        return HStack(spacing: 8) {
            Image(systemName: "film")
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(LumenfinTheme.fgTertiary)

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
                .fill(Color.white.opacity(0.05))
        )
    }

    private var downloadsSection: some View {
        let videoState = sheetDownloadState(for: session.stream.url, kind: .video, in: store.downloadManager)
        let subTarget = downloadableSubtitleTarget

        return VStack(alignment: .leading, spacing: 7) {
            sectionTitle(L10n.tr(.navDownloads).uppercased())

            VStack(spacing: 8) {
                if isVideoDownloadable {
                    Button {
                        triggerVideoDownload()
                    } label: {
                        HStack(spacing: 8) {
                            Image(systemName: videoState == .none ? "arrow.down.circle" : "checkmark.circle.fill")
                                .font(.system(size: 14, weight: .semibold))
                                .foregroundStyle(downloadStateTint(videoState))
                                .frame(width: 18)

                            Text(L10n.tr(.playerDownloadVideo))
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .lineLimit(1)

                            Spacer(minLength: 6)

                            downloadTrailingBadge(for: videoState)
                        }
                        .padding(.horizontal, 6)
                        .padding(.vertical, 4)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }

                if let subTarget {
                    let subState = sheetDownloadState(for: subTarget.url, kind: .subtitle, in: store.downloadManager)
                    let langLabel = PlayerTrack.formatLanguage(subTarget.lang)

                    if isVideoDownloadable {
                        Divider().overlay(LumenfinTheme.borderSubtle)
                    }

                    Button {
                        triggerSubtitleDownload(subTarget)
                    } label: {
                        HStack(spacing: 8) {
                            Image(systemName: subState == .none ? "arrow.down.circle" : "checkmark.circle.fill")
                                .font(.system(size: 14, weight: .semibold))
                                .foregroundStyle(downloadStateTint(subState))
                                .frame(width: 18)

                            VStack(alignment: .leading, spacing: 1) {
                                Text(L10n.tr(.playerDownloadSubtitles))
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundStyle(LumenfinTheme.fgPrimary)
                                    .lineLimit(1)

                                if !langLabel.isEmpty {
                                    Text(langLabel)
                                        .font(.system(size: 11))
                                        .foregroundStyle(LumenfinTheme.fgTertiary)
                                        .lineLimit(1)
                                }
                            }

                            Spacer(minLength: 6)

                            downloadTrailingBadge(for: subState)
                        }
                        .padding(.horizontal, 6)
                        .padding(.vertical, 4)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }

                if let localFeedbackMessage {
                    Divider().overlay(LumenfinTheme.borderSubtle)

                    HStack(spacing: 6) {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.action)
                        Text(localFeedbackMessage)
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(1)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                }
            }
            .padding(10)
            .drawerCardSurface()
        }
    }

    @ViewBuilder
    private func downloadTrailingBadge(for state: PlayerSheetDownloadState) -> some View {
        switch state {
        case .completed:
            Text(L10n.tr(.downloadsCompleted))
                .font(.system(size: 10.5, weight: .semibold))
                .foregroundStyle(LumenfinTheme.action)
        case .inProgress:
            Text(L10n.tr(.downloadsInProgress))
                .font(.system(size: 10.5, weight: .semibold))
                .foregroundStyle(LumenfinTheme.accent)
        case .none:
            Image(systemName: "arrow.down")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgTertiary)
        }
    }

    private func triggerVideoDownload() {
        if let onDownloadVideo {
            onDownloadVideo()
            return
        }
        guard isVideoDownloadable else { return }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        if sheetDownloadState(for: session.stream.url, kind: .video, in: store.downloadManager) == .completed {
            showLocalFeedback("Already downloaded")
            return
        }
        if store.downloadManager.startVideoDownload(
            meta: session.meta,
            episode: session.episode,
            stream: session.stream
        ) != nil {
            showLocalFeedback("Downloading video…")
        }
    }

    private func triggerSubtitleDownload(_ track: SubtitleTrack) {
        if let onDownloadSubtitle {
            onDownloadSubtitle(track)
            return
        }
        guard isHTTPDownloadableURL(track.url) else { return }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        if sheetDownloadState(for: track.url, kind: .subtitle, in: store.downloadManager) == .completed {
            showLocalFeedback("Subtitles already downloaded")
            return
        }
        if store.downloadManager.startSubtitleDownload(
            meta: session.meta,
            episode: session.episode,
            subtitle: track
        ) != nil {
            showLocalFeedback("Downloading subtitles…")
        }
    }

    private func showLocalFeedback(_ message: String) {
        localFeedbackTask?.cancel()
        withAnimation(.easeInOut(duration: 0.2)) {
            localFeedbackMessage = message
        }
        localFeedbackTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(2.4))
            guard !Task.isCancelled else { return }
            withAnimation(.easeInOut(duration: 0.2)) {
                localFeedbackMessage = nil
            }
        }
    }

    private var externalPlayersSection: some View {
        VStack(alignment: .leading, spacing: 7) {
            sectionTitle("OPEN IN EXTERNAL PLAYER")

            VStack(spacing: 8) {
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

                Divider().overlay(LumenfinTheme.borderSubtle)

                Button(action: onCopyStreamURL) {
                    HStack(spacing: 8) {
                        Image(systemName: copiedURL ? "checkmark.circle.fill" : "doc.on.doc")
                            .font(.system(size: 13.5, weight: .semibold))
                            .foregroundStyle(copiedURL ? LumenfinTheme.action : LumenfinTheme.fgSecondary)
                            .frame(width: 18)

                        Text(copiedURL ? "Stream URL Copied" : "Copy Stream URL")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(copiedURL ? LumenfinTheme.action : LumenfinTheme.fgPrimary)

                        Spacer()

                        Image(systemName: "doc.on.clipboard")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                    }
                    .padding(.horizontal, 6)
                    .padding(.vertical, 4)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            .padding(10)
            .drawerCardSurface()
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
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .frame(width: 18)

                Text(title)
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                Spacer(minLength: 2)

                Image(systemName: "arrow.up.right")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 9)
            .frame(maxWidth: .infinity)
            .background(
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(LumenfinTheme.surface)
                    .overlay(
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                    )
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func formatRate(_ rate: Float) -> String {
        if rate == floor(rate) {
            return String(format: "%.1fx", rate)
        }
        return String(format: "%gx", rate)
    }
}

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
                    .padding(.horizontal, 14)
                    .padding(.bottom, 8)
            }

            if effectiveTab == .episodes {
                if !fullMeta.seasons.isEmpty {
                    let seasonStats = activeSeason.map { store.seasonWatchStats(for: fullMeta, season: $0) }
                    HStack(spacing: 8) {
                        seasonPicker
                        if let seasonStats, seasonStats.total > 0 {
                            if seasonStats.allReleasedWatched {
                                HStack(spacing: 3) {
                                    Image(systemName: "checkmark.circle.fill")
                                        .font(.system(size: 10.5, weight: .bold))
                                    Text("All watched")
                                        .font(.system(size: 11, weight: .semibold))
                                }
                                .foregroundStyle(LumenfinTheme.action)
                                .fixedSize()
                            } else if seasonStats.watched > 0 {
                                Text("\(seasonStats.watched)/\(seasonStats.total) watched")
                                    .font(.system(size: 11, weight: .semibold).monospacedDigit())
                                    .foregroundStyle(LumenfinTheme.fgSecondary)
                                    .fixedSize()
                            }
                        }
                        Spacer()
                    }
                    .padding(.horizontal, 14)
                    .padding(.bottom, 8)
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
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(LumenfinTheme.dangerSoft)
                }
            } else if !torBoxStreams.isEmpty {
                streamFilterBar
                    .padding(.horizontal, 14)
                    .padding(.bottom, 8)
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
        .modifier(PlayerSheetNavigation(title: effectiveTab.title, onClose: closeSheet))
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
                LazyVStack(spacing: 7) {
                    ForEach(episodes) { episode in
                        episodeRow(episode)
                    }
                }
                .padding(.horizontal, 14)
                .padding(.top, 10)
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
            .padding(.horizontal, 14)
        }
    }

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
            .padding(.horizontal, 14)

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
            .padding(.horizontal, 14)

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
                .padding(.horizontal, 14)
            } else {
                ScrollView(.vertical, showsIndicators: false) {
                    LazyVStack(spacing: 7) {
                        ForEach(filteredStreams) { stream in
                            streamRow(stream)
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.top, 10)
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
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .padding(.horizontal, 14)
                .padding(.vertical, 7)
                .background(
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.surface)
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                        )
                )
        }
        .buttonStyle(.plain)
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
                            .font(.system(size: 12.5, weight: .bold))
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
                    .font(.system(size: isCurrent ? 11.5 : 12, weight: .bold))
                    .foregroundStyle(
                        isCurrent
                            ? LumenfinTheme.accent
                            : (stream.external ? LumenfinTheme.fgPrimary : LumenfinTheme.action)
                    )
                    .frame(width: 28, height: 28)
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
            .padding(10)
            .background(
                RoundedRectangle(cornerRadius: 11, style: .continuous)
                    .fill(isCurrent ? LumenfinTheme.accentSoft.opacity(0.45) : Color.white.opacity(0.055))
                    .overlay(
                        RoundedRectangle(cornerRadius: 11, style: .continuous)
                            .strokeBorder(isCurrent ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle, lineWidth: 1)
                    )
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isCurrent ? .isSelected : [])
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
        .tint(LumenfinTheme.accent)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private func episodeRow(_ episode: VideoEpisode) -> some View {
        let isCurrent = episode.id == session.episode?.id
        let episodeHistory = store.historyEntry(for: fullMeta, episode: episode)
        let isWatched = episodeHistory?.watched ?? store.isEpisodeWatched(for: fullMeta, episode: episode)
        let rawProgress = episodeHistory?.progress ?? 0
        let inProgress: Double = (!isWatched && rawProgress > 0.01) ? rawProgress : 0
        let isLoading = loadingEpisodeId == episode.id
        let hasEarlierUnwatched = store.hasUnwatchedEpisodesBefore(meta: fullMeta, episode: episode)
        let seasonStats = store.seasonWatchStats(for: fullMeta, season: episode.season)
        let seasonName = episode.season == 0 ? "Specials" : "Season \(episode.season)"
        let badgeCode = String(format: "E%02d", episode.episode)

        return HStack(alignment: .center, spacing: 8) {
            Button {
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
                    episodeThumbnail(
                        episode,
                        isCurrent: isCurrent,
                        isWatched: isWatched,
                        progress: inProgress,
                        isLoading: isLoading
                    )

                    VStack(alignment: .leading, spacing: 3) {
                        HStack(spacing: 5) {
                            Text(badgeCode)
                                .font(.system(size: 10, weight: .bold).monospacedDigit())
                                .foregroundStyle(
                                    isCurrent
                                        ? Color.white
                                        : (isWatched ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                                )
                                .fixedSize()
                                .padding(.horizontal, 5.5)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule(style: .continuous)
                                        .fill(
                                            isCurrent
                                                ? LumenfinTheme.accent
                                                : (isWatched ? LumenfinTheme.actionSoft : LumenfinTheme.surfaceStrong)
                                        )
                                )

                            if isCurrent {
                                Text("PLAYING")
                                    .font(.system(size: 8.5, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.accent)
                                    .fixedSize()
                                    .padding(.horizontal, 5.5)
                                    .padding(.vertical, 2)
                                    .background(
                                        Capsule(style: .continuous)
                                            .fill(LumenfinTheme.accentSoft)
                                    )
                            } else if isWatched {
                                Text("Watched")
                                    .font(.system(size: 9, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.action)
                                    .fixedSize()
                                    .padding(.horizontal, 5.5)
                                    .padding(.vertical, 2)
                                    .background(
                                        Capsule(style: .continuous)
                                            .fill(LumenfinTheme.actionSoft)
                                    )
                            } else if inProgress > 0.01 {
                                Text("\(Int((min(max(inProgress, 0.01), 0.99) * 100).rounded()))%")
                                    .font(.system(size: 9, weight: .bold).monospacedDigit())
                                    .foregroundStyle(LumenfinTheme.accent)
                                    .fixedSize()
                                    .padding(.horizontal, 5.5)
                                    .padding(.vertical, 2)
                                    .background(
                                        Capsule(style: .continuous)
                                            .fill(LumenfinTheme.accentSoft)
                                    )
                            }
                        }

                        Text(episode.title.isEmpty ? "Episode \(episode.episode)" : episode.title)
                            .font(.system(size: 12.5, weight: .semibold))
                            .foregroundStyle((isWatched && !isCurrent) ? LumenfinTheme.fgSecondary : LumenfinTheme.fgPrimary)
                            .lineLimit(1)

                        if let desc = episode.description?.trimmingCharacters(in: .whitespacesAndNewlines),
                           !desc.isEmpty {
                            Text(desc)
                                .font(.system(size: 11))
                                .foregroundStyle((isWatched && !isCurrent) ? LumenfinTheme.fgTertiary : LumenfinTheme.fgSecondary)
                                .lineLimit(2)
                                .multilineTextAlignment(.leading)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(isCurrent ? .isSelected : [])
            .disabled(loadingEpisodeId != nil && !isLoading)

            Button {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                store.markWatched(meta: fullMeta, episode: episode, watched: !isWatched)
            } label: {
                Image(systemName: isWatched ? "checkmark.circle.fill" : "checkmark.circle")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(isWatched ? LumenfinTheme.action : LumenfinTheme.fgTertiary)
                    .frame(width: 30, height: 30)
                    .contentShape(Circle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isWatched ? "Mark \(badgeCode) as Unwatched" : "Mark \(badgeCode) as Watched")
        }
        .padding(9)
        .background(
            RoundedRectangle(cornerRadius: 11, style: .continuous)
                .fill(isCurrent ? LumenfinTheme.accentSoft.opacity(0.45) : Color.white.opacity(0.055))
                .overlay(
                    RoundedRectangle(cornerRadius: 11, style: .continuous)
                        .strokeBorder(
                            isCurrent
                                ? LumenfinTheme.accentBorder
                                : (isWatched ? LumenfinTheme.actionBorder.opacity(0.45) : LumenfinTheme.borderSubtle),
                            lineWidth: 1
                        )
                )
        )
        .contextMenu {
            Button {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                store.markWatched(meta: fullMeta, episode: episode, watched: !isWatched)
            } label: {
                Label(
                    isWatched ? "Mark as Unwatched" : "Mark as Watched",
                    systemImage: isWatched ? "eye.slash" : "checkmark.circle"
                )
            }

            if hasEarlierUnwatched {
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    store.markEpisodesWatchedUpTo(meta: fullMeta, episode: episode)
                } label: {
                    Label("Mark Previous Episodes Watched", systemImage: "checklist.checked")
                }
            }

            Divider()

            if !seasonStats.allReleasedWatched {
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    store.markSeasonWatched(meta: fullMeta, season: episode.season, watched: true)
                } label: {
                    Label("Mark \(seasonName) as Watched", systemImage: "checkmark.circle.fill")
                }
            }

            if seasonStats.watched > 0 {
                Button {
                    UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    store.markSeasonWatched(meta: fullMeta, season: episode.season, watched: false)
                } label: {
                    Label("Mark \(seasonName) as Unwatched", systemImage: "eye.slash")
                }
            }
        }
    }

    private func episodeThumbnail(
        _ episode: VideoEpisode,
        isCurrent: Bool,
        isWatched: Bool,
        progress: Double,
        isLoading: Bool
    ) -> some View {
        let thumbURLs = fullMeta.episodeArtworkURLs(for: episode)
        let clampedProgress = min(max(progress, 0), 1)
        return Color.clear
            .frame(width: 84, height: 48)
            .overlay {
                CachedAsyncImage(urls: thumbURLs, maxPixelSize: 264) { image in
                    image
                        .resizable()
                        .scaledToFill()
                } placeholder: {
                    LumenfinTheme.cardBg
                }
            }
            .overlay {
                if isWatched && !isCurrent {
                    Color.black.opacity(0.32)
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
                    .opacity((isWatched && !isCurrent) ? 0.72 : 1.0)
            }
            .overlay(alignment: .topTrailing) {
                if isWatched {
                    Circle()
                        .fill(LumenfinTheme.action)
                        .frame(width: 16, height: 16)
                        .overlay {
                            Image(systemName: "checkmark")
                                .font(.system(size: 8.5, weight: .bold))
                                .foregroundStyle(Color.white)
                        }
                        .overlay {
                            Circle()
                                .strokeBorder(Color.black.opacity(0.55), lineWidth: 0.75)
                        }
                        .padding(4)
                        .accessibilityHidden(true)
                }
            }
            .overlay(alignment: .bottom) {
                if !isWatched && clampedProgress > 0.01 {
                    LumenfinTheme.posterProgressScrim
                        .frame(height: 14)
                        .overlay(alignment: .bottom) {
                            GeometryReader { geo in
                                let width = geo.size.width
                                ZStack(alignment: .leading) {
                                    Capsule()
                                        .fill(LumenfinTheme.progressTrack)
                                    Capsule()
                                        .fill(LumenfinTheme.accent)
                                        .frame(width: max(width * min(max(clampedProgress, 0.05), 1.0), 4))
                                }
                            }
                            .frame(height: 3)
                            .padding(.horizontal, 4)
                            .padding(.bottom, 4)
                        }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .strokeBorder(
                        isCurrent
                            ? LumenfinTheme.accentBorder
                            : (isWatched ? LumenfinTheme.actionBorder.opacity(0.6) : LumenfinTheme.borderSubtle),
                        lineWidth: 1
                    )
            )
    }
}

private struct PlayerSheetNavigation: ViewModifier {
    let title: String
    let onClose: @MainActor () -> Void

    func body(content: Content) -> some View {
        NavigationStack {
            content
                .containerBackground(.clear, for: .navigation)
                .navigationTitle(title)
                .navigationBarTitleDisplayMode(.inline)
                .toolbarBackground(.hidden, for: .navigationBar)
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
private func drawerGroupedCard<Content: View>(@ViewBuilder content: () -> Content) -> some View {
    VStack(spacing: 0) {
        content()
    }
    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
    .drawerCardSurface()
}

@MainActor
private var drawerRowDivider: some View {
    Divider()
        .overlay(LumenfinTheme.borderSubtle)
        .padding(.leading, 12)
}

private extension View {
    func drawerCardSurface() -> some View {
        background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Color.white.opacity(0.055))
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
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
        .padding(12)
        .drawerCardSurface()
}

private enum PlayerSheetDownloadState: Equatable, Sendable {
    case none
    case inProgress
    case completed
}

private func isHTTPDownloadableURL(_ url: URL) -> Bool {
    guard let scheme = url.scheme?.lowercased() else { return false }
    return scheme == "http" || scheme == "https"
}

@MainActor
private func sheetDownloadState(
    for url: URL,
    kind: DownloadKind,
    in manager: DownloadManager
) -> PlayerSheetDownloadState {
    let matching = manager.items.filter { $0.kind == kind && $0.sourceURL == url }
    if matching.contains(where: { $0.status.isInProgress }) {
        return .inProgress
    }
    if matching.contains(where: { $0.status.isCompleted && manager.fileExists(for: $0) }) {
        return .completed
    }
    return .none
}

@MainActor
private func downloadStateTint(_ state: PlayerSheetDownloadState) -> Color {
    switch state {
    case .completed:
        return LumenfinTheme.action
    case .inProgress:
        return LumenfinTheme.accent
    case .none:
        return LumenfinTheme.fgSecondary
    }
}
