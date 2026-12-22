import SwiftUI

public struct LibraryView: View {
    private enum LibrarySegment: String, CaseIterable, Identifiable {
        case saved
        case history
        case downloads

        var id: String { rawValue }

        @MainActor
        var title: String {
            switch self {
            case .saved: return L10n.tr(.librarySaved)
            case .history: return L10n.tr(.libraryContinueWatching)
            case .downloads: return L10n.tr(.libraryDownloads)
            }
        }
    }

    private struct EpisodeTarget: Hashable {
        let meta: MediaMeta
        let initialEpisodeId: String?
    }

    private struct StreamPickerTarget: Identifiable, Hashable {
        let id = UUID()
        let meta: MediaMeta
        let episode: VideoEpisode?
    }

    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router

    @State private var navigationPath = NavigationPath()
    @State private var selectedSegment: LibrarySegment = .saved
    @State private var selectedKindFilter: String = "all"
    @State private var selectedSort: LibrarySort = .lastWatched
    @State private var showClearConfirmation = false
    @State private var streamPickerTarget: StreamPickerTarget?

    private let gridColumns: [GridItem] = [
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12)
    ]

    public init() {}

    private var availableKindFilters: [String] {
        var kinds = ["all", "movie", "series"]
        var seen = Set(kinds)
        let extras = store.library
            .map { $0.kind.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty && seen.insert($0).inserted }
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
        kinds.append(contentsOf: extras)
        return kinds
    }

    private var filteredLibrary: [MediaMeta] {
        store.sortedLibrary(
            kindFilter: selectedKindFilter == "all" ? nil : selectedKindFilter,
            sort: selectedSort
        )
    }

    private var continueWatchingEntries: [WatchHistoryEntry] {
        store.continueWatchingEntries
    }

    private var continueWatchingHydrationKey: String {
        guard selectedSegment == .history else { return "" }
        return continueWatchingEntries
            .filter(\.needsContinueWatchingMetadataHydration)
            .map(\.id)
            .joined(separator: "|")
    }

    public var body: some View {
        NavigationStack(path: $navigationPath) {
            ZStack {
                LumenfinTheme.pageBackgroundGradient
                    .ignoresSafeArea()

                VStack(spacing: 0) {
                    libraryHeader

                    switch selectedSegment {
                    case .saved:
                        savedTabContent
                    case .history:
                        historyTabContent
                    case .downloads:
                        DownloadsView()
                    }
                }
            }
            .navigationTitle(L10n.tr(.navLibrary))
            .toolbar {
                if selectedSegment == .history && (!continueWatchingEntries.isEmpty || !store.history.isEmpty) {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Clear All", systemImage: "trash", role: .destructive) {
                            showClearConfirmation = true
                        }
                        .foregroundStyle(LumenfinTheme.danger)
                        .tint(LumenfinTheme.danger)
                    }
                }
            }
            .navigationDestination(for: MediaMeta.self) { meta in
                DetailView(meta: meta)
            }
            .navigationDestination(for: EpisodeTarget.self) { target in
                DetailView(meta: target.meta, initialEpisodeId: target.initialEpisodeId)
            }
            .sheet(item: $streamPickerTarget) { target in
                StreamPickerSheet(meta: target.meta, episode: target.episode)
            }
            .task(id: continueWatchingHydrationKey) {
                guard !continueWatchingHydrationKey.isEmpty else { return }
                await store.hydrateContinueWatchingMetadataIfNeeded()
            }
            .confirmationDialog(
                "Clear Watch History?",
                isPresented: $showClearConfirmation,
                titleVisibility: .visible
            ) {
                Button("Clear All History", role: .destructive) {
                    store.clearHistory()
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This removes all Continue Watching items and playback progress from your library.")
            }
        }
    }

    private func count(for segment: LibrarySegment) -> Int {
        switch segment {
        case .saved:
            return store.library.count
        case .history:
            return continueWatchingEntries.count
        case .downloads:
            return store.downloadManager.items.count
        }
    }

    private var libraryHeader: some View {
        VStack(alignment: .leading, spacing: 14) {
            Picker(L10n.tr(.navLibrary), selection: $selectedSegment) {
                ForEach(LibrarySegment.allCases) { segment in
                    Text("\(segment.title) (\(count(for: segment)))").tag(segment)
                }
            }
            .pickerStyle(.segmented)

            if selectedSegment == .saved && !store.library.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        typeFilterMenu
                        sortMenu
                    }
                    .padding(.vertical, 1)
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 12)
    }

    private var typeFilterMenu: some View {
        Menu {
            Picker("Media type", selection: $selectedKindFilter) {
                ForEach(availableKindFilters, id: \.self) { kind in
                    Text(Self.kindLabel(for: kind)).tag(kind)
                }
            }
        } label: {
            Label(Self.kindLabel(for: selectedKindFilter), systemImage: selectedKindFilter == "series" ? "tv" : "film")
        }
        .lumenfinButton(selectedKindFilter == "all" ? .secondary : .primary, size: .small)
    }

    private var sortMenu: some View {
        Menu {
            Picker("Sort by", selection: $selectedSort) {
                ForEach(LibrarySort.allCases) { mode in
                    Text(mode.label).tag(mode)
                }
            }
        } label: {
            Label(selectedSort.label, systemImage: "arrow.up.arrow.down")
        }
        .lumenfinButton(.secondary, size: .small)
    }

    @ViewBuilder
    private var savedTabContent: some View {
        let items = filteredLibrary
        if store.library.isEmpty {
            ScrollView(.vertical, showsIndicators: false) {
                emptySavedLibraryCard
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                    .padding(.bottom, 20)
            }
        } else if items.isEmpty {
            ScrollView(.vertical, showsIndicators: false) {
                emptyFilteredLibraryCard
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                    .padding(.bottom, 20)
            }
        } else {
            ScrollView(.vertical, showsIndicators: false) {
                LazyVGrid(columns: gridColumns, alignment: .leading, spacing: 18) {
                    ForEach(items) { meta in
                        let watched = store.isMediaWatched(meta)
                        let entry = store.historyEntry(for: meta)
                        let progress: Double? = {
                            guard let entry, !entry.watched, entry.progress > 0.01 else { return nil }
                            return entry.progress
                        }()

                        NavigationLink(value: meta) {
                            PosterCard(
                                meta: meta,
                                showWatchedBadge: watched,
                                progress: progress
                            )
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Button {
                                if meta.isSeries {
                                    store.markSeriesWatched(meta: meta, watched: !watched)
                                } else {
                                    store.markWatched(meta: meta, episode: nil, watched: !watched)
                                }
                            } label: {
                                Label(
                                    watched ? "Mark Unwatched" : "Mark Watched",
                                    systemImage: watched ? "eye.slash" : "checkmark.circle"
                                )
                            }

                            Button(role: .destructive) {
                                store.toggleLibrary(meta)
                            } label: {
                                Label("Remove from Library", systemImage: "bookmark.slash")
                            }
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 8)
                .padding(.bottom, 20)
            }
        }
    }

    @ViewBuilder
    private var historyTabContent: some View {
        if continueWatchingEntries.isEmpty {
            ScrollView(.vertical, showsIndicators: false) {
                emptyHistoryCard
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                    .padding(.bottom, 20)
            }
        } else {
            List {
                ForEach(continueWatchingEntries) { entry in
                    HistoryEntryRow(
                        entry: entry,
                        onResume: {
                            resumeContinueWatching(entry)
                        },
                        onRemove: {
                            store.dismissContinueWatching(entry: entry)
                        }
                    )
                    .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: 14, style: .continuous))
                    .contextMenu {
                        Button {
                            navigationPath.append(EpisodeTarget(meta: entry.meta, initialEpisodeId: entry.videoId))
                        } label: {
                            Label("Details", systemImage: "info.circle")
                        }

                        Button(role: .destructive) {
                            store.dismissContinueWatching(entry: entry)
                        } label: {
                            Label("Remove from Continue Watching", systemImage: "xmark.circle")
                        }
                    }
                    .listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 6, trailing: 16))
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                        Button(role: .destructive) {
                            store.dismissContinueWatching(entry: entry)
                        } label: {
                            Label("Remove", systemImage: "trash")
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
    }

    private func resumeContinueWatching(_ entry: WatchHistoryEntry) {
        if !store.resumeContinueWatching(entry) {
            streamPickerTarget = StreamPickerTarget(meta: entry.meta, episode: entry.resolvedEpisode)
        }
    }

    private var emptySavedLibraryCard: some View {
        ContentUnavailableView {
            Label("Your Library is Empty", systemImage: "bookmark.fill")
        } description: {
            Text("Save movies and series from Discover, or sign in to Cloud Sync in Settings to sync your library.")
        } actions: {
            VStack(spacing: 10) {
                Button {
                    router.openTab(.discover)
                } label: {
                    Text("Open Discover")
                        .frame(maxWidth: .infinity)
                }
                .lumenfinButton(.primary)

                Button {
                    router.openSettings()
                } label: {
                    Text("Cloud Sync Settings")
                        .frame(maxWidth: .infinity)
                }
                .lumenfinButton(.secondary)
            }
            .frame(maxWidth: 240)
            .padding(.top, 4)
        }
    }

    private var emptyFilteredLibraryCard: some View {
        ContentUnavailableView {
            Label("No \(Self.kindLabel(for: selectedKindFilter)) Titles", systemImage: "line.3.horizontal.decrease.circle")
        } description: {
            Text("None of your saved titles match the current filter.")
        } actions: {
            Button("Show All") {
                selectedKindFilter = "all"
            }
            .lumenfinButton(.secondary)
            .padding(.top, 4)
        }
    }

    private var emptyHistoryCard: some View {
        ContentUnavailableView {
            Label("Nothing in Progress", systemImage: "clock.arrow.circlepath")
        } description: {
            Text("Movies and episodes you start watching will appear here with your resume progress.")
        } actions: {
            Button {
                router.openTab(.discover)
            } label: {
                Text("Open Discover")
                    .frame(minWidth: 180)
            }
            .lumenfinButton(.primary)
            .padding(.top, 4)
        }
    }

    private static func kindLabel(for kind: String) -> String {
        switch kind.lowercased() {
        case "all": return "All"
        case "movie": return "Movie"
        case "series": return "Series"
        case "tv": return "TV"
        case "channel": return "Channel"
        default: return kind.capitalized
        }
    }
}

private struct HistoryEntryRow: View {
    let entry: WatchHistoryEntry
    let onResume: () -> Void
    let onRemove: () -> Void

    private var artworkURLs: [URL] {
        entry.continueWatchingArtworkURLs
    }

    private var clampedProgress: Double {
        min(max(entry.progress, 0), 1)
    }

    private var percentWatchedLabel: String {
        if entry.isCompleted {
            return "Watched"
        }
        let percent = Int((clampedProgress * 100).rounded())
        return "\(percent)% watched"
    }

    private var relativeTimeLabel: String {
        entry.updatedAt.formatted(.relative(presentation: .named))
    }

    var body: some View {
        HStack(spacing: 12) {
            Button(action: onResume) {
                HStack(spacing: 12) {
                    Color.clear
                        .frame(width: 108, height: 62)
                        .overlay {
                            thumbnailImage
                        }
                        .overlay {
                            LumenfinTheme.thumbScrim
                        }
                        .overlay {
                            Circle()
                                .fill(LumenfinTheme.overlayBadge)
                                .frame(width: 26, height: 26)
                                .overlay {
                                    Image(systemName: "play.fill")
                                        .font(.system(size: 10, weight: .bold))
                                        .foregroundStyle(LumenfinTheme.fgPrimary)
                                        .offset(x: 1)
                                }
                        }
                        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
                        .overlay {
                            RoundedRectangle(cornerRadius: 9, style: .continuous)
                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                        }

                    VStack(alignment: .leading, spacing: 5) {
                        Text(entry.meta.name)
                            .font(.system(size: 14, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .lineLimit(1)

                        Text(entry.subtitleLabel)
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(1)

                        ProgressView(value: clampedProgress)
                            .tint(entry.isCompleted ? LumenfinTheme.action : LumenfinTheme.accent)

                        HStack(spacing: 5) {
                            Text(percentWatchedLabel)
                                .font(.system(size: 11, weight: .semibold).monospacedDigit())
                                .foregroundStyle(entry.isCompleted ? LumenfinTheme.action : LumenfinTheme.fgSecondary)

                            Text("·")
                                .font(.system(size: 11, weight: .bold))
                                .foregroundStyle(LumenfinTheme.fgMuted)

                            Text(relativeTimeLabel)
                                .font(.system(size: 11, weight: .medium))
                                .foregroundStyle(LumenfinTheme.fgTertiary)
                                .lineLimit(1)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            Button("Remove \(entry.meta.name) from history", systemImage: "xmark", action: onRemove)
                .lumenfinIconButton(size: .small, foreground: LumenfinTheme.fgSecondary)
        }
        .padding(11)
        .groupedCard(cornerRadius: 14)
    }

    @ViewBuilder
    private var thumbnailImage: some View {
        CachedAsyncImage(urls: artworkURLs, maxPixelSize: 320) { image in
            image
                .resizable()
                .scaledToFill()
        } placeholder: {
            thumbnailPlaceholder
        }
    }

    private var thumbnailPlaceholder: some View {
        ZStack {
            LumenfinTheme.cardBg
            Image(systemName: entry.meta.isSeries ? "tv" : "film")
                .font(.system(size: 18, weight: .light))
                .foregroundStyle(LumenfinTheme.fgMuted)
        }
    }
}
