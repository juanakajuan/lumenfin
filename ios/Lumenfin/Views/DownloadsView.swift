import SwiftUI
import UIKit

public struct DownloadsView: View {
    @Environment(AppStore.self) private var store

    @State private var selectedFilter: DownloadFilter = .all
    @State private var searchQuery = ""
    @State private var showClearAllConfirmation = false

    public init() {}

    private var allItems: [DownloadItem] {
        store.downloadManager.items
    }

    private var filteredItems: [DownloadItem] {
        allItems.filter { item in
            selectedFilter.matches(item) && item.matchesQuery(searchQuery)
        }
    }

    private var hasCompletedOrFailed: Bool {
        allItems.contains { !$0.status.isInProgress }
    }

    private var storageText: String {
        DownloadByteFormatter.format(store.downloadManager.totalStorageBytes())
    }

    public var body: some View {
        VStack(spacing: 0) {
            controlsHeader

            if allItems.isEmpty {
                ScrollView(.vertical, showsIndicators: false) {
                    emptyDownloadsView
                        .padding(.horizontal, 16)
                        .padding(.top, 16)
                        .padding(.bottom, 20)
                }
            } else if filteredItems.isEmpty {
                ScrollView(.vertical, showsIndicators: false) {
                    emptyFilteredView
                        .padding(.horizontal, 16)
                        .padding(.top, 16)
                        .padding(.bottom, 20)
                }
            } else {
                downloadsList
            }
        }
        .confirmationDialog(
            "Clear All Downloads?",
            isPresented: $showClearAllConfirmation,
            titleVisibility: .visible
        ) {
            Button("Clear All Downloads", role: .destructive) {
                UIImpactFeedbackGenerator(style: .medium).impactOccurred()
                store.downloadManager.clearAllDownloads()
            }
            Button(L10n.tr(.downloadsCancel), role: .cancel) {}
        } message: {
            Text("This removes all active and completed downloads and deletes their local files.")
        }
    }

    private var controlsHeader: some View {
        VStack(spacing: 10) {
            searchBar

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(DownloadFilter.allCases) { filter in
                        filterChip(for: filter)
                    }
                }
                .padding(.vertical, 1)
            }

            HStack(spacing: 8) {
                storageSummaryBadge

                Spacer()

                if !allItems.isEmpty {
                    clearMenuButton
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 10)
    }

    private var searchBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(LumenfinTheme.fgTertiary)

            TextField(L10n.tr(.downloadsSearchPlaceholder), text: $searchQuery)
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled(true)

            if !searchQuery.isEmpty {
                Button {
                    searchQuery = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 14, weight: .medium))
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Clear search")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private func filterChip(for filter: DownloadFilter) -> some View {
        let isSelected = selectedFilter == filter
        let count = filterCount(for: filter)

