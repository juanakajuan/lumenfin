import SwiftUI
import UIKit

public struct DiscoverView: View {
    private struct QueryKey: Hashable, Sendable {
        let catalogId: String
        let genre: String?
        let reloadToken: Int
    }

    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router

    @State private var selectedType: String = ""
    @State private var selectedCatalogId: String = ""
    @State private var selectedGenre: String?
    @State private var reloadToken: Int = 0

    private static let scrollTopAnchorId = "discover-scroll-top"

    @State private var items: [MediaMeta] = []
    @State private var skip: Int = 0
    @State private var canLoadMore: Bool = false
    @State private var isLoadingInitial: Bool = false
    @State private var isLoadingMore: Bool = false
    @State private var errorMessage: String?
    @State private var loadMoreError: String?
    @State private var requestGeneration: Int = 0
    @State private var loadMoreTask: Task<Void, Never>?
    @State private var loadState = CatalogQueryLoadState<QueryKey>()

    public init() {}

    private var availableTypes: [String] {
        store.discoverTypes
    }

    private var activeType: String? {
        if !selectedType.isEmpty, availableTypes.contains(selectedType) {
            return selectedType
        }
        return availableTypes.first
    }

    private var availableCatalogs: [DiscoverCatalogOption] {
        guard let activeType else { return [] }
        return store.discoverCatalogs(for: activeType)
    }

    private var activeCatalog: DiscoverCatalogOption? {
        if !selectedCatalogId.isEmpty,
           let match = availableCatalogs.first(where: { $0.id == selectedCatalogId })
        {
            return match
        }
        return availableCatalogs.first
    }

    private var availableGenres: [String] {
        activeCatalog?.catalog.genres ?? []
    }

    private var isGenreRequired: Bool {
        activeCatalog?.catalog.required.contains {
            $0.caseInsensitiveCompare("genre") == .orderedSame
        } ?? false
    }

    private var effectiveGenre: String? {
        if let selectedGenre, availableGenres.contains(selectedGenre) {
            return selectedGenre
        }
        if isGenreRequired {
            return availableGenres.first
        }
        return nil
    }

    private var queryKey: QueryKey {
        QueryKey(
            catalogId: activeCatalog?.id ?? "",
            genre: effectiveGenre,
            reloadToken: reloadToken
        )
    }

