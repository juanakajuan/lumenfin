import SwiftUI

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

    @State private var items: [MediaMeta] = []
    @State private var skip: Int = 0
    @State private var canLoadMore: Bool = false
    @State private var isLoadingInitial: Bool = false
    @State private var isLoadingMore: Bool = false
    @State private var errorMessage: String?
    @State private var loadMoreError: String?
    @State private var requestGeneration: Int = 0
    @State private var loadMoreTask: Task<Void, Never>?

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

                    ScrollView(.vertical, showsIndicators: false) {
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
                                        subtitle: "Install a Stremio catalog add-on or refresh to browse movies and series.",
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
                                    actionTitle: effectiveGenre != nil && !isGenreRequired ? "Show All Genres" : "Retry"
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
                        .padding(.bottom, 104)
                    }
                    .refreshable {
                        if let catalog = activeCatalog {
                            await loadInitialPage(for: catalog, genre: effectiveGenre, showSkeleton: false)
                        } else {
                            await store.refreshBoard()
                        }
                    }
                }
            }
            .toolbar(.hidden, for: .navigationBar)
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
            .task(id: queryKey) {
                guard let catalog = activeCatalog else {
                    loadMoreTask?.cancel()
                    items = []
                    skip = 0
                    canLoadMore = false
                    errorMessage = nil
                    loadMoreError = nil
                    isLoadingInitial = false
                    return
                }
                await loadInitialPage(for: catalog, genre: effectiveGenre, showSkeleton: true)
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
            HStack(alignment: .center) {
                Text("Discover")
                    .font(.system(size: 28, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer(minLength: 0)

                if let catalog = activeCatalog, !items.isEmpty {
                    Text("\(items.count)\(canLoadMore ? "+" : "")")
                        .font(.system(size: 11.5, weight: .semibold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(
                            Capsule(style: .continuous)
                                .fill(LumenfinTheme.surface)
                                .overlay(
                                    Capsule(style: .continuous)
                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                )
                        )
                        .accessibilityLabel("\(items.count) titles in \(catalog.displayTitle)")
                }
            }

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
            DiscoverFilterPill(
                icon: activeType?.lowercased() == "series" ? "tv" : "film",
                title: activeType.map(DiscoverFormatting.typeLabel(for:)) ?? "Type",
                isHighlighted: true
            )
        }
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
            DiscoverFilterPill(
                icon: "square.stack.3d.up.fill",
                title: activeCatalog?.displayTitle ?? "Catalog",
                isHighlighted: false
            )
        }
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
            DiscoverFilterPill(
                icon: "line.3.horizontal.decrease",
                title: effectiveGenre ?? "All Genres",
                isHighlighted: effectiveGenre != nil
            )
        }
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
        showSkeleton: Bool
    ) async {
        loadMoreTask?.cancel()
        loadMoreTask = nil
        requestGeneration += 1
        let generation = requestGeneration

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
        guard let index = items.firstIndex(where: { $0.id == meta.id }) else { return }
        let thresholdIndex = max(items.count - 6, 0)
        if index >= thresholdIndex {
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

    @Environment(AppStore.self) private var store

    public let option: DiscoverCatalogOption
    private let initialItems: [MediaMeta]

    @State private var selectedGenre: String?
    @State private var reloadToken: Int = 0
    @State private var hasConsumedInitialSeed: Bool = false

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
        self.initialItems = genreRequired ? [] : seeded
        self._items = State(initialValue: genreRequired ? [] : seeded)
        self._skip = State(initialValue: genreRequired ? 0 : initialItems.count)
        self._canLoadMore = State(
            initialValue: !genreRequired && !seeded.isEmpty
                && DiscoverPagination.shouldOfferNextPage(
                    catalog: option.catalog,
                    rawPageCount: initialItems.count,
                    addedCount: seeded.count
                )
        )
        self._isLoadingInitial = State(initialValue: genreRequired || seeded.isEmpty)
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

                ScrollView(.vertical, showsIndicators: false) {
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
                                actionTitle: effectiveGenre != nil && !isGenreRequired ? "Show All" : "Retry"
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
                    .padding(.bottom, 104)
                }
                .refreshable {
                    await loadInitialPage(genre: effectiveGenre, showSkeleton: false)
                }
            }
        }
        .navigationTitle(option.displayTitle)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .toolbarColorScheme(.dark, for: .navigationBar)
        .task(id: queryKey) {
            if !hasConsumedInitialSeed {
                hasConsumedInitialSeed = true
                if effectiveGenre == nil && !initialItems.isEmpty {
                    isLoadingInitial = false
                    return
                }
            }
            await loadInitialPage(genre: effectiveGenre, showSkeleton: true)
        }
        .onDisappear {
            loadMoreTask?.cancel()
        }
    }

    private var genreFilterRow: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                if !isGenreRequired {
                    genreChip(title: "All", isSelected: effectiveGenre == nil) {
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
        Button {
            withAnimation(.snappy(duration: 0.18)) {
                action()
            }
        } label: {
            Text(title)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgSecondary)
                .padding(.horizontal, 14)
                .padding(.vertical, 7)
                .background(
                    Capsule(style: .continuous)
                        .fill(isSelected ? LumenfinTheme.accent : LumenfinTheme.surface)
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(
                                    isSelected ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                    lineWidth: 1
                                )
                        )
                )
        }
        .buttonStyle(.plain)
    }

    private func loadInitialPage(genre: String?, showSkeleton: Bool) async {
        loadMoreTask?.cancel()
        loadMoreTask = nil
        requestGeneration += 1
        let generation = requestGeneration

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
        guard let index = items.firstIndex(where: { $0.id == meta.id }) else { return }
        let thresholdIndex = max(items.count - 6, 0)
        if index >= thresholdIndex {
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

// MARK: - Shared Discover Components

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

private struct DiscoverFilterPill: View {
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
                    let inLibrary = store.isInLibrary(meta)
                    let isWatched = store.isMediaWatched(meta)

                    NavigationLink(value: meta) {
                        PosterCard(meta: meta, showWatchedBadge: isWatched)
                    }
                    .buttonStyle(.plain)
                    .contextMenu {
                        Button {
                            store.toggleLibrary(meta)
                        } label: {
                            Label(
                                inLibrary ? "Remove from Library" : "Add to Library",
                                systemImage: inLibrary ? "bookmark.slash" : "bookmark.fill"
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
                DiscoverErrorBanner(message: loadMoreError, actionTitle: "Retry") {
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
                    HStack(spacing: 6) {
                        Image(systemName: "arrow.down.circle.fill")
                            .font(.system(size: 13, weight: .semibold))
                        Text("Load More")
                            .font(.system(size: 13.5, weight: .semibold))
                    }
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
                .frame(maxWidth: .infinity)
                .padding(.vertical, 6)
            }
        }
    }
}

private struct DiscoverSkeletonGrid: View {
    @State private var isPulsing = false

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
                .opacity(isPulsing ? 0.45 : 0.95)
            }
        }
        .onAppear {
            withAnimation(.easeInOut(duration: 1.0).repeatForever(autoreverses: true)) {
                isPulsing = true
            }
        }
    }
}

private struct DiscoverErrorBanner: View {
    let message: String
    var actionTitle: String = "Retry"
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

            Button(action: onRetry) {
                Text(actionTitle)
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.surfaceHover)
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderMedium, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.plain)
        }
        .padding(14)
        .lumenfinGlassCard(cornerRadius: 14)
    }
}

private struct DiscoverEmptyCard: View {
    let icon: String
    let title: String
    let subtitle: String
    let actionTitle: String
    let onAction: () -> Void

    var body: some View {
        VStack(spacing: 12) {
            ZStack {
                Circle()
                    .fill(LumenfinTheme.accentSoft)
                    .frame(width: 56, height: 56)
                    .overlay(
                        Circle()
                            .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                    )

                Image(systemName: icon)
                    .font(.system(size: 22, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)
            }

            Text(title)
                .font(.system(size: 17, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text(subtitle)
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)

            Button(action: onAction) {
                Text(actionTitle)
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 18)
                    .padding(.vertical, 9)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.surfaceHover)
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderMedium, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.plain)
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 36)
        .lumenfinGlassCard(cornerRadius: 18)
        .padding(.top, 12)
    }
}