        return Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            selectedFilter = filter
        } label: {
            HStack(spacing: 5) {
                Text(filterTitle(for: filter))
                Text("(\(count))")
                    .monospacedDigit()
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(isSelected ? LumenfinTheme.accent : LumenfinTheme.fgSecondary)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(
                Capsule()
                    .fill(isSelected ? LumenfinTheme.accentSoft : LumenfinTheme.surface)
                    .overlay(
                        Capsule()
                            .strokeBorder(
                                isSelected ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                lineWidth: 1
                            )
                    )
            )
        }
        .buttonStyle(.plain)
    }

    private var storageSummaryBadge: some View {
        HStack(spacing: 6) {
            Image(systemName: "internaldrive")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(LumenfinTheme.accent)

            Text(storageText)
                .font(.caption.weight(.semibold).monospacedDigit())
                .foregroundStyle(LumenfinTheme.fgSecondary)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(
            Capsule()
                .fill(LumenfinTheme.surface)
                .overlay(
                    Capsule()
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private var clearMenuButton: some View {
        Menu {
            Button {
                UIImpactFeedbackGenerator(style: .light).impactOccurred()
                store.downloadManager.clearCompletedOrFailed()
            } label: {
                Label("Clear Completed & Failed", systemImage: "checkmark.circle.badge.xmark")
            }
            .disabled(!hasCompletedOrFailed)

            Button(role: .destructive) {
                showClearAllConfirmation = true
            } label: {
                Label("Clear All Downloads", systemImage: "trash")
            }
        } label: {
            Label("Clear", systemImage: "trash")
        }
        .lumenfinButton(.secondary, size: .small)
    }

    private var downloadsList: some View {
        List {
            ForEach(filteredItems) { item in
                let fileExists = store.downloadManager.fileExists(for: item)

                DownloadItemCard(
                    item: item,
                    fileExists: fileExists,
                    onPlayOffline: {
                        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
                        _ = store.startOfflinePlayback(for: item)
                    },
                    onCancel: {
                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                        store.downloadManager.cancelDownload(id: item.id)
                    },
                    onRetry: {
                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                        store.downloadManager.retryDownload(id: item.id)
                    },
                    onDelete: {
                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                        store.downloadManager.removeDownload(id: item.id)
                    }
                )
                .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: 14, style: .continuous))
                .contextMenu {
                    if item.kind == .video && item.status.isCompleted && fileExists {
                        Button {
                            _ = store.startOfflinePlayback(for: item)
                        } label: {
                            Label(L10n.tr(.downloadsPlayOffline), systemImage: "play.fill")
                        }
                    }

                    if item.status.isInProgress {
                        Button {
                            store.downloadManager.cancelDownload(id: item.id)
                        } label: {
                            Label(L10n.tr(.downloadsCancel), systemImage: "xmark.circle")
                        }
                    }

                    if item.status.isFailed || item.status.isCancelled {
                        Button {
                            store.downloadManager.retryDownload(id: item.id)
                        } label: {
                            Label(L10n.tr(.downloadsRetry), systemImage: "arrow.clockwise")
                        }
                    }

                    Button(role: .destructive) {
                        store.downloadManager.removeDownload(id: item.id)
                    } label: {
                        Label(L10n.tr(.downloadsDelete), systemImage: "trash")
                    }
                }
                .listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 6, trailing: 16))
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                    Button(role: .destructive) {
                        store.downloadManager.removeDownload(id: item.id)
                    } label: {
                        Label(L10n.tr(.downloadsDelete), systemImage: "trash")
                    }
                }
            }

            Color.clear
                .frame(height: 96)
                .listRowBackground(Color.clear)
                .listRowSeparator(.hidden)
                .listRowInsets(EdgeInsets())
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
    }

    private var emptyDownloadsView: some View {
        ContentUnavailableView {
            Label(L10n.tr(.downloadsEmpty), systemImage: "arrow.down.circle")
        } description: {
            Text("Download videos or subtitles from the stream picker or player to watch offline.")
        }
    }

    private var emptyFilteredView: some View {
        ContentUnavailableView {
            Label(L10n.tr(.downloadsEmpty), systemImage: "line.3.horizontal.decrease.circle")
        } description: {
            Text("No downloads match the current filter or search query.")
        } actions: {
            Button(L10n.tr(.downloadsAll)) {
                selectedFilter = .all
                searchQuery = ""
            }
            .lumenfinButton(.secondary, size: .small)
            .padding(.top, 4)
        }
    }

    private func filterTitle(for filter: DownloadFilter) -> String {
        switch filter {
        case .all:
            return L10n.tr(.downloadsAll)
        case .inProgress:
            return L10n.tr(.downloadsInProgress)
        case .completed:
            return L10n.tr(.downloadsCompleted)
        }
    }

    private func filterCount(for filter: DownloadFilter) -> Int {
        switch filter {
        case .all:
            return allItems.count
        case .inProgress:
            return store.downloadManager.activeCount
        case .completed:
            return store.downloadManager.completedCount
        }
    }
}

private struct DownloadItemCard: View {
    let item: DownloadItem
    let fileExists: Bool
    let onPlayOffline: () -> Void
    let onCancel: () -> Void
    let onRetry: () -> Void
    let onDelete: () -> Void

    private var episodeCode: String? {
        if let season = item.season, let episode = item.episode, season > 0 || episode > 0 {
            return String(format: "S%02dE%02d", season, episode)
        }
        return nil
    }

    private var canPlayOffline: Bool {
        item.kind == .video && item.status.isCompleted && fileExists
    }