    public var body: some View {
        NavigationStack {
            ZStack {
                LumenfinTheme.pageBackgroundGradient
                    .ignoresSafeArea()

                VStack(spacing: 0) {
                    discoverHeader

                    ScrollViewReader { scrollProxy in
                        ScrollView(.vertical, showsIndicators: false) {
                            VStack(spacing: 0) {
                                Color.clear
                                    .frame(height: 0)
                                    .id(Self.scrollTopAnchorId)

                                VStack(alignment: .leading, spacing: 18) {
                                    if let errorMessage {
                                        DiscoverErrorBanner(message: errorMessage) {
                                            reloadToken += 1
                                        }
                                    }

                                    if activeCatalog == nil {
                                        if store.isLoadingBoard {
                                            DiscoverSkeletonGrid()
                                        } else {
                                            DiscoverEmptyCard(
                                                icon: "safari.fill",
                                                title: "No Catalogs Available",
                                                subtitle: "Install a catalog add-on or refresh to browse movies and series.",
                                                actionTitle: "Refresh Catalogs"
                                            ) {
                                                Task {
                                                    await store.bootstrap()
                                                    reloadToken += 1
                                                }
                                            }
                                        }
                                    } else if isLoadingInitial && items.isEmpty {
                                        DiscoverSkeletonGrid()
                                    } else if items.isEmpty && errorMessage == nil {
                                        DiscoverEmptyCard(
                                            icon: "film.stack",
                                            title: "Nothing in This Catalog",
                                            subtitle: emptyCatalogSubtitle,
                                            actionTitle: effectiveGenre != nil && !isGenreRequired ? "Show All Genres" : L10n.tr(.downloadsRetry)
                                        ) {
                                            if effectiveGenre != nil && !isGenreRequired {
                                                selectedGenre = nil
                                            } else {
                                                reloadToken += 1
                                            }
                                        }
                                    } else {
                                        DiscoverPosterGrid(
                                            items: items,
                                            canLoadMore: canLoadMore,
                                            isLoadingMore: isLoadingMore,
                                            loadMoreError: loadMoreError,
                                            onItemAppear: { meta in
                                                triggerPaginationIfNeeded(for: meta)
                                            },
                                            onLoadMore: {
                                                startLoadMore()
                                            }
                                        )
                                    }
                                }
                                .padding(.horizontal, 16)
                                .padding(.top, 10)
                                .padding(.bottom, 20)
                            }
                        }
                        .refreshable {
                            if let catalog = activeCatalog {
                                await loadInitialPage(
                                    for: catalog,
                                    genre: effectiveGenre,
                                    queryKey: queryKey,
                                    showSkeleton: false
                                )
                            } else {
                                await store.refreshBoard()
                            }
                        }
                        .task(id: queryKey) {
                            guard let catalog = activeCatalog else {
                                loadMoreTask?.cancel()
                                loadState.reset()
                                items = []
                                skip = 0
                                canLoadMore = false
                                errorMessage = nil
                                loadMoreError = nil
                                isLoadingInitial = false
                                return
                            }
                            guard case .load(let resetScrollToTop) = loadState.action(for: queryKey) else {
                                return
                            }
                            if resetScrollToTop {
                                scrollProxy.scrollTo(Self.scrollTopAnchorId, anchor: .top)
                            }
                            await loadInitialPage(
                                for: catalog,
                                genre: effectiveGenre,
                                queryKey: queryKey,
                                showSkeleton: true
                            )
                        }
                    }
                }
            }
            .navigationTitle(L10n.tr(.navDiscover))
            .navigationDestination(for: MediaMeta.self) { meta in
                DetailView(meta: meta)
            }
            .onChange(of: store.addons, initial: true) { _, _ in
                reconcileSelections()
                consumePendingNavigation()
            }
            .onAppear {
                consumePendingNavigation()
            }
            .onChange(of: router.pendingDiscoverKind) { _, _ in
                consumePendingNavigation()
            }
            .onChange(of: router.pendingDiscoverGenre) { _, _ in
                consumePendingNavigation()
            }
            .onDisappear {
                loadMoreTask?.cancel()
                loadMoreTask = nil
                isLoadingMore = false
            }
        }
    }

    private var emptyCatalogSubtitle: String {
        if let genre = effectiveGenre {
            return "No titles matched \(genre). Try another genre or switch catalogs."
        }
        return "This catalog did not return any titles. Try switching catalogs or pulling to refresh."
    }

