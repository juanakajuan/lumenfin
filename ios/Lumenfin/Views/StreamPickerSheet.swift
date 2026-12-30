import SwiftUI
import UIKit

extension View {
    func streamPickerSheet(item: Binding<StreamPickerTarget?>) -> some View {
        modifier(StreamPickerPresentation(target: item))
    }
}

private struct StreamPickerPresentation: ViewModifier {
    @Binding var target: StreamPickerTarget?
    @State private var pendingPlayback: (() -> Void)?

    func body(content: Content) -> some View {
        // The full-screen player needs the sheet's presenter to be free.
        content.sheet(item: $target, onDismiss: {
            let play = pendingPlayback
            pendingPlayback = nil
            play?()
        }) { item in
            StreamPickerSheet(meta: item.meta, episode: item.episode) { play in
                pendingPlayback = play
                target = nil
            }
        }
    }
}

public struct StreamPickerSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router
    @Environment(\.dynamicTypeSize) private var textSize
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    private let meta: MediaMeta
    private let episode: VideoEpisode?

    private enum StreamFilter: Hashable {
        case all
        case torbox
        case addon(String)
    }

    private struct StreamRowModel: Identifiable {
        let stream: StreamSource
        let trimmedName: String
        let formattedDescription: String
        let isLastUsed: Bool
        var id: String { stream.id }
    }

    private struct AddonStreamGroup: Identifiable {
        let addonName: String
        let rows: [StreamRowModel]
        var id: String { addonName }
    }

    private struct StreamPickerSnapshot {
        let allRows: [StreamRowModel]
        let torBoxRows: [StreamRowModel]
        let groupedRows: [AddonStreamGroup]
        let rowsByAddon: [String: [StreamRowModel]]
        let uniqueAddonNames: [String]

        var shouldShowFilterBar: Bool {
            uniqueAddonNames.count > 1 || !torBoxRows.isEmpty
        }

        func filteredRows(for filter: StreamFilter) -> [StreamRowModel] {
            switch filter {
            case .all:
                return allRows
            case .torbox:
                return torBoxRows
            case .addon(let addonName):
                return rowsByAddon[addonName] ?? []
            }
        }
    }

    private enum LoadState {
        case loading
        case loaded(StreamPickerSnapshot)
        case failed(String)
    }

    @State private var loadState: LoadState = .loading
    @State private var filter: StreamFilter = .all
    @State private var reloadToken = 0
    @State private var copiedToastText: String?

    private let playAfterDismissal: (@escaping () -> Void) -> Void

    public init(
        meta: MediaMeta,
        episode: VideoEpisode?,
        playAfterDismissal: @escaping (@escaping () -> Void) -> Void = { $0() }
    ) {
        self.playAfterDismissal = playAfterDismissal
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
                return "\(code) \(episode.title)"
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

    private var snapshot: StreamPickerSnapshot? {
        if case let .loaded(snap) = loadState {
            return snap
        }
        return nil
    }

    private var shouldGroupByAddon: Bool {
        (snapshot?.uniqueAddonNames.count ?? 0) > 1 && filter == .all
    }

    private var filteredRows: [StreamRowModel] {
        snapshot?.filteredRows(for: filter) ?? []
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

    private var isTargetWatched: Bool {
        if let episode {
            return store.isEpisodeWatched(for: meta, episode: episode)
        }
        return store.isMediaWatched(meta)
    }

    public var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                AdaptiveControlRow {
                    if let snap = snapshot, snap.shouldShowFilterBar {
                        filterMenu(snap: snap)
                    }

                    watchedToggleButton

                    Spacer()

                    if let snapshot, !snapshot.shouldShowFilterBar {
                        Text(streamCountText)
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                }
                .padding(.horizontal)
                .padding(.vertical, 6)

                if let downloaded = store.downloadManager.localVideoDownload(metaId: meta.id, videoId: videoId) {
                    offlineDownloadBanner(for: downloaded)
                        .padding(.horizontal, 16)
                        .padding(.top, 4)
                        .padding(.bottom, 6)
                }

                contentView
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .lumenfinSheetChrome(title: meta.name)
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
                        reloadToken += 1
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
        .presentationDetents(textSize.isAccessibilitySize ? [.large] : [.medium, .large])
        .presentationDragIndicator(.visible)
        .lumenfinSheetColorScheme()
        .task(id: reloadToken) {
            await loadStreams()
        }
    }

    private var streamCountText: String {
        let count = filteredRows.count
        return count == 1 ? "1 stream" : "\(count) streams"
    }

    private var watchedToggleButton: some View {
        let watched = isTargetWatched
        return Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            store.markWatched(meta: meta, episode: episode, watched: !watched)
        } label: {
            Label(
                watched ? "Watched" : "Mark Watched",
                systemImage: watched ? "checkmark.circle.fill" : "checkmark.circle"
            )
            .font(.caption.weight(.semibold))
            .foregroundStyle(watched ? LumenfinTheme.action : LumenfinTheme.fgSecondary)
            .padding(.horizontal, 10)
            .padding(.vertical, 9)
            .background(
                Capsule()
                    .fill(watched ? LumenfinTheme.actionSoft : LumenfinTheme.surface)
                    .overlay(
                        Capsule()
                            .strokeBorder(
                                watched ? LumenfinTheme.actionBorder : LumenfinTheme.borderSubtle,
                                lineWidth: 1
                            )
                    )
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(watched ? "Mark as Unwatched" : "Mark as Watched")
    }

    private func filterLabelText(snap: StreamPickerSnapshot) -> String {
        switch filter {
        case .all:
            return "All Add-ons (\(snap.allRows.count))"
        case .torbox:
            return "TorBox (\(snap.torBoxRows.count))"
        case .addon(let name):
            let count = snap.rowsByAddon[name]?.count ?? 0
            return "\(name) (\(count))"
        }
    }

    private func filterMenu(snap: StreamPickerSnapshot) -> some View {
        Menu {
            Picker("Add-on", selection: $filter) {
                Text("All Add-ons (\(snap.allRows.count))").tag(StreamFilter.all)
                if !snap.torBoxRows.isEmpty {
                    Text("TorBox (\(snap.torBoxRows.count))").tag(StreamFilter.torbox)
                }
                if snap.uniqueAddonNames.count > 1 {
                    ForEach(snap.groupedRows) { group in
                        Text("\(group.addonName) (\(group.rows.count))")
                            .tag(StreamFilter.addon(group.addonName))
                    }
                }
            }
        } label: {
            Label(filterLabelText(snap: snap), systemImage: "line.3.horizontal.decrease")
        }
        .lumenfinButton(filter == .all ? .secondary : .primary)
    }

    @ViewBuilder
    private var contentView: some View {
        switch loadState {
        case .loading:
            loadingView
        case .failed(let message):
            errorView(message: message)
        case .loaded(let snap):
            if snap.filteredRows(for: filter).isEmpty {
                emptyView
            } else {
                streamListView(snap: snap)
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
                 : "No stream add-ons installed. Open Settings to install a stream add-on.")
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
            reloadToken += 1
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

    private func streamListView(snap: StreamPickerSnapshot) -> some View {
        let grouped = shouldGroupByAddon
        return List {
            if grouped {
                ForEach(snap.groupedRows) { group in
                    Section("\(group.addonName) (\(group.rows.count))") {
                        ForEach(group.rows) { row in
                            streamRow(row, hideAddon: true)
                        }
                    }
                }
            } else {
                ForEach(snap.filteredRows(for: filter)) { row in
                    streamRow(row, hideAddon: false)
                }
            }
        }
        .scrollContentBackground(.hidden)
    }

    private func offlineDownloadBanner(for downloaded: DownloadItem) -> some View {
        Button {
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
            playAfterDismissal { [store] in _ = store.startOfflinePlayback(for: downloaded) }
        } label: {
            HStack(spacing: 12) {
                Image(systemName: "checkmark.circle.fill")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.action)

                VStack(alignment: .leading, spacing: 2) {
                    Text("Downloaded — \(L10n.tr(.downloadsPlayOffline))")
                        .font(.subheadline.weight(.bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)

                    Text(downloaded.formattedSizeSummary)
                        .font(.caption.weight(.medium).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                Image(systemName: "play.fill")
                    .font(.system(size: 12.5, weight: .bold))
                    .foregroundStyle(.white)
                    .frame(width: 32, height: 32)
                    .background(Circle().fill(LumenfinTheme.action))
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 11)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(LumenfinTheme.actionSoft)
                    .overlay(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(LumenfinTheme.actionBorder, lineWidth: 1)
                    )
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func streamRow(_ row: StreamRowModel, hideAddon: Bool) -> some View {
        let stream = row.stream
        let isLastUsed = row.isLastUsed
        let downloadable = isDownloadableStream(stream)

        return HStack(spacing: 6) {
            Button {
                handleSelection(stream)
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: stream.external ? "arrow.up.right" : "play.fill")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.accent)
                        .accessibilityHidden(true)

                    VStack(alignment: .leading, spacing: 6) {
                        StreamMetadata(
                            stream: stream,
                            status: isLastUsed ? "Last used" : nil,
                            hideAddon: hideAddon
                        )

                        if !row.trimmedName.isEmpty {
                            Text(row.trimmedName)
                                .font(.subheadline.weight(.bold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .lineLimit(2)
                                .multilineTextAlignment(.leading)
                        }

                        if !row.formattedDescription.isEmpty {
                            Text(row.formattedDescription)
                                .font(.footnote)
                                .foregroundStyle(LumenfinTheme.fgSecondary)
                                .lineLimit(textSize.isAccessibilitySize ? nil : 3)
                                .multilineTextAlignment(.leading)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(stream.external ? "Opens in another app" : "Plays this stream")

            if downloadable {
                streamDownloadButton(for: stream)
            }
        }
        .listRowBackground(isLastUsed ? LumenfinTheme.accentSoft : nil)
        .contextMenu {
            if downloadable {
                Button {
                    startDownload(for: stream)
                } label: {
                    Label(L10n.tr(.playerDownloadVideo), systemImage: "arrow.down.circle")
                }
                .disabled(isStreamDownloading(stream))
            }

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

    private func isDownloadableStream(_ stream: StreamSource) -> Bool {
        guard let scheme = stream.url.scheme?.lowercased() else {
            return false
        }
        return scheme == "http" || scheme == "https"
    }

    private func isStreamDownloading(_ stream: StreamSource) -> Bool {
        store.downloadManager.items.contains {
            $0.sourceURL == stream.url && $0.status.isInProgress
        }
    }

    private func isStreamDownloaded(_ stream: StreamSource) -> Bool {
        store.downloadManager.items.contains {
            $0.sourceURL == stream.url
                && $0.status.isCompleted
                && store.downloadManager.fileExists(for: $0)
        }
    }

    @ViewBuilder
    private func streamDownloadButton(for stream: StreamSource) -> some View {
        let downloading = isStreamDownloading(stream)
        let downloaded = isStreamDownloaded(stream)

        Button {
            if downloading {
                showCopiedToast("Download in progress")
            } else if downloaded {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                showCopiedToast("Already downloaded")
            } else {
                startDownload(for: stream)
            }
        } label: {
            Group {
                if downloading {
                    ProgressView()
                        .controlSize(.small)
                        .tint(LumenfinTheme.accent)
                } else if downloaded {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.title3.weight(.medium))
                        .foregroundStyle(LumenfinTheme.action)
                } else {
                    Image(systemName: "arrow.down.circle")
                        .font(.title3.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
            .frame(width: 44, height: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(L10n.tr(.playerDownloadVideo))
        .accessibilityValue(downloading ? "In progress" : downloaded ? "Downloaded" : "")
    }

    private func startDownload(for stream: StreamSource) {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        if store.downloadManager.startVideoDownload(meta: meta, episode: episode, stream: stream) != nil {
            showCopiedToast("Download started")
        } else {
            showCopiedToast("Unable to start download")
        }
    }

    private var externalPlayers: [PreferredPlayer] {
        [.infuse, .vlc, .outplayer, .vidhub]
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
            playAfterDismissal { [store, meta, episode] in
                store.startPlayback(meta: meta, episode: episode, stream: stream)
            }
        }
    }

    private func loadStreams() async {
        loadState = .loading
        filter = .all
        do {
            let streams = try await store.fetchStreams(kind: meta.kind, videoId: videoId, refresh: reloadToken > 0)
            let historyEntry = episode.flatMap { store.historyEntry(for: meta, episode: $0) }
                ?? store.historyEntry(for: meta, videoId: videoId)
            let savedStream = historyEntry?.lastStream
            let matchedId: String?
            if let savedStream,
               let matchIndex = StreamSource.findMatchIndex(in: streams, saved: savedStream),
               streams.indices.contains(matchIndex)
            {
                matchedId = streams[matchIndex].id
            } else {
                matchedId = nil
            }

            var allRows: [StreamRowModel] = []
            allRows.reserveCapacity(streams.count)
            var torBoxRows: [StreamRowModel] = []
            var addonOrder: [String] = []
            var rowsByAddon: [String: [StreamRowModel]] = [:]

            for stream in streams {
                let addonKey = normalizedAddonName(stream.addonName)
                let row = StreamRowModel(
                    stream: stream,
                    trimmedName: stream.name.trimmingCharacters(in: .whitespacesAndNewlines),
                    formattedDescription: formattedDescription(stream.description),
                    isLastUsed: stream.id == matchedId
                )
                allRows.append(row)
                if stream.isTorBox {
                    torBoxRows.append(row)
                }
                if rowsByAddon[addonKey] == nil {
                    addonOrder.append(addonKey)
                }
                rowsByAddon[addonKey, default: []].append(row)
            }

            let grouped = addonOrder.map { name in
                AddonStreamGroup(addonName: name, rows: rowsByAddon[name] ?? [])
            }
            let snap = StreamPickerSnapshot(
                allRows: allRows,
                torBoxRows: torBoxRows,
                groupedRows: grouped,
                rowsByAddon: rowsByAddon,
                uniqueAddonNames: addonOrder
            )
            loadState = .loaded(snap)
        } catch is CancellationError {
            return
        } catch {
            loadState = .failed(error.localizedDescription)
        }
    }
}
