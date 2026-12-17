import SwiftUI

public struct LibraryView: View {
    private enum LibrarySegment: String, CaseIterable, Identifiable {
        case saved
        case history

        var id: String { rawValue }

        var title: String {
            switch self {
            case .saved: return "Saved"
            case .history: return "Continue Watching"
            }
        }
    }

    private struct EpisodeTarget: Hashable {
        let meta: MediaMeta
        let initialEpisodeId: String?
    }

    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router

    @State private var selectedSegment: LibrarySegment = .saved
    @State private var selectedKindFilter: String = "all"
    @State private var selectedSort: LibrarySort = .lastWatched
    @State private var showClearConfirmation = false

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

    public var body: some View {
        NavigationStack {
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
                    }
                }
            }
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: MediaMeta.self) { meta in
                DetailView(meta: meta)
            }
            .navigationDestination(for: EpisodeTarget.self) { target in
                DetailView(meta: target.meta, initialEpisodeId: target.initialEpisodeId)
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

    private var libraryHeader: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .center) {
                Text("Library")
                    .font(.system(size: 28, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer(minLength: 0)

                if selectedSegment == .history && (!continueWatchingEntries.isEmpty || !store.history.isEmpty) {
                    Button {
                        showClearConfirmation = true
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: "trash")
                                .font(.system(size: 11.5, weight: .semibold))
                            Text("Clear All")
                                .font(.system(size: 12.5, weight: .semibold))
                        }
                        .foregroundStyle(LumenfinTheme.danger)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 7)
                        .background(
                            Capsule(style: .continuous)
                                .fill(LumenfinTheme.dangerSoft)
                                .overlay(
                                    Capsule(style: .continuous)
                                        .strokeBorder(LumenfinTheme.danger.opacity(0.35), lineWidth: 1)
                                )
                        )
                    }
                    .buttonStyle(.plain)
                }
            }

            segmentedControl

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
            ForEach(availableKindFilters, id: \.self) { kind in
                Button {
                    selectedKindFilter = kind
                } label: {
                    if selectedKindFilter == kind {
                        Label(Self.kindLabel(for: kind), systemImage: "checkmark")
                    } else {
                        Text(Self.kindLabel(for: kind))
                    }
                }
            }
        } label: {
            LibraryFilterPill(
                icon: selectedKindFilter == "series" ? "tv" : "film",
                title: Self.kindLabel(for: selectedKindFilter),
                isHighlighted: selectedKindFilter != "all"
            )
        }
    }

    private var sortMenu: some View {
        Menu {
            ForEach(LibrarySort.allCases) { sortMode in
                Button {
                    selectedSort = sortMode
                } label: {
                    if selectedSort == sortMode {
                        Label(sortMode.label, systemImage: "checkmark")
                    } else {
                        Text(sortMode.label)
                    }
                }
            }
        } label: {
            LibraryFilterPill(
                icon: "arrow.up.arrow.down",
                title: selectedSort.label,
                isHighlighted: selectedSort != .lastWatched
            )
        }
    }

    private var segmentedControl: some View {
        HStack(spacing: 6) {
            ForEach(LibrarySegment.allCases) { segment in
                let isSelected = selectedSegment == segment
                let count = segment == .saved ? store.library.count : continueWatchingEntries.count

                Button {
                    withAnimation(.snappy(duration: 0.22)) {
                        selectedSegment = segment
                    }
                } label: {
                    HStack(spacing: 6) {
                        Text(segment.title)
                            .font(.system(size: 13.5, weight: .semibold))
                            .foregroundStyle(isSelected ? LumenfinTheme.fgPrimary : LumenfinTheme.fgSecondary)
                            .lineLimit(1)

                        Text("\(count)")
                            .font(.system(size: 11, weight: .bold).monospacedDigit())
                            .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgTertiary)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(isSelected ? LumenfinTheme.accent : LumenfinTheme.surface)
                            )
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 9)
                    .background(
                        RoundedRectangle(cornerRadius: 11, style: .continuous)
                            .fill(isSelected ? LumenfinTheme.surfaceStrong : Color.clear)
                            .overlay(
                                RoundedRectangle(cornerRadius: 11, style: .continuous)
                                    .strokeBorder(
                                        isSelected ? LumenfinTheme.borderGlass : Color.clear,
                                        lineWidth: 1
                                    )
                            )
                    )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(4)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(LumenfinTheme.glassPanelGradient)
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    @ViewBuilder
    private var savedTabContent: some View {
        if store.library.isEmpty {
            ScrollView(.vertical, showsIndicators: false) {
                emptySavedLibraryCard
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                    .padding(.bottom, 100)
            }
        } else if filteredLibrary.isEmpty {
            ScrollView(.vertical, showsIndicators: false) {
                emptyFilteredLibraryCard
                    .padding(.horizontal, 16)
                    .padding(.top, 16)
                    .padding(.bottom, 100)
            }
        } else {
            ScrollView(.vertical, showsIndicators: false) {
                LazyVGrid(columns: gridColumns, alignment: .leading, spacing: 18) {
                    ForEach(filteredLibrary) { meta in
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
                .padding(.bottom, 104)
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
                    .padding(.bottom, 100)
            }
        } else {
            List {
                ForEach(continueWatchingEntries) { entry in
                    ZStack {
                        NavigationLink(value: EpisodeTarget(meta: entry.meta, initialEpisodeId: entry.videoId)) {
                            EmptyView()
                        }
                        .opacity(0)

                        HistoryEntryRow(entry: entry) {
                            store.dismissContinueWatching(entry: entry)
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

    private var emptySavedLibraryCard: some View {
        VStack(spacing: 14) {
            ZStack {
                Circle()
                    .fill(LumenfinTheme.accentSoft)
                    .frame(width: 56, height: 56)
                    .overlay(
                        Circle()
                            .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                    )

                Image(systemName: "bookmark.fill")
                    .font(.system(size: 22, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)
            }

            Text("Your Library is Empty")
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("Save movies and series from Discover, or link your Stremio account to import your library.")
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)

            VStack(spacing: 10) {
                Button {
                    router.openTab(.discover)
                } label: {
                    Text("Open Discover")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(Color.white)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 11)
                        .background(
                            Capsule(style: .continuous)
                                .fill(LumenfinTheme.accent)
                        )
                }
                .buttonStyle(.plain)

                Button {
                    router.openSettings()
                } label: {
                    Text("Link Stremio Account")
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 10)
                        .background(
                            Capsule(style: .continuous)
                                .fill(LumenfinTheme.surfaceHover)
                                .overlay(
                                    Capsule(style: .continuous)
                                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                                )
                        )
                }
                .buttonStyle(.plain)
            }
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 32)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private var emptyFilteredLibraryCard: some View {
        VStack(spacing: 14) {
            ZStack {
                Circle()
                    .fill(LumenfinTheme.accentSoft)
                    .frame(width: 56, height: 56)
                    .overlay(
                        Circle()
                            .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                    )

                Image(systemName: "line.3.horizontal.decrease.circle")
                    .font(.system(size: 22, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)
            }

            Text("No \(Self.kindLabel(for: selectedKindFilter)) Titles")
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("None of your saved titles match the current filter.")
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)

            Button {
                selectedKindFilter = "all"
            } label: {
                Text("Show All")
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 20)
                    .padding(.vertical, 10)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.surfaceHover)
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.plain)
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 32)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private var emptyHistoryCard: some View {
        VStack(spacing: 14) {
            ZStack {
                Circle()
                    .fill(LumenfinTheme.accentSoft)
                    .frame(width: 56, height: 56)
                    .overlay(
                        Circle()
                            .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                    )

                Image(systemName: "clock.arrow.circlepath")
                    .font(.system(size: 22, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)
            }

            Text("Nothing in Progress")
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("Movies and episodes you start watching will appear here with your resume progress.")
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)

            Button {
                router.openTab(.discover)
            } label: {
                Text("Open Discover")
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(Color.white)
                    .padding(.horizontal, 22)
                    .padding(.vertical, 10)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.accent)
                    )
            }
            .buttonStyle(.plain)
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 32)
        .lumenfinGlassCard(cornerRadius: 18)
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

private struct LibraryFilterPill: View {
    let icon: String
    let title: String
    let isHighlighted: Bool

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: icon)
                .font(.system(size: 11.5, weight: .semibold))
                .foregroundStyle(isHighlighted ? LumenfinTheme.accent : LumenfinTheme.fgSecondary)

            Text(title)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(1)

            Image(systemName: "chevron.down")
                .font(.system(size: 10, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgTertiary)
        }
        .padding(.horizontal, 13)
        .padding(.vertical, 8)
        .background(
            Capsule(style: .continuous)
                .fill(isHighlighted ? AnyShapeStyle(LumenfinTheme.accentSoft) : AnyShapeStyle(LumenfinTheme.glassPanelGradient))
                .overlay(
                    Capsule(style: .continuous)
                        .strokeBorder(
                            isHighlighted ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                            lineWidth: 1
                        )
                )
        )
    }
}

private struct HistoryEntryRow: View {
    let entry: WatchHistoryEntry
    let onRemove: () -> Void

    private var artworkURL: URL? {
        entry.meta.background ?? entry.meta.poster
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

                GeometryReader { proxy in
                    ZStack(alignment: .leading) {
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.progressTrack)

                        Capsule(style: .continuous)
                            .fill(entry.isCompleted ? LumenfinTheme.action : LumenfinTheme.accent)
                            .frame(width: max(0, proxy.size.width * clampedProgress))
                    }
                }
                .frame(height: 3.5)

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

            Spacer(minLength: 4)

            Button {
                onRemove()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 11, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .frame(width: 28, height: 28)
                    .background(
                        Circle()
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                Circle()
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Remove \(entry.meta.name) from history")
        }
        .padding(11)
        .lumenfinGlassCard(cornerRadius: 14)
    }

    @ViewBuilder
    private var thumbnailImage: some View {
        if let url = artworkURL {
            AsyncImage(url: url, transaction: Transaction(animation: .easeInOut(duration: 0.2))) { phase in
                switch phase {
                case let .success(image):
                    image
                        .resizable()
                        .scaledToFill()
                case .empty, .failure:
                    thumbnailPlaceholder
                @unknown default:
                    thumbnailPlaceholder
                }
            }
        } else {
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