    private var discoverHeader: some View {
        VStack(alignment: .leading, spacing: 14) {
            if !availableTypes.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        typeFilterMenu

                        if !availableCatalogs.isEmpty {
                            catalogFilterMenu
                        }

                        if !availableGenres.isEmpty {
                            genreFilterMenu
                        }
                    }
                    .padding(.vertical, 1)
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 10)
    }

    private var typeFilterMenu: some View {
        Menu {
            ForEach(availableTypes, id: \.self) { kind in
                Button {
                    guard activeType != kind else { return }
                    selectedType = kind
                    selectedCatalogId = store.discoverCatalogs(for: kind).first?.id ?? ""
                    selectedGenre = nil
                } label: {
                    if kind == activeType {
                        Label(DiscoverFormatting.typeLabel(for: kind), systemImage: "checkmark")
                    } else {
                        Text(DiscoverFormatting.typeLabel(for: kind))
                    }
                }
            }
        } label: {
            Label(activeType.map(DiscoverFormatting.typeLabel(for:)) ?? "Type",
                  systemImage: activeType?.lowercased() == "series" ? "tv" : "film")
        }
        .lumenfinButton(.secondary, size: .small)
    }

    private var catalogFilterMenu: some View {
        Menu {
            ForEach(availableCatalogs) { option in
                Button {
                    guard activeCatalog?.id != option.id else { return }
                    selectedCatalogId = option.id
                    selectedGenre = nil
                } label: {
                    if option.id == activeCatalog?.id {
                        Label(option.displayTitle, systemImage: "checkmark")
                    } else {
                        Text(option.displayTitle)
                    }
                }
            }
        } label: {
            Label(activeCatalog?.displayTitle ?? "Catalog", systemImage: "square.stack.3d.up.fill")
        }
        .lumenfinButton(.secondary, size: .small)
    }

    private var genreFilterMenu: some View {
        Menu {
            if !isGenreRequired {
                Button {
                    selectedGenre = nil
                } label: {
                    if effectiveGenre == nil {
                        Label("All Genres", systemImage: "checkmark")
                    } else {
                        Text("All Genres")
                    }
                }
            }

            ForEach(availableGenres, id: \.self) { genre in
                Button {
                    selectedGenre = genre
                } label: {
                    if effectiveGenre == genre {
                        Label(genre, systemImage: "checkmark")
                    } else {
                        Text(genre)
                    }
                }
            }
        } label: {
            Label(effectiveGenre ?? "All Genres", systemImage: "line.3.horizontal.decrease")
        }
        .lumenfinButton(effectiveGenre != nil ? .primary : .secondary, size: .small)
    }

    private func reconcileSelections() {
        let types = store.discoverTypes
        guard !types.isEmpty else {
            selectedType = ""
            selectedCatalogId = ""
            selectedGenre = nil
            return
        }

        if selectedType.isEmpty || !types.contains(selectedType) {
            selectedType = types[0]
        }

        let catalogs = store.discoverCatalogs(for: selectedType)
        if selectedCatalogId.isEmpty || !catalogs.contains(where: { $0.id == selectedCatalogId }) {
            selectedCatalogId = catalogs.first?.id ?? ""
            selectedGenre = nil
        }

        if let active = catalogs.first(where: { $0.id == selectedCatalogId }),
           let genre = selectedGenre,
           !active.catalog.genres.contains(genre)
        {
            selectedGenre = nil
        }
    }

    private func consumePendingNavigation() {
        let pendingKind = router.pendingDiscoverKind?.trimmingCharacters(in: .whitespacesAndNewlines)
        let pendingGenre = router.pendingDiscoverGenre?.trimmingCharacters(in: .whitespacesAndNewlines)
        guard (pendingKind != nil && !(pendingKind?.isEmpty ?? true))
            || (pendingGenre != nil && !(pendingGenre?.isEmpty ?? true))
        else {
            return
        }

        let types = store.discoverTypes
        guard !types.isEmpty else { return }

        if let pendingKind, !pendingKind.isEmpty {
            if let matchedType = types.first(where: { $0.caseInsensitiveCompare(pendingKind) == .orderedSame }) {
                selectedType = matchedType
            }
        }

        let resolvedType = activeType ?? types[0]
        let catalogs = store.discoverCatalogs(for: resolvedType)

        if let pendingGenre, !pendingGenre.isEmpty {
            if let matchingCatalog = catalogs.first(where: { option in
                option.catalog.genres.contains { $0.caseInsensitiveCompare(pendingGenre) == .orderedSame }
            }) {
                selectedCatalogId = matchingCatalog.id
                selectedGenre = matchingCatalog.catalog.genres.first {
                    $0.caseInsensitiveCompare(pendingGenre) == .orderedSame
                }
            } else {
                selectedCatalogId = catalogs.first?.id ?? ""
                selectedGenre = nil
            }
        } else {
            selectedCatalogId = catalogs.first?.id ?? ""
            selectedGenre = nil
        }

        router.pendingDiscoverKind = nil
        router.pendingDiscoverGenre = nil
    }

    private func loadInitialPage(
        for option: DiscoverCatalogOption,
        genre: String?,
        queryKey: QueryKey,
        showSkeleton: Bool
    ) async {
        loadMoreTask?.cancel()
        loadMoreTask = nil
        requestGeneration += 1
        let generation = requestGeneration

        loadState.beginLoad(for: queryKey, clearsExistingItems: showSkeleton)
        if showSkeleton {
            items = []
        }
        isLoadingInitial = true
        isLoadingMore = false
        errorMessage = nil
        loadMoreError = nil

        do {
            let page = try await store.fetchDiscoverCatalog(
                option: option,
                genre: genre,
                skip: 0
            )
            guard !Task.isCancelled, generation == requestGeneration else { return }

            let unique = DiscoverPagination.deduplicated(page)
            items = unique
            skip = page.count
            canLoadMore = DiscoverPagination.shouldOfferNextPage(
                catalog: option.catalog,
                rawPageCount: page.count,
                addedCount: unique.count
            )
            loadState.markLoaded(queryKey)
        } catch is CancellationError {
            if generation == requestGeneration {
                isLoadingInitial = false
            }
            return
        } catch {
            guard generation == requestGeneration else { return }
            errorMessage = error.localizedDescription
            canLoadMore = false
        }

        if generation == requestGeneration {
            isLoadingInitial = false
        }
    }

    private func triggerPaginationIfNeeded(for meta: MediaMeta) {
        guard canLoadMore, !isLoadingInitial, !isLoadingMore, loadMoreError == nil else { return }
        if items.suffix(6).contains(where: { $0.id == meta.id }) {
            startLoadMore()
        }
    }

    private func startLoadMore() {
        guard canLoadMore, !isLoadingInitial, !isLoadingMore, let option = activeCatalog else { return }
        let genre = effectiveGenre
        let nextSkip = skip
        let generation = requestGeneration

        isLoadingMore = true
        loadMoreError = nil

        loadMoreTask?.cancel()
        loadMoreTask = Task {
            do {
                let page = try await store.fetchDiscoverCatalog(
                    option: option,
                    genre: genre,
                    skip: nextSkip
                )
                guard !Task.isCancelled, generation == requestGeneration else { return }

                let merged = DiscoverPagination.appendUnique(page, to: items)
                items = merged.items
                skip = nextSkip + page.count
                canLoadMore = DiscoverPagination.shouldOfferNextPage(
                    catalog: option.catalog,
                    rawPageCount: page.count,
                    addedCount: merged.addedCount
                )
            } catch is CancellationError {
                if generation == requestGeneration {
                    isLoadingMore = false
                }
                return
            } catch {
                guard generation == requestGeneration else { return }
                loadMoreError = error.localizedDescription
            }

            if generation == requestGeneration {
                isLoadingMore = false
            }
        }
    }
}