    private var fallbackIconName: String {
        if item.kind == .subtitle {
            return "captions.bubble"
        }
        return item.metaKind == "series" ? "tv" : "film"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .top, spacing: 12) {
                posterThumbnail

                VStack(alignment: .leading, spacing: 6) {
                    Text(item.title)
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(2)

                    badgesRow

                    statusContent
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            actionRow
        }
        .padding(12)
        .groupedCard(cornerRadius: 14)
    }

    private var posterThumbnail: some View {
        Color.clear
            .frame(width: 52, height: 76)
            .overlay {
                CachedAsyncImage(url: item.posterURL, maxPixelSize: 200) { image in
                    image
                        .resizable()
                        .scaledToFill()
                } placeholder: {
                    ZStack {
                        LumenfinTheme.surface
                        Image(systemName: fallbackIconName)
                            .font(.system(size: 18, weight: .light))
                            .foregroundStyle(LumenfinTheme.fgMuted)
                    }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
            }
    }

    private var badgesRow: some View {
        HStack(spacing: 6) {
            Text(item.kind.label)
                .font(.caption2.weight(.bold))
                .foregroundStyle(item.kind == .video ? LumenfinTheme.accent : LumenfinTheme.fgSecondary)
                .padding(.horizontal, 7)
                .padding(.vertical, 2.5)
                .background(
                    Capsule()
                        .fill(item.kind == .video ? LumenfinTheme.accentSoft : LumenfinTheme.surface)
                        .overlay(
                            Capsule()
                                .strokeBorder(
                                    item.kind == .video ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                    lineWidth: 1
                                )
                        )
                )

            if let episodeCode {
                Text(episodeCode)
                    .font(.caption2.weight(.semibold).monospacedDigit())
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2.5)
                    .background(
                        Capsule()
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                Capsule()
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )
            }

            if item.status.isCompleted {
                Text(fileExists ? item.formattedSizeSummary : "Missing file")
                    .font(.caption2.weight(.medium).monospacedDigit())
                    .foregroundStyle(fileExists ? LumenfinTheme.fgSecondary : LumenfinTheme.warning)
                    .lineLimit(1)
            } else if item.status.isCancelled {
                Text("Cancelled")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .lineLimit(1)
            }
        }
    }

    @ViewBuilder
    private var statusContent: some View {
        switch item.status {
        case .inProgress:
            VStack(alignment: .leading, spacing: 4) {
                if let progress = item.progressFraction {
                    ProgressView(value: progress)
                        .tint(LumenfinTheme.accent)

                    HStack {
                        Text(item.formattedSizeSummary)
                            .font(.caption2.weight(.medium).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        Spacer()

                        Text("\(Int((progress * 100).rounded()))%")
                            .font(.caption2.weight(.semibold).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.accent)
                    }
                } else {
                    ProgressView()
                        .progressViewStyle(.linear)
                        .tint(LumenfinTheme.accent)

                    Text(item.formattedSizeSummary)
                        .font(.caption2.weight(.medium).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        case .failed(let message):
            HStack(alignment: .top, spacing: 5) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.caption2)
                    .padding(.top, 1)

                Text(message)
                    .font(.caption)
                    .lineLimit(2)
            }
            .foregroundStyle(LumenfinTheme.danger)
        case .completed, .cancelled:
            EmptyView()
        }
    }

    private var actionRow: some View {
        HStack(spacing: 8) {
            if canPlayOffline {
                Button(action: onPlayOffline) {
                    Label(L10n.tr(.downloadsPlayOffline), systemImage: "play.fill")
                }
                .lumenfinButton(.primary, size: .small)
            } else if item.status.isInProgress {
                Button(action: onCancel) {
                    Label(L10n.tr(.downloadsCancel), systemImage: "xmark")
                }
                .lumenfinButton(.secondary, size: .small)
            } else if item.status.isFailed || item.status.isCancelled {
                Button(action: onRetry) {
                    Label(L10n.tr(.downloadsRetry), systemImage: "arrow.clockwise")
                }
                .lumenfinButton(.secondary, size: .small)
            }

            Spacer()

            Button(role: .destructive, action: onDelete) {
                Label(L10n.tr(.downloadsDelete), systemImage: "trash")
            }
            .lumenfinButton(.destructive, size: .small)
        }
    }
}
