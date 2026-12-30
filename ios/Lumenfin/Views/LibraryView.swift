import SwiftUI

public struct LibraryView: View {
    private enum LibraryRoute: Hashable {
        case watchStats
    }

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

    private enum ListSheetMode: Identifiable {
        case create
        case rename(CustomList)

        var id: String {
            switch self {
            case .create: return "create"
            case .rename(let list): return "rename::\(list.id)"
            }
        }
    }

    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router

    @State private var navigationPath = NavigationPath()
    @State private var selectedSegment: LibrarySegment = .saved
    @State private var activeView: WatchlistViewSelection = .watchLater
    @State private var selectedKindFilter: String = "all"
    @State private var selectedSort: LibrarySort = .lastAdded
    @State private var showClearConfirmation = false
    @State private var listSheetMode: ListSheetMode?
    @State private var deletingCustomList: CustomList?
    @State private var streamPickerTarget: StreamPickerTarget?

    private static let savedScrollTopAnchorId = "library-saved-scroll-top"

    @Environment(\.dynamicTypeSize) private var dynamicTypeSize

    public init() {}

    private var resolvedActiveView: WatchlistViewSelection {
        store.resolveWatchlistView(activeView)
    }

    private var activeListMetas: [MediaMeta] {
        switch resolvedActiveView {
        case .watchLater:
            return store.listMetas(for: WatchlistConstants.watchLaterId).map(\.meta)
        case .following:
            return store.listMetas(for: WatchlistConstants.followingId).map(\.meta)
        case .favorites:
            return store.listMetas(for: WatchlistConstants.favoritesId).map(\.meta)
        case .rated:
            return store.sortedListMetas(for: .rated, kindFilter: nil, sort: .lastRated)
        case .watched:
            return store.watchedMetas()
        case .custom(let listId):
            return store.listMetas(for: listId).map(\.meta)
        case .localFiles:
            return store.localFiles
        }
    }

    private var availableKindFilters: [String] {
        var kinds = ["all"]
        var seen = Set(kinds)
        let extras = activeListMetas
            .map { $0.kind.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty && seen.insert($0).inserted }
            .sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
        kinds.append(contentsOf: extras)
        return kinds
    }

    private var effectiveKindFilter: String {
        availableKindFilters.contains(selectedKindFilter) ? selectedKindFilter : "all"
    }

    private var effectiveSort: LibrarySort {
        selectedSort.resolved(for: resolvedActiveView)
    }

    private var filteredListItems: [MediaMeta] {
        store.sortedListMetas(
            for: resolvedActiveView,
            kindFilter: effectiveKindFilter == "all" ? nil : effectiveKindFilter,
            sort: effectiveSort
        )
    }

    private var activeListTitle: String {
        switch resolvedActiveView {
        case .watchLater:
            return "Watch Later"
        case .following:
            return "Following"
        case .favorites:
            return "Favorites"
        case .rated:
            return L10n.tr(.libraryRated)
        case .watched:
            return "Watched"
        case .custom(let listId):
            return store.customList(byId: listId)?.name ?? "List"
        case .localFiles:
            return "Local Files"
        }
    }

