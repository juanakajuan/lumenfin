import SwiftUI
import UIKit

public struct StreamPickerSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    private let meta: MediaMeta
    private let episode: VideoEpisode?

    private enum StreamFilter: Hashable {
        case all
        case torbox
        case addon(String)
    }

    private enum LoadState {
        case loading
        case loaded([StreamSource])
        case failed(String)
    }

    private struct AddonStreamGroup: Identifiable {
        let addonName: String
        let streams: [StreamSource]
        var id: String { addonName }
    }

    @State private var loadState: LoadState = .loading
    @State private var filter: StreamFilter = .all
    @State private var reloadToken = UUID()
    @State private var copiedToastText: String?

    public init(meta: MediaMeta, episode: VideoEpisode?) {
        self.meta = meta
        self.episode = episode
    }

    private var videoId: String {
        episode?.id ?? meta.primaryVideoId
    }

    private var subtitleLine: String? {
        if let episode {
            let code = episode.shortCode
            if !code.isEmpty && !episode.title.isEmpty {
                return "\(code) · \(episode.title)"
            }
            if !code.isEmpty {
                return code
            }
            if !episode.title.isEmpty {
                return episode.title
            }
        }
        return meta.year
    }

    private var allStreams: [StreamSource] {
        if case let .loaded(streams) = loadState {
            return streams
        }
        return []
    }

    private var torBoxStreams: [StreamSource] {
        allStreams.filter(\.isTorBox)
    }

    private var uniqueAddonNames: [String] {
        var seen = Set<String>()
        var ordered: [String] = []
        for stream in allStreams {
            let name = normalizedAddonName(stream.addonName)
            if seen.insert(name).inserted {
                ordered.append(name)
            }
        }
        return ordered
    }

    private var shouldShowFilterBar: Bool {
        uniqueAddonNames.count > 1 || !torBoxStreams.isEmpty
    }

    private var shouldGroupByAddon: Bool {
        uniqueAddonNames.count > 1 && filter == .all
    }

    private var filteredStreams: [StreamSource] {
        switch filter {
        case .all:
            return allStreams
        case .torbox:
            return torBoxStreams
        case .addon(let addonName):
            return allStreams.filter { normalizedAddonName($0.addonName) == addonName }
        }
    }

    private var groupedStreams: [AddonStreamGroup] {
        var order: [String] = []
        var buckets: [String: [StreamSource]] = [:]
        for stream in filteredStreams {
            let key = normalizedAddonName(stream.addonName)
            if buckets[key] == nil {
                order.append(key)
            }
            buckets[key, default: []].append(stream)
        }
        return order.map { name in
            AddonStreamGroup(addonName: name, streams: buckets[name] ?? [])
        }
    }

    private var lastUsedStreamId: String? {
        guard let saved = store.historyEntry(for: meta, videoId: videoId)?.lastStream,
              let matchIndex = StreamSource.findMatchIndex(in: allStreams, saved: saved),
              allStreams.indices.contains(matchIndex)
        else {
            return nil
        }
        return allStreams[matchIndex].id
    }

    private var isLoading: Bool {
        if case .loading = loadState { return true }
        return false
    }

    private var hasStreamAddons: Bool {
        store.addons.contains { addon in
            addon.resources.contains { $0.name == "stream" }
        }
    }

    public var body: some View {
        ZStack(alignment: .bottom) {
            VStack(spacing: 0) {
                headerView
                    .padding(.horizontal, 20)
                    .padding(.top, 20)
                    .padding(.bottom, 14)

                if shouldShowFilterBar {
                    filterBar
                        .padding(.bottom, 12)
                }

                Divider()
                    .overlay(LumenfinTheme.borderSubtle)

                contentView
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }

            if let copiedToastText {
                Text(copiedToastText)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .background(
                        Capsule()
                            .fill(LumenfinTheme.overlayPanel)
                            .overlay(
                                Capsule()
                                    .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                            )
                    )
                    .padding(.bottom, 18)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(LumenfinTheme.bgPrimary)
        .preferredColorScheme(.dark)
        .task(id: reloadToken) {
            await loadStreams()
        }
    }

    private var headerView: some View {
        HStack(alignment: .top, spacing: 10) {
            VStack(alignment: .leading, spacing: 4) {
                Text(meta.name)
                    .font(.headline.weight(.bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                HStack(spacing: 8) {
                    if let subtitleLine, !subtitleLine.isEmpty {
                        Text(subtitleLine)
                            .font(.subheadline)
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(1)
                    }

                    if case .loaded = loadState {
                        Text(streamCountText)
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 2)
                            .background(
                                Capsule()
                                    .fill(LumenfinTheme.surface)
                                    .overlay(
                                        Capsule()
                                            .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                    )
                            )
                    }
                }
            }

            Spacer(minLength: 8)

            if !isLoading {
                Button {
                    reloadToken = UUID()
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.system(size: 13, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .frame(width: 32, height: 32)
                        .background(
                            Circle()
                                .fill(LumenfinTheme.surface)
                                .overlay(
                                    Circle()
                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                )
                        )
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Refresh Streams")
            }

            Button {
                dismiss()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .frame(width: 32, height: 32)
                    .background(
                        Circle()
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                Circle()
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close")
        }
    }

    private var streamCountText: String {
        let count = filteredStreams.count
        return count == 1 ? "1 stream" : "\(count) streams"
    }

    private var filterBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                filterPill(
                    title: "All Add-ons (\(allStreams.count))",
                    isSelected: filter == .all,
                    tint: LumenfinTheme.fgPrimary
                ) {
                    filter = .all
                }

                if !torBoxStreams.isEmpty {
                    filterPill(
                        title: "TorBox (\(torBoxStreams.count))",
                        isSelected: filter == .torbox,
                        tint: LumenfinTheme.action
                    ) {
                        filter = .torbox
                    }
                }

                if uniqueAddonNames.count > 1 {
                    ForEach(uniqueAddonNames, id: \.self) { addonName in
                        let count = allStreams.filter { normalizedAddonName($0.addonName) == addonName }.count
                        filterPill(
                            title: "\(addonName) (\(count))",
                            isSelected: filter == .addon(addonName),
                            tint: LumenfinTheme.accent
                        ) {
                            filter = .addon(addonName)
                        }
                    }
                }
            }
            .padding(.horizontal, 20)
        }
    }

    private func filterPill(
        title: String,
        isSelected: Bool,
        tint: Color,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(isSelected ? tint : LumenfinTheme.fgSecondary)
                .padding(.horizontal, 12)
                .padding(.vertical, 7)
                .background(
                    Capsule()
                        .fill(isSelected ? tint.opacity(0.16) : LumenfinTheme.surface)
                        .overlay(
                            Capsule()
                                .strokeBorder(
                                    isSelected ? tint.opacity(0.55) : LumenfinTheme.borderSubtle,
                                    lineWidth: 1
                                )
                        )
                )
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder
    private var contentView: some View {
        switch loadState {
        case .loading:
            loadingView
        case .failed(let message):
            errorView(message: message)
        case .loaded:
            if filteredStreams.isEmpty {
                emptyView
            } else {
                streamListView
            }
        }
    }

    private var loadingView: some View {
        VStack(spacing: 14) {
            ProgressView()
                .controlSize(.regular)
                .tint(LumenfinTheme.fgPrimary)

            Text("Searching installed add-ons...")
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgSecondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(32)
    }

    private var emptyView: some View {
        VStack(spacing: 14) {
            Image(systemName: hasStreamAddons ? "film.stack" : "puzzlepiece.extension")
                .font(.system(size: 32, weight: .light))
                .foregroundStyle(LumenfinTheme.fgTertiary)

            Text(hasStreamAddons ? "No Streams Found" : "No Stream Add-ons")
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text(
                hasStreamAddons
                    ? "Installed add-ons returned no streams for this title."
                    : "No stream add-ons installed. Open Settings to install a stream add-on or sign in to Stremio."
            )
            .font(.subheadline)
            .foregroundStyle(LumenfinTheme.fgSecondary)
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)

            HStack(spacing: 10) {
                if hasStreamAddons {
                    retryButton
                }

                manageAddonsButton
            }
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.horizontal, 28)
    }

    private func errorView(message: String) -> some View {
        VStack(spacing: 14) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 28))
                .foregroundStyle(LumenfinTheme.warning)

            Text("Failed to Load Streams")
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text(message)
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)

            HStack(spacing: 10) {
                retryButton
                manageAddonsButton
            }
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.horizontal, 28)
    }

    private var retryButton: some View {
        Button {
            reloadToken = UUID()
        } label: {
            Label("Retry", systemImage: "arrow.clockwise")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .padding(.horizontal, 18)
                .padding(.vertical, 10)
                .background(
                    Capsule()
                        .fill(LumenfinTheme.surfaceStrong)
                        .overlay(
                            Capsule()
                                .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                        )
                )
        }
        .buttonStyle(.plain)
    }

    private var manageAddonsButton: some View {
        Button {
            dismiss()
            router.openSettings()
        } label: {
            Label("Manage Add-ons", systemImage: "puzzlepiece.extension")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(.white)
                .padding(.horizontal, 18)
                .padding(.vertical, 10)
                .background(
                    Capsule()
                        .fill(LumenfinTheme.accent)
                )
        }
        .buttonStyle(.plain)
    }

    private var streamListView: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 10) {
                if shouldGroupByAddon {
                    ForEach(groupedStreams) { group in
                        HStack {
                            Text(group.addonName.uppercased())
                                .font(.caption2.weight(.bold))
                                .tracking(0.8)
                                .foregroundStyle(LumenfinTheme.fgTertiary)

                            Spacer()

                            Text("\(group.streams.count)")
                                .font(.caption2.weight(.semibold).monospacedDigit())
                                .foregroundStyle(LumenfinTheme.fgMuted)
                        }
                        .padding(.horizontal, 4)
                        .padding(.top, 6)

                        ForEach(group.streams) { stream in
                            streamRow(stream)
                        }
                    }
                } else {
                    ForEach(filteredStreams) { stream in
                        streamRow(stream)
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 14)
        }
    }

    private func streamRow(_ stream: StreamSource) -> some View {
        let isLastUsed = stream.id == lastUsedStreamId

        return Button {
            handleSelection(stream)
        } label: {
            HStack(alignment: .center, spacing: 12) {
                VStack(alignment: .leading, spacing: 6) {
                    badgeRow(for: stream, isLastUsed: isLastUsed)

                    if !stream.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text(stream.name.trimmingCharacters(in: .whitespacesAndNewlines))
                            .font(.subheadline.weight(.bold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                    }

                    let formattedDesc = formattedDescription(stream.description)
                    if !formattedDesc.isEmpty {
                        Text(formattedDesc)
                            .font(.caption)
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(3)
                            .multilineTextAlignment(.leading)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                Image(systemName: stream.external ? "arrow.up.right" : "play.fill")
                    .font(.system(size: stream.external ? 14 : 15, weight: .bold))
                    .foregroundStyle(stream.external ? LumenfinTheme.fgPrimary : LumenfinTheme.action)
                    .frame(width: 36, height: 36)
                    .background(
                        Circle()
                            .fill(stream.external ? LumenfinTheme.surface : LumenfinTheme.actionSoft)
                            .overlay(
                                Circle()
                                    .strokeBorder(
                                        stream.external ? LumenfinTheme.borderMedium : LumenfinTheme.actionBorder,
                                        lineWidth: 1
                                    )
                            )
                    )
            }
            .padding(14)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(isLastUsed ? LumenfinTheme.accentSoft : LumenfinTheme.cardBg)
                    .overlay(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(
                                isLastUsed ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                lineWidth: isLastUsed ? 1.5 : 1
                            )
                    )
            )
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button {
                UIPasteboard.general.string = stream.url.absoluteString
                showCopiedToast("Copied stream URL")
            } label: {
                Label("Copy Stream URL", systemImage: "doc.on.doc")
            }

            Divider()

            ForEach(externalPlayers, id: \.self) { player in
                if let externalURL = player.externalURL(for: stream.url) {
                    Button {
                        openURL(externalURL)
                    } label: {
                        Label("Open in \(player.label)", systemImage: "arrow.up.forward.app")
                    }
                }
            }
        }
    }

    private var externalPlayers: [PreferredPlayer] {
        [.infuse, .vlc, .outplayer, .vidhub]
    }

    private func badgeRow(for stream: StreamSource, isLastUsed: Bool) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                if isLastUsed {
                    Text("Last used")
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(LumenfinTheme.accent)
                        .fixedSize(horizontal: true, vertical: false)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(
                            Capsule()
                                .fill(LumenfinTheme.accentSoft)
                                .overlay(
                                    Capsule()
                                        .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                                )
                        )
                }

                if stream.external {
                    Text("External")
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(LumenfinTheme.notice)
                        .fixedSize(horizontal: true, vertical: false)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(
                            Capsule()
                                .fill(LumenfinTheme.warningSoft)
                                .overlay(
                                    Capsule()
                                        .strokeBorder(LumenfinTheme.warningBorder, lineWidth: 1)
                                )
                        )
                }

                ForEach(stream.qualityBadges, id: \.self) { badge in
                    qualityBadge(badge)
                }

                if !stream.addonName.isEmpty && !shouldGroupByAddon {
                    Text(stream.addonName)
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                        .lineLimit(1)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(
                            Capsule()
                                .fill(LumenfinTheme.surface)
                                .overlay(
                                    Capsule()
                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                )
                        )
                }
            }
        }
    }

    private func qualityBadge(_ badge: String) -> some View {
        let style = badgeColors(for: badge)
        return Text(badge)
            .font(.caption2.weight(.bold))
            .foregroundStyle(style.fg)
            .fixedSize(horizontal: true, vertical: false)
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(
                Capsule()
                    .fill(style.bg)
                    .overlay(
                        Capsule()
                            .strokeBorder(style.border, lineWidth: 1)
                    )
            )
    }

    private func badgeColors(for badge: String) -> (fg: Color, bg: Color, border: Color) {
        switch badge {
        case "4K", "DV", "HDR10+", "HDR":
            return (LumenfinTheme.accent, LumenfinTheme.accentSoft, LumenfinTheme.accentBorder)
        case "TorBox":
            return (LumenfinTheme.action, LumenfinTheme.actionSoft, LumenfinTheme.actionBorder)
        default:
            return (LumenfinTheme.fgPrimary, LumenfinTheme.surface, LumenfinTheme.borderSubtle)
        }
    }

    private func normalizedAddonName(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "Other Add-on" : trimmed
    }

    private func formattedDescription(_ raw: String) -> String {
        raw
            .split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
            .joined(separator: "\n")
    }

    private func showCopiedToast(_ text: String) {
        withAnimation(.snappy(duration: 0.2)) {
            copiedToastText = text
        }
        Task {
            try? await Task.sleep(for: .seconds(1.8))
            withAnimation(.easeOut(duration: 0.2)) {
                if copiedToastText == text {
                    copiedToastText = nil
                }
            }
        }
    }

    private func handleSelection(_ stream: StreamSource) {
        if stream.external {
            openURL(stream.url)
        } else {
            dismiss()
            store.startPlayback(meta: meta, episode: episode, stream: stream)
        }
    }

    private func loadStreams() async {
        loadState = .loading
        filter = .all
        do {
            let streams = try await store.fetchStreams(kind: meta.kind, videoId: videoId)
            loadState = .loaded(streams)
        } catch is CancellationError {
            return
        } catch {
            loadState = .failed(error.localizedDescription)
        }
    }
}
