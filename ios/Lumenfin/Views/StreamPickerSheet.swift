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
        for stream in allStreams {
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
        NavigationStack {
            VStack(spacing: 0) {
                if case .loaded = loadState {
                    HStack {
                        if shouldShowFilterBar {
                            filterMenu
                        }
                        Spacer()
                        Text(streamCountText)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                    .padding(.horizontal)
                }

                contentView
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .navigationTitle(meta.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close", systemImage: "xmark") { dismiss() }
                        .tint(LumenfinTheme.fgPrimary)
                }
                if let subtitleLine, !subtitleLine.isEmpty {
                    ToolbarItem(placement: .principal) {
                        VStack {
                            Text(meta.name).font(.headline)
                            Text(subtitleLine).font(.caption).foregroundStyle(.secondary)
                        }
                        .lineLimit(1)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Refresh Streams", systemImage: "arrow.clockwise") {
                        reloadToken = UUID()
                    }
                    .tint(LumenfinTheme.fgPrimary)
                    .disabled(isLoading)
                }
            }
            .overlay(alignment: .bottom) {
                if let copiedToastText {
                    Text(copiedToastText)
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .nativeGlassSurface(in: Capsule())
                        .padding(.bottom, 18)
                        .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .preferredColorScheme(.dark)
        .task(id: reloadToken) {
            await loadStreams()
        }
    }

    private var streamCountText: String {
        let count = filteredStreams.count
        return count == 1 ? "1 stream" : "\(count) streams"
    }

    private var filterLabelText: String {
        switch filter {
        case .all:
            return "All Add-ons (\(allStreams.count))"
        case .torbox:
            return "TorBox (\(torBoxStreams.count))"
        case .addon(let name):
            let count = groupedStreams.first(where: { $0.addonName == name })?.streams.count ?? 0
            return "\(name) (\(count))"
        }
    }

    private var filterMenu: some View {
        Menu {
            Picker("Add-on", selection: $filter) {
                Text("All Add-ons (\(allStreams.count))").tag(StreamFilter.all)
                if !torBoxStreams.isEmpty {
                    Text("TorBox (\(torBoxStreams.count))").tag(StreamFilter.torbox)
                }
                if uniqueAddonNames.count > 1 {
                    ForEach(groupedStreams) { group in
                        Text("\(group.addonName) (\(group.streams.count))")
                            .tag(StreamFilter.addon(group.addonName))
                    }
                }
            }
        } label: {
            Label(filterLabelText, systemImage: "line.3.horizontal.decrease")
        }
        .lumenfinButton(filter == .all ? .secondary : .primary, size: .small)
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
        ProgressView("Searching installed add-ons…")
    }

    private var emptyView: some View {
        ContentUnavailableView {
            Label(hasStreamAddons ? "No Streams Found" : "No Stream Add-ons",
                  systemImage: hasStreamAddons ? "film.stack" : "puzzlepiece.extension")
        } description: {
            Text(hasStreamAddons
                 ? "Installed add-ons returned no streams for this title."
                 : "No stream add-ons installed. Open Settings to install a stream add-on or sign in to Stremio.")
        } actions: {
            if hasStreamAddons {
                retryButton
            }
            manageAddonsButton
        }
    }

    private func errorView(message: String) -> some View {
        ContentUnavailableView {
            Label("Failed to Load Streams", systemImage: "exclamationmark.triangle")
        } description: {
            Text(message)
        } actions: {
            retryButton
            manageAddonsButton
        }
    }

    private var retryButton: some View {
        Button("Retry", systemImage: "arrow.clockwise") {
            reloadToken = UUID()
        }
        .lumenfinButton(.secondary)
    }

    private var manageAddonsButton: some View {
        Button("Manage Add-ons", systemImage: "puzzlepiece.extension") {
            dismiss()
            router.openSettings()
        }
        .lumenfinButton(.primary)
    }

    private var streamListView: some View {
        List {
            if shouldGroupByAddon {
                ForEach(groupedStreams) { group in
                    Section("\(group.addonName) (\(group.streams.count))") {
                        ForEach(group.streams) { stream in
                            streamRow(stream)
                        }
                    }
                }
            } else {
                ForEach(filteredStreams) { stream in
                    streamRow(stream)
                }
            }
        }
        .scrollContentBackground(.hidden)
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
                    .font(.system(size: stream.external ? 12 : 12.5, weight: .bold))
                    .foregroundStyle(stream.external ? LumenfinTheme.fgPrimary : LumenfinTheme.action)
                    .frame(width: 30, height: 30)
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
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .listRowBackground(isLastUsed ? LumenfinTheme.accentSoft : nil)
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

            ForEach(stream.qualityBadges.prefix(4), id: \.self) { badge in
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
        .allowsHitTesting(false)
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
            // Let the root playback transition curtain fade smoothly over the sheet
            // and dismiss it cleanly behind black before rotating to landscape.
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