public struct CatalogGridView: View {
    private struct QueryKey: Hashable, Sendable {
        let genre: String?
        let reloadToken: Int
    }

    private static let scrollTopAnchorId = "catalog-grid-scroll-top"

    @Environment(AppStore.self) private var store

    public let option: DiscoverCatalogOption

    @State private var selectedGenre: String?
    @State private var reloadToken: Int = 0
    @State private var loadState: CatalogQueryLoadState<QueryKey>

    @State private var items: [MediaMeta]
    @State private var skip: Int
    @State private var canLoadMore: Bool
    @State private var isLoadingInitial: Bool
    @State private var isLoadingMore: Bool = false
    @State private var errorMessage: String?
    @State private var loadMoreError: String?
    @State private var requestGeneration: Int = 0
    @State private var loadMoreTask: Task<Void, Never>?

    public init(option: DiscoverCatalogOption, initialItems: [MediaMeta] = []) {
        self.option = option
        let seeded = DiscoverPagination.deduplicated(initialItems)
        let genreRequired = option.catalog.required.contains {
            $0.caseInsensitiveCompare("genre") == .orderedSame
        }
        let hasInitialSeed = !genreRequired && !seeded.isEmpty
        self._loadState = State(
            initialValue: CatalogQueryLoadState(
                seededKey: hasInitialSeed ? QueryKey(genre: nil, reloadToken: 0) : nil
            )
        )
        self._items = State(initialValue: hasInitialSeed ? seeded : [])
        self._skip = State(initialValue: hasInitialSeed ? initialItems.count : 0)
        self._canLoadMore = State(
            initialValue: hasInitialSeed
                && DiscoverPagination.shouldOfferNextPage(
                    catalog: option.catalog,
                    rawPageCount: initialItems.count,
                    addedCount: seeded.count
                )
        )
        self._isLoadingInitial = State(initialValue: !hasInitialSeed)
    }

    private var genres: [String] {
        option.catalog.genres
    }

    private var isGenreRequired: Bool {
        option.catalog.required.contains {
            $0.caseInsensitiveCompare("genre") == .orderedSame
        }
    }

    private var effectiveGenre: String? {
        if let selectedGenre, genres.contains(selectedGenre) {
            return selectedGenre
        }
        if isGenreRequired {
            return genres.first
        }
        return nil
    }

    private var queryKey: QueryKey {
        QueryKey(genre: effectiveGenre, reloadToken: reloadToken)
    }