    private var activeCustomList: CustomList? {
        guard case .custom(let listId) = resolvedActiveView else { return nil }
        return store.customList(byId: listId)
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

    private var watchedHydrationKey: String {
        guard selectedSegment == .saved, resolvedActiveView == .watched else { return "" }
        let pending = store.watchedEntriesNeedingMetadataHydration
        guard !pending.isEmpty else { return "" }
        let addonSignature = store.addons.map(\.id).joined(separator: ",")
        return "\(addonSignature)::\(pending.joined(separator: "|"))"
    }

    public var body: some View {
        NavigationStack(path: $navigationPath) {
            ZStack {
                LumenfinTheme.bgPrimary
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
            .onAppear {
                if store.isSyncSignedIn {
                    Task {
                        await store.syncNow(backgroundPoll: true, pushLocal: false)
                    }
                }
            }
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
            .navigationDestination(for: DetailRouteTarget.self) { target in
                DetailView(meta: target.meta, initialEpisodeId: target.initialEpisodeId)
            }
            .navigationDestination(for: LibraryRoute.self) { route in
                switch route {
                case .watchStats:
                    WatchStatsView()
                }
            }
            .streamPickerSheet(item: $streamPickerTarget)
            .sheet(item: $listSheetMode) { mode in
                switch mode {
                case .create:
                    ListEditorSheet(
                        title: "New List",
                        confirmLabel: "Create List",
                        initialName: ""
                    ) { name in
                        let created = try store.createCustomList(name: name)
                        activeView = .custom(created.id)
                        selectedKindFilter = "all"
                    }
                case .rename(let list):
                    ListEditorSheet(
                        title: "Rename List",
                        confirmLabel: "Save Name",
                        initialName: list.name
                    ) { name in
                        try store.renameCustomList(id: list.id, newName: name)
                    }
                }
            }
            .confirmationDialog(
                "Delete \"\(deletingCustomList?.name ?? "List")\"?",
                isPresented: Binding(
                    get: { deletingCustomList != nil },
                    set: { if !$0 { deletingCustomList = nil } }
                ),
                titleVisibility: .visible
            ) {
                Button("Delete List", role: .destructive) {
                    if let target = deletingCustomList {
                        let wasViewing = activeView == .custom(target.id)
                        store.deleteCustomList(id: target.id)
                        if wasViewing {
                            activeView = .watchLater
                            selectedKindFilter = "all"
                        }
                    }
                    deletingCustomList = nil
                }
                Button("Cancel", role: .cancel) {
                    deletingCustomList = nil
                }
            } message: {
                Text("Titles in this list will only be removed from this list. Memberships in Watch Later, Following, Favorites, and other lists are kept.")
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
                Text("This removes all Continue Watching items and playback progress from your watch history.")
            }
            .onAppear {
                consumePendingWatchlistView()
            }
            .onChange(of: router.pendingWatchlistView) { _, _ in
                consumePendingWatchlistView()
            }
            .task(id: continueWatchingHydrationKey) {
                guard !continueWatchingHydrationKey.isEmpty else { return }
                await store.hydrateContinueWatchingMetadataIfNeeded()
            }
            .task(id: watchedHydrationKey) {
                guard !watchedHydrationKey.isEmpty else { return }
                await store.hydrateWatchedMetadataIfNeeded()
            }
        }
    }

    private func consumePendingWatchlistView() {
        guard let pending = router.pendingWatchlistView else { return }
        let resolved = store.resolveWatchlistView(pending)
        selectedSegment = .saved
        activeView = resolved
        selectedKindFilter = "all"
        selectedSort = selectedSort.resolved(for: resolved)
        router.pendingWatchlistView = nil
    }

    private func count(for segment: LibrarySegment) -> Int {
        switch segment {
        case .saved:
            return store.totalSavedTitlesCount
        case .history:
            return continueWatchingEntries.count
        case .downloads:
            return store.downloadManager.items.count
        }
    }

    private var libraryHeader: some View {
        VStack(alignment: .leading, spacing: 12) {
            let picker = Picker(L10n.tr(.navLibrary), selection: $selectedSegment) {
                ForEach(LibrarySegment.allCases) { segment in
                    let title = segment == .history && dynamicTypeSize < .xxLarge
                        ? L10n.tr(.libraryResume) : segment.title
                    Text("\(title) (\(count(for: segment)))")
                        .accessibilityLabel("\(segment.title) (\(count(for: segment)))")
                        .tag(segment)
                }
            }
            if dynamicTypeSize >= .xxLarge {
                picker.pickerStyle(.menu)
            } else {
                picker.pickerStyle(.segmented)
            }

            if selectedSegment == .saved {
                watchlistSwitcherRow

                if !activeListMetas.isEmpty || resolvedActiveView == .following || resolvedActiveView == .watched || activeCustomList != nil {
                    watchlistToolbarRow
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 12)
    }

    private var watchlistSwitcherRow: some View {
        let currentView = resolvedActiveView
        let wlCount = store.listItemCount(for: WatchlistConstants.watchLaterId)
        let folCount = store.listItemCount(for: WatchlistConstants.followingId)
        let favCount = store.listItemCount(for: WatchlistConstants.favoritesId)
        let watchedCount = store.watchedMetas().count
        let customLists = store.activeCustomLists
        let localCount = store.localFiles.count

        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                watchlistPill(
                    title: "Watch Later",
                    count: wlCount,
                    systemImage: currentView == .watchLater ? "bookmark.fill" : "bookmark",
                    isSelected: currentView == .watchLater
                ) {
                    selectWatchlistView(.watchLater)
                }

                watchlistPill(
                    title: "Following",
                    count: folCount,
                    systemImage: "calendar",
                    isSelected: currentView == .following
                ) {
                    selectWatchlistView(.following)
                }

                watchlistPill(
                    title: "Favorites",
                    count: favCount,
                    systemImage: currentView == .favorites ? "heart.fill" : "heart",
                    isSelected: currentView == .favorites
                ) {
                    selectWatchlistView(.favorites)
                }

                watchlistPill(
                    title: L10n.tr(.libraryRated),
                    count: store.ratings.values.count { $0.stars != nil },
                    systemImage: currentView == .rated ? "star.fill" : "star",
                    isSelected: currentView == .rated
                ) {
                    selectWatchlistView(.rated)
                }

                watchlistPill(
                    title: "Watched",
                    count: watchedCount,
                    systemImage: "checkmark",
                    isSelected: currentView == .watched
                ) {
                    selectWatchlistView(.watched)
                }

                ForEach(customLists) { list in
                    let isSelected = currentView == .custom(list.id)
                    let listCount = store.listItemCount(for: list.id)
                    watchlistPill(
                        title: list.name,
                        count: listCount,
                        systemImage: "list.bullet",
                        isSelected: isSelected
                    ) {
                        selectWatchlistView(.custom(list.id))
                    }
                    .contextMenu {
                        Button {
                            listSheetMode = .rename(list)
                        } label: {
                            Label("Rename List", systemImage: "pencil")
                        }

                        Button(role: .destructive) {
                            deletingCustomList = list
                        } label: {
                            Label("Delete List", systemImage: "trash")
                        }
                    }
                }

                if localCount > 0 {
                    watchlistPill(
                        title: "Local Files",
                        count: localCount,
                        systemImage: "folder",
                        isSelected: currentView == .localFiles
                    ) {
                        selectWatchlistView(.localFiles)
                    }
                }

                Button {
                    listSheetMode = .create
                } label: {
                    Label("New List", systemImage: "plus")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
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
                .accessibilityLabel("New List")
            }
            .padding(.vertical, 1)
        }
    }

    private func selectWatchlistView(_ next: WatchlistViewSelection) {
        activeView = next
        selectedKindFilter = "all"
        selectedSort = selectedSort.resolved(for: next)
    }

    private func watchlistPill(
        title: String,
        count: Int,
        systemImage: String,
        isSelected: Bool,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 6) {
                Image(systemName: systemImage)
                    .font(.system(size: 12, weight: .semibold))
                Text(title)
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)
                Text("\(count)")
                    .font(.system(size: 11.5, weight: .bold).monospacedDigit())
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(
                        Capsule(style: .continuous)
                            .fill(isSelected ? Color.white.opacity(0.22) : LumenfinTheme.surfaceHover)
                    )
            }
            .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgPrimary)
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .background(
                Capsule(style: .continuous)
                    .fill(isSelected ? LumenfinTheme.accent : LumenfinTheme.surface)
                    .overlay(
                        Capsule(style: .continuous)
                            .strokeBorder(
                                isSelected ? LumenfinTheme.accent : LumenfinTheme.borderSubtle,
                                lineWidth: 1
                            )
                    )
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(title), \(count)")
    }

    private var watchlistToolbarRow: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                if !activeListMetas.isEmpty {
                    if availableKindFilters.count > 2 {
                        typeFilterMenu
                    }
                    sortMenu
                }

                if resolvedActiveView == .following {
                    Button {
                        router.openTab(.calendar)
                    } label: {
                        Label("Calendar", systemImage: "calendar")
                    }
                    .lumenfinButton(.secondary, size: .small)
                }

                if resolvedActiveView == .watched {
                    NavigationLink(value: LibraryRoute.watchStats) {
                        Label("Watch Stats", systemImage: "chart.bar.xaxis")
                    }
                    .lumenfinButton(.secondary, size: .small)
                }

                if let custom = activeCustomList {
                    Button {
                        listSheetMode = .rename(custom)
                    } label: {
                        Label("Rename", systemImage: "pencil")
                    }
                    .lumenfinButton(.secondary, size: .small)

                    Button(role: .destructive) {
                        deletingCustomList = custom
                    } label: {
                        Label("Delete", systemImage: "trash")
                    }
                    .lumenfinButton(.secondary, size: .small)
                    .tint(LumenfinTheme.danger)
                }
            }
            .padding(.vertical, 1)
        }
    }

    private var typeFilterMenu: some View {
        Menu {
            ForEach(availableKindFilters, id: \.self) { kind in
                Button {
                    selectedKindFilter = kind
                } label: {
                    if effectiveKindFilter == kind {
                        Label(MediaKindFormatter.label(for: kind), systemImage: "checkmark")
                    } else {
                        Text(MediaKindFormatter.label(for: kind))
                    }
                }
            }
        } label: {
            Label(
                MediaKindFormatter.label(for: effectiveKindFilter),
                systemImage: effectiveKindFilter == "series" ? "tv" : "film"
            )
        }
        .lumenfinButton(effectiveKindFilter == "all" ? .secondary : .primary, size: .small)
    }

    private var sortMenu: some View {
        let currentSort = effectiveSort
        let available = LibrarySort.availableOptions(for: resolvedActiveView)
        let sortOptions = available.filter { !$0.isWatchFilter }
        let filterOptions = available.filter(\.isWatchFilter)
        let iconName: String = {
            switch currentSort {
            case .watched: return "checkmark.circle"
            case .notWatched: return "eye.slash"
            default: return "arrow.up.arrow.down"
            }
        }()

        return Menu {
            if filterOptions.isEmpty {
                ForEach(sortOptions) { mode in
                    Button {
                        selectedSort = mode
                    } label: {
                        if currentSort == mode {
                            Label(mode.label, systemImage: "checkmark")
                        } else {
                            Text(mode.label)
                        }
                    }
                }
            } else {
                Section("Sort") {
                    ForEach(sortOptions) { mode in
                        Button {
                            selectedSort = mode
                        } label: {
                            if currentSort == mode {
                                Label(mode.label, systemImage: "checkmark")
                            } else {
                                Text(mode.label)
                            }
                        }
                    }
                }

                Section("Filter") {
                    ForEach(filterOptions) { mode in
                        Button {
                            selectedSort = mode
                        } label: {
                            if currentSort == mode {
                                Label(mode.label, systemImage: "checkmark")
                            } else {
                                Text(mode.label)
                            }
                        }
                    }
                }
            }
        } label: {
            Label(currentSort.label, systemImage: iconName)
        }
        .lumenfinButton(currentSort.isWatchFilter ? .primary : .secondary, size: .small)
    }

    @ViewBuilder
    private var savedTabContent: some View {
        let items = filteredListItems
        if activeListMetas.isEmpty {
            ScrollView(.vertical, showsIndicators: false) {
                emptyActiveListCard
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
            ScrollViewReader { scrollProxy in
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(spacing: 0) {
                        Color.clear
                            .frame(height: 0)
                            .id(Self.savedScrollTopAnchorId)

                        LazyVGrid(columns: PosterLayout.columns(for: dynamicTypeSize), alignment: .leading, spacing: 18) {
                            ForEach(items) { meta in
                                let watched = resolvedActiveView == .watched || store.isMediaWatched(meta)
                                let entry = store.historyEntry(for: meta)
                                let progress: Double? = {
                                    guard resolvedActiveView != .watched else { return nil }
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

                                    if resolvedActiveView != .watched {
                                        Button(role: .destructive) {
                                            removeFromActiveList(meta)
                                        } label: {
                                            if resolvedActiveView == .rated {
                                                Label(L10n.tr(.removeRating), systemImage: "star.slash")
                                            } else {
                                                Label("Remove from \(activeListTitle)", systemImage: "bookmark.slash")
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        .padding(.horizontal, 16)
                        .padding(.top, 8)
                        .padding(.bottom, 20)
                    }
                }
                .onChange(of: resolvedActiveView) { _, _ in
                    scrollProxy.scrollTo(Self.savedScrollTopAnchorId, anchor: .top)
                }
                .onChange(of: effectiveKindFilter) { _, _ in
                    scrollProxy.scrollTo(Self.savedScrollTopAnchorId, anchor: .top)
                }
                .onChange(of: selectedSort) { _, _ in
                    scrollProxy.scrollTo(Self.savedScrollTopAnchorId, anchor: .top)
                }
            }
        }
    }

    private func removeFromActiveList(_ meta: MediaMeta) {
        switch resolvedActiveView {
        case .watchLater:
            store.removeFromList(WatchlistConstants.watchLaterId, kind: meta.kind, id: meta.id)
        case .following:
            store.removeFromList(WatchlistConstants.followingId, kind: meta.kind, id: meta.id)
        case .favorites:
            store.removeFromList(WatchlistConstants.favoritesId, kind: meta.kind, id: meta.id)
        case .rated:
            store.setRating(nil, for: meta)
        case .watched:
            break
        case .custom(let listId):
            store.removeFromList(listId, kind: meta.kind, id: meta.id)
        case .localFiles:
            store.removeLocalFile(kind: meta.kind, id: meta.id)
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
                            navigationPath.append(DetailRouteTarget(meta: entry.meta, initialEpisodeId: entry.videoId))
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

    @ViewBuilder
    private var emptyActiveListCard: some View {
        switch resolvedActiveView {
        case .watchLater:
            ContentUnavailableView {
                Label("Your Watch Later Queue is Empty", systemImage: "bookmark")
            } description: {
                Text(
                    store.isSyncSignedIn
                        ? "Bookmark movies and series from Discover or any title page to queue them up for later."
                        : "Bookmark movies and series from Discover or sign in to Cloud Sync in Settings."
                )
            } actions: {
                VStack(spacing: 10) {
                    Button {
                        router.openTab(.discover)
                    } label: {
                        Text("Open Discover")
                            .frame(maxWidth: .infinity)
                    }
                    .lumenfinButton(.primary)

                    if !store.isSyncSignedIn {
                        Button {
                            router.openSettings()
                        } label: {
                            Text("Cloud Sync Settings")
                                .frame(maxWidth: .infinity)
                        }
                        .lumenfinButton(.secondary)
                    }
                }
                .frame(maxWidth: 240)
                .padding(.top, 4)
            }

        case .following:
            ContentUnavailableView {
                Label("Not Following Any Series Yet", systemImage: "calendar")
            } description: {
                Text("Follow TV series to track upcoming episodes on your Calendar. Series you start watching from Watch Later move here automatically.")
            } actions: {
                VStack(spacing: 10) {
                    Button {
                        router.openDiscover(kind: "series")
                    } label: {
                        Text("Discover Series")
                            .frame(maxWidth: .infinity)
                    }
                    .lumenfinButton(.primary)

                    Button {
                        router.openTab(.calendar)
                    } label: {
                        Text("Open Calendar")
                            .frame(maxWidth: .infinity)
                    }
                    .lumenfinButton(.secondary)
                }
                .frame(maxWidth: 240)
                .padding(.top, 4)
            }

        case .favorites:
            ContentUnavailableView {
                Label("No Favorites Yet", systemImage: "heart")
            } description: {
                Text("Save titles you love to Favorites from any title page using the Save to List button.")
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

        case .rated:
            ContentUnavailableView(L10n.tr(.libraryRated), systemImage: "star", description: Text(L10n.tr(.noRatings)))
        case .watched:
            ContentUnavailableView {
                Label("No Watched Titles Yet", systemImage: "checkmark")
            } description: {
                Text("Movies and series you finish watching or mark as watched will appear here.")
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

        case .custom:
            ContentUnavailableView {
                Label("\"\(activeListTitle)\" is Empty", systemImage: "text.badge.plus")
            } description: {
                Text("Open any movie or series and use Save to List to add titles here.")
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

        case .localFiles:
            ContentUnavailableView {
                Label("No Local Files Added", systemImage: "folder")
            } description: {
                Text("Local video files imported on this device appear here.")
            }
        }
    }

    private var emptyFilteredLibraryCard: some View {
        let currentSort = effectiveSort
        let title: String
        let message: String
        let icon: String
        if resolvedActiveView == .watched {
            title = "No \(MediaKindFormatter.label(for: effectiveKindFilter)) Titles"
            message = "No watched titles match the active type filter."
            icon = "checkmark"
        } else if currentSort == .watched {
            title = "No Watched Titles"
            message = "None of the titles in \(activeListTitle) are marked as watched."
            icon = "checkmark.circle"
        } else if currentSort == .notWatched {
            title = "No Unwatched Titles"
            message = "All titles in \(activeListTitle) are already marked as watched."
            icon = "eye.slash"
        } else {
            title = "No \(MediaKindFormatter.label(for: effectiveKindFilter)) Titles"
            message = "No titles in \(activeListTitle) match the active type filter."
            icon = "line.3.horizontal.decrease.circle"
        }

        return ContentUnavailableView {
            Label(title, systemImage: icon)
        } description: {
            Text(message)
        } actions: {
            Button("Show All") {
                selectedKindFilter = "all"
                if currentSort.isWatchFilter {
                    selectedSort = .lastAdded
                }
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
}

private struct ListEditorSheet: View {
    @Environment(\.dismiss) private var dismiss

    let title: String
    let confirmLabel: String
    let onSubmit: (String) throws -> Void

    @State private var name: String
    @State private var errorMessage: String?
    @FocusState private var isFocused: Bool

    init(
        title: String,
        confirmLabel: String,
        initialName: String,
        onSubmit: @escaping (String) throws -> Void
    ) {
        self.title = title
        self.confirmLabel = confirmLabel
        self.onSubmit = onSubmit
        self._name = State(initialValue: initialName)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("List name", text: $name)
                        .focused($isFocused)
                        .submitLabel(.done)
                        .onSubmit(submit)
                        .accessibilityLabel("List name")
                } footer: {
                    if let errorMessage {
                        Text(errorMessage)
                            .foregroundStyle(LumenfinTheme.danger)
                    } else {
                        Text("Up to \(WatchlistConstants.customListNameMaxChars) characters.")
                    }
                }
            }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        dismiss()
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(confirmLabel) {
                        submit()
                    }
                    .fontWeight(.semibold)
                }
            }
            .onAppear {
                isFocused = true
            }
        }
        .presentationDetents([.height(240), .medium])
    }

    private func submit() {
        do {
            try onSubmit(name)
            errorMessage = nil
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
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