    public var body: some View {
        ZStack {
            LumenfinTheme.pageBackgroundGradient
                .ignoresSafeArea()

            VStack(spacing: 0) {
                if !genres.isEmpty {
                    genreFilterRow
                }

                ScrollViewReader { scrollProxy in
                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(spacing: 0) {
                            Color.clear
                                .frame(height: 0)
                                .id(Self.scrollTopAnchorId)

                            VStack(alignment: .leading, spacing: 18) {
                                if let errorMessage {
                                    DiscoverErrorBanner(message: errorMessage) {
                                        reloadToken += 1
                                    }
                                }

                                if isLoadingInitial && items.isEmpty {
                                    DiscoverSkeletonGrid()
                                } else if items.isEmpty && errorMessage == nil {
                                    DiscoverEmptyCard(
                                        icon: "film.stack",
                                        title: "No Titles Found",
                                        subtitle: effectiveGenre != nil
                                            ? "No titles matched \(effectiveGenre ?? ""). Try another genre."
                                            : "This catalog returned no titles right now.",
                                        actionTitle: effectiveGenre != nil && !isGenreRequired ? "Show All" : L10n.tr(.downloadsRetry)
                                    ) {
                                        if effectiveGenre != nil && !isGenreRequired {
                                            selectedGenre = nil
                                        } else {
                                            reloadToken += 1
                                        }
                                    }
                                } else {
                                    DiscoverPosterGrid(
                                        items: items,
                                        canLoadMore: canLoadMore,
                                        isLoadingMore: isLoadingMore,
                                        loadMoreError: loadMoreError,
                                        onItemAppear: { meta in
                                            triggerPaginationIfNeeded(for: meta)
                                        },
                                        onLoadMore: {
                                            startLoadMore()
                                        }
                                    )
                                }
                            }
                            .padding(.horizontal, 16)
                            .padding(.top, 12)
                            .padding(.bottom, 20)
                        }
                    }
                    .refreshable {
                        await loadInitialPage(genre: effectiveGenre, queryKey: queryKey, showSkeleton: false)
                    }
                    .task(id: queryKey) {
                        guard case .load(let resetScrollToTop) = loadState.action(for: queryKey) else {
                            return
                        }
                        if resetScrollToTop {
                            scrollProxy.scrollTo(Self.scrollTopAnchorId, anchor: .top)
                        }
                        await loadInitialPage(genre: effectiveGenre, queryKey: queryKey, showSkeleton: true)
                    }
                }
            }
        }
        .navigationTitle(option.displayTitle)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .toolbarColorScheme(LumenfinTheme.preferredColorScheme, for: .navigationBar)
        .onDisappear {
            loadMoreTask?.cancel()
            loadMoreTask = nil
            isLoadingMore = false
        }
    }

    private var genreFilterRow: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                if !isGenreRequired {
                    genreChip(title: L10n.tr(.downloadsAll), isSelected: effectiveGenre == nil) {
                        selectedGenre = nil
                    }
                }

                ForEach(genres, id: \.self) { genre in
                    genreChip(title: genre, isSelected: effectiveGenre == genre) {
                        selectedGenre = genre
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
        }
    }

    private func genreChip(title: String, isSelected: Bool, action: @escaping () -> Void) -> some View {
        Button(title, action: action)
            .lumenfinButton(isSelected ? .primary : .secondary, size: .small)
            .accessibilityAddTraits(isSelected ? .isSelected : [])
    }

    private func loadInitialPage(genre: String?, queryKey: QueryKey, showSkeleton: Bool) async {
        loadMoreTask?.cancel()
        loadMoreTask = nil
        requestGeneration += 1
        let generation = requestGeneration

        loadState.beginLoad(for: queryKey, clearsExistingItems: showSkeleton)
        if showSkeleton {
            items = []
        }
        isLoadingInitial = true
        isLoadingMore = false
        errorMessage = nil
        loadMoreError = nil

        do {
            let page = try await store.fetchDiscoverCatalog(
                option: option,
                genre: genre,
                skip: 0
            )
            guard !Task.isCancelled, generation == requestGeneration else { return }

            let unique = DiscoverPagination.deduplicated(page)
            items = unique
            skip = page.count
            canLoadMore = DiscoverPagination.shouldOfferNextPage(
                catalog: option.catalog,
                rawPageCount: page.count,
                addedCount: unique.count
            )
            loadState.markLoaded(queryKey)
        } catch is CancellationError {
            if generation == requestGeneration {
                isLoadingInitial = false
            }
            return
        } catch {
            guard generation == requestGeneration else { return }
            errorMessage = error.localizedDescription
            canLoadMore = false
        }

        if generation == requestGeneration {
            isLoadingInitial = false
        }
    }

    private func triggerPaginationIfNeeded(for meta: MediaMeta) {
        guard canLoadMore, !isLoadingInitial, !isLoadingMore, loadMoreError == nil else { return }
        if items.suffix(6).contains(where: { $0.id == meta.id }) {
            startLoadMore()
        }
    }

    private func startLoadMore() {
        guard canLoadMore, !isLoadingInitial, !isLoadingMore else { return }
        let genre = effectiveGenre
        let nextSkip = skip
        let generation = requestGeneration

        isLoadingMore = true
        loadMoreError = nil

        loadMoreTask?.cancel()
        loadMoreTask = Task {
            do {
                let page = try await store.fetchDiscoverCatalog(
                    option: option,
                    genre: genre,
                    skip: nextSkip
                )
                guard !Task.isCancelled, generation == requestGeneration else { return }

                let merged = DiscoverPagination.appendUnique(page, to: items)
                items = merged.items
                skip = nextSkip + page.count
                canLoadMore = DiscoverPagination.shouldOfferNextPage(
                    catalog: option.catalog,
                    rawPageCount: page.count,
                    addedCount: merged.addedCount
                )
            } catch is CancellationError {
                if generation == requestGeneration {
                    isLoadingMore = false
                }
                return
            } catch {
                guard generation == requestGeneration else { return }
                loadMoreError = error.localizedDescription
            }

            if generation == requestGeneration {
                isLoadingMore = false
            }
        }
    }
}

private enum DiscoverFormatting {
    static func typeLabel(for kind: String) -> String {
        switch kind.lowercased() {
        case "tv":
            return "TV"
        case "movie":
            return "Movie"
        case "series":
            return "Series"
        case "channel":
            return "Channel"
        default:
            return kind.capitalized
        }
    }
}

private enum DiscoverPagination {
    private static let fullPageHeuristicCount = 20

    static func deduplicated(_ metas: [MediaMeta]) -> [MediaMeta] {
        var seen = Set<String>()
        var result: [MediaMeta] = []
        result.reserveCapacity(metas.count)
        for meta in metas where seen.insert(meta.id).inserted {
            result.append(meta)
        }
        return result
    }

    static func appendUnique(_ page: [MediaMeta], to existing: [MediaMeta]) -> (items: [MediaMeta], addedCount: Int) {
        var seen = Set(existing.map(\.id))
        var merged = existing
        var addedCount = 0
        for meta in page where seen.insert(meta.id).inserted {
            merged.append(meta)
            addedCount += 1
        }
        return (merged, addedCount)
    }

    static func shouldOfferNextPage(
        catalog: AddonCatalog,
        rawPageCount: Int,
        addedCount: Int
    ) -> Bool {
        guard rawPageCount > 0, addedCount > 0 else { return false }
        return catalog.paginate || rawPageCount >= fullPageHeuristicCount
    }
}

private struct DiscoverPosterGrid: View {
    @Environment(AppStore.self) private var store

    let items: [MediaMeta]
    let canLoadMore: Bool
    let isLoadingMore: Bool
    let loadMoreError: String?
    let onItemAppear: (MediaMeta) -> Void
    let onLoadMore: () -> Void

    private let columns: [GridItem] = [
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12)
    ]

    var body: some View {
        VStack(spacing: 18) {
            LazyVGrid(columns: columns, alignment: .leading, spacing: 18) {
                ForEach(items) { meta in
                    let inWatchLater = store.isInWatchLater(meta)
                    let isFollowing = store.isFollowing(meta)
                    let inFavorites = store.isInFavorites(meta)
                    let isWatched = store.isMediaWatched(meta)

                    ZStack(alignment: .topTrailing) {
                        NavigationLink(value: meta) {
                            PosterCard(meta: meta, showWatchedBadge: isWatched)
                        }
                        .buttonStyle(.plain)

                        Button {
                            UIImpactFeedbackGenerator(style: .light).impactOccurred()
                            store.toggleWatchLater(meta)
                        } label: {
                            Image(systemName: inWatchLater ? "bookmark.fill" : "bookmark")
                                .font(.system(size: 11, weight: .bold))
                                .foregroundStyle(inWatchLater ? LumenfinTheme.action : Color.white)
                                .frame(width: 26, height: 26)
                                .background(
                                    Circle()
                                        .fill(Color.black.opacity(0.62))
                                )
                        }
                        .buttonStyle(.plain)
                        .padding(6)
                        .accessibilityLabel(
                            inWatchLater
                                ? "Remove \(meta.name) from Watch Later"
                                : "Add \(meta.name) to Watch Later"
                        )
                    }
                    .contextMenu {
                        Button {
                            store.toggleWatchLater(meta)
                        } label: {
                            Label(
                                inWatchLater ? "Remove from Watch Later" : "Add to Watch Later",
                                systemImage: inWatchLater ? "bookmark.slash" : "bookmark.fill"
                            )
                        }

                        if meta.isCalendarSeries {
                            Button {
                                store.toggleFollowing(meta)
                            } label: {
                                Label(
                                    isFollowing ? "Unfollow" : "Follow",
                                    systemImage: isFollowing ? "calendar.badge.minus" : "calendar.badge.plus"
                                )
                            }
                        }

                        Button {
                            store.toggleFavorites(meta)
                        } label: {
                            Label(
                                inFavorites ? "Remove from Favorites" : "Add to Favorites",
                                systemImage: inFavorites ? "heart.slash" : "heart"
                            )
                        }

                        Button {
                            if meta.isSeries {
                                store.markSeriesWatched(meta: meta, watched: !isWatched)
                            } else {
                                store.markWatched(meta: meta, episode: nil, watched: !isWatched)
                            }
                        } label: {
                            Label(
                                isWatched ? "Mark Unwatched" : "Mark Watched",
                                systemImage: isWatched ? "eye.slash" : "checkmark.circle"
                            )
                        }
                    }
                    .onAppear {
                        onItemAppear(meta)
                    }
                }
            }

            if let loadMoreError {
                DiscoverErrorBanner(message: loadMoreError, actionTitle: L10n.tr(.downloadsRetry)) {
                    onLoadMore()
                }
            } else if isLoadingMore {
                HStack(spacing: 10) {
                    ProgressView()
                        .controlSize(.small)
                        .tint(LumenfinTheme.accent)
                    Text("Loading more...")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 12)
            } else if canLoadMore {
                Button {
                    onLoadMore()
                } label: {
                    Label("Load More", systemImage: "arrow.down.circle.fill")
                }
                .lumenfinButton(.secondary)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 6)
            }
        }
    }
}

private struct DiscoverSkeletonGrid: View {
    private let columns: [GridItem] = [
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12)
    ]

    var body: some View {
        LazyVGrid(columns: columns, alignment: .leading, spacing: 18) {
            ForEach(0..<9, id: \.self) { _ in
                VStack(alignment: .leading, spacing: 7) {
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(LumenfinTheme.surface)
                        .aspectRatio(2.0 / 3.0, contentMode: .fit)

                    RoundedRectangle(cornerRadius: 4, style: .continuous)
                        .fill(LumenfinTheme.surface)
                        .frame(height: 12)
                        .padding(.trailing, 14)

                    RoundedRectangle(cornerRadius: 4, style: .continuous)
                        .fill(LumenfinTheme.surface)
                        .frame(width: 58, height: 10)
                }
            }
        }
        .opacity(0.75)
        .accessibilityHidden(true)
    }
}

private struct DiscoverErrorBanner: View {
    let message: String
    var actionTitle: String? = nil
    let onRetry: () -> Void

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(LumenfinTheme.warning)

            Text(message)
                .font(.system(size: 12.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .lineLimit(2)

            Spacer(minLength: 8)

            Button(actionTitle ?? L10n.tr(.downloadsRetry), action: onRetry)
                .lumenfinButton(.secondary, size: .small)
        }
        .padding(14)
        .groupedCard(cornerRadius: 14)
    }
}

private struct DiscoverEmptyCard: View {
    let icon: String
    let title: String
    let subtitle: String
    let actionTitle: String
    let onAction: () -> Void

    var body: some View {
        ContentUnavailableView {
            Label(title, systemImage: icon)
        } description: {
            Text(subtitle)
        } actions: {
            Button(actionTitle, action: onAction)
                .lumenfinButton(.primary)
        }
    }
}
