import SwiftUI

public struct SearchView: View {
    private enum SearchInputAction: Equatable, Sendable {
        case empty
        case addonManifest(String)
        case streamURL(URL)
        case imdbId(String)
        case query(String)
    }

    private struct SearchCatalogShelf: Identifiable, Sendable {
        let id: String
        let title: String
        let addon: Addon
        let catalog: AddonCatalog
        var items: [MediaMeta]
        var skip: Int
        var canLoadMore: Bool
        var isLoading: Bool
        var isLoadingMore: Bool
        var error: String?
    }

    private struct SearchTarget: Sendable {
        let index: Int
        let shelfId: String
        let title: String
        let addon: Addon
        let catalog: AddonCatalog
    }

    private struct SuggestionKey: Hashable, Sendable {
        let query: String
        let kindFilter: String
        let isFocused: Bool
    }

    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router
    @FocusState private var isSearchFocused: Bool

    @State private var navigationPath = NavigationPath()
    @State private var submittedQuery: String = ""
    @State private var shelves: [SearchCatalogShelf] = []
    @State private var searchGeneration: Int = 0
    @State private var suggestionGeneration: Int = 0
    @State private var autocompleteItems: [MediaMeta] = []
    @State private var isLoadingSuggestions: Bool = false
    @State private var addonFeedback: (message: String, isError: Bool)?
    @State private var isResolvingIMDb: Bool = false
    @State private var imdbResolveError: String?

    private static let searchClient = StremioClient()

    private static let kindFilters: [(id: String, label: String)] = [
        ("all", "All"),
        ("movie", "Movie"),
        ("series", "Series")
    ]

    private static let quickSuggestions: [String] = [
        "Supernatural",
        "Dune",
        "Breaking Bad",
        "Severance",
        "Interstellar",
        "The Bear"
    ]

    private static let videoExtensions: Set<String> = [
        "mkv", "mp4", "m3u8", "webm", "mov", "avi", "ts", "m4v", "flv", "wmv", "mpd"
    ]

    public init() {}

    private var trimmedQuery: String {
        store.searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var inputAction: SearchInputAction {
        Self.classify(trimmedQuery)
    }

    private var searchableCatalogTargets: [SearchTarget] {
        let kindFilter = store.searchKindFilter
        var targets: [SearchTarget] = []
        for addon in store.addons {
            for catalog in addon.catalogs where catalog.search {
                if kindFilter != "all" && catalog.kind != kindFilter {
                    continue
                }
                let kindLabel = Self.normalizedKindLabel(catalog.kind)
                let baseName = catalog.name.trimmingCharacters(in: .whitespacesAndNewlines)
                let title: String
                if baseName.isEmpty || baseName.caseInsensitiveCompare(catalog.kind) == .orderedSame {
                    title = "\(addon.name) - \(kindLabel)"
                } else {
                    title = "\(baseName) - \(kindLabel)"
                }
                let shelfId = "\(addon.id)::\(catalog.uniqueKey)"
                targets.append(
                    SearchTarget(
                        index: targets.count,
                        shelfId: shelfId,
                        title: title,
                        addon: addon,
                        catalog: catalog
                    )
                )
            }
        }
        return targets
    }

    private var hasAnySearchableAddon: Bool {
        store.addons.contains { addon in
            addon.catalogs.contains { $0.search }
        }
    }

    private var matchingHistorySuggestions: [String] {
        guard case .query(let q) = inputAction, !q.isEmpty else { return [] }
        return store.searchHistory
            .filter { $0.localizedCaseInsensitiveContains(q) && $0.caseInsensitiveCompare(q) != .orderedSame }
            .prefix(3)
            .map { $0 }
    }

    private var shouldShowAutocomplete: Bool {
        guard case .query = inputAction else { return false }
        if isSearchFocused && submittedQuery.caseInsensitiveCompare(trimmedQuery) != .orderedSame {
            return true
        }
        return false
    }

    public var body: some View {
        @Bindable var bindableStore = store

        NavigationStack(path: $navigationPath) {
            ZStack {
                LumenfinTheme.pageBackgroundGradient
                    .ignoresSafeArea()

                VStack(spacing: 0) {
                    searchHeader(query: $bindableStore.searchQuery)

                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(alignment: .leading, spacing: 18) {
                            if let feedback = addonFeedback {
                                feedbackBanner(message: feedback.message, isError: feedback.isError)
                            }

                            if let imdbResolveError {
                                feedbackBanner(message: imdbResolveError, isError: true)
                            }

                            switch inputAction {
                            case .empty:
                                emptyPromptState

                            case .addonManifest(let rawURL):
                                addonInstallCard(rawURL: rawURL)

                            case .streamURL(let url):
                                directStreamCard(url: url)

                            case .imdbId(let imdbId):
                                imdbDirectCard(imdbId: imdbId)

                            case .query:
                                if shouldShowAutocomplete {
                                    autocompleteSection
                                } else if !hasAnySearchableAddon {
                                    noSearchableAddonsState
                                } else if shelves.isEmpty {
                                    if !submittedQuery.isEmpty {
                                        noResultsState
                                    } else {
                                        autocompleteSection
                                    }
                                } else {
                                    groupedResultsSection
                                }
                            }
                        }
                        .padding(.horizontal, 16)
                        .padding(.top, 14)
                        .padding(.bottom, 108)
                    }
                    .scrollDismissesKeyboard(.interactively)
                }
            }
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: MediaMeta.self) { meta in
                DetailView(meta: meta)
            }
            .onAppear {
                consumePendingSearchQuery()
            }
            .onChange(of: router.pendingSearchQuery) { _, _ in
                consumePendingSearchQuery()
            }
            .onChange(of: store.searchQuery) { _, newValue in
                addonFeedback = nil
                imdbResolveError = nil
                if newValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    submittedQuery = ""
                    shelves = []
                    autocompleteItems = []
                    isLoadingSuggestions = false
                }
            }
            .task(id: SuggestionKey(
                query: trimmedQuery,
                kindFilter: store.searchKindFilter,
                isFocused: isSearchFocused
            )) {
                await updateLiveSuggestions()
            }
        }
    }

    // MARK: - Header

    private func searchHeader(query: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Search")
                .font(.system(size: 28, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(isSearchFocused ? LumenfinTheme.accent : LumenfinTheme.fgTertiary)

                TextField(
                    "",
                    text: query,
                    prompt: Text("Titles, IMDb IDs, stream or add-on URLs...")
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                )
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .tint(LumenfinTheme.accent)
                .focused($isSearchFocused)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.search)
                .onSubmit {
                    handleSubmit()
                }

                if !store.searchQuery.isEmpty {
                    Button {
                        store.searchQuery = ""
                        submittedQuery = ""
                        shelves = []
                        autocompleteItems = []
                        addonFeedback = nil
                        imdbResolveError = nil
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.system(size: 16))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Clear search")
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(LumenfinTheme.glassPanelGradient)
                    .overlay(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(
                                isSearchFocused ? LumenfinTheme.borderGlass : LumenfinTheme.borderSubtle,
                                lineWidth: 1
                            )
                    )
            )

            HStack(spacing: 8) {
                ForEach(Self.kindFilters, id: \.id) { filter in
                    let isSelected = store.searchKindFilter == filter.id
                    Button {
                        guard store.searchKindFilter != filter.id else { return }
                        store.searchKindFilter = filter.id
                        if case .query(let q) = inputAction, !submittedQuery.isEmpty {
                            Task {
                                await runGroupedSearch(for: q)
                            }
                        }
                    } label: {
                        Text(filter.label)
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

                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 10)
    }

    // MARK: - Special Action Cards (Add-on, Stream URL, IMDb ID)

    private func addonInstallCard(rawURL: String) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Image(systemName: "puzzlepiece.extension.fill")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)

                VStack(alignment: .leading, spacing: 2) {
                    Text("Stremio Add-on Link Detected")
                        .font(.system(size: 15, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Text(rawURL)
                        .font(.system(size: 12))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .lineLimit(2)
                }
            }

            Button {
                installManifest(rawURL)
            } label: {
                HStack(spacing: 7) {
                    if store.isInstallingAddon {
                        ProgressView()
                            .controlSize(.small)
                            .tint(Color.white)
                    } else {
                        Image(systemName: "arrow.down.circle.fill")
                            .font(.system(size: 14, weight: .semibold))
                    }
                    Text(store.isInstallingAddon ? "Installing Add-on..." : "Install Add-on")
                        .font(.system(size: 14, weight: .semibold))
                }
                .foregroundStyle(Color.white)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 11)
                .background(
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.accent)
                )
            }
            .buttonStyle(.plain)
            .disabled(store.isInstallingAddon)
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 16)
    }

    private func directStreamCard(url: URL) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Image(systemName: "play.rectangle.fill")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.action)

                VStack(alignment: .leading, spacing: 2) {
                    Text("Direct Stream URL Detected")
                        .font(.system(size: 15, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Text(url.absoluteString)
                        .font(.system(size: 12))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .lineLimit(2)
                }
            }

            Button {
                playDirectStream(url: url)
            } label: {
                HStack(spacing: 7) {
                    Image(systemName: "play.fill")
                        .font(.system(size: 13, weight: .bold))
                    Text("Play Stream URL")
                        .font(.system(size: 14, weight: .semibold))
                }
                .foregroundStyle(Color.white)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 11)
                .background(
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.accent)
                )
            }
            .buttonStyle(.plain)
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 16)
    }

    private func imdbDirectCard(imdbId: String) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                Image(systemName: "film.fill")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.imdbGold)

                VStack(alignment: .leading, spacing: 2) {
                    Text("IMDb ID Detected")
                        .font(.system(size: 15, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Text("Open \(imdbId) directly in DetailView or search catalogs.")
                        .font(.system(size: 12.5))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }

            HStack(spacing: 10) {
                Button {
                    openIMDbId(imdbId, preferredKind: "movie")
                } label: {
                    HStack(spacing: 6) {
                        if isResolvingIMDb {
                            ProgressView()
                                .controlSize(.mini)
                                .tint(Color.white)
                        }
                        Text("Open Movie")
                            .font(.system(size: 13.5, weight: .semibold))
                    }
                    .foregroundStyle(Color.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 10)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.accent)
                    )
                }
                .buttonStyle(.plain)
                .disabled(isResolvingIMDb)

                Button {
                    openIMDbId(imdbId, preferredKind: "series")
                } label: {
                    Text("Open Series")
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
                .disabled(isResolvingIMDb)
            }
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 16)
    }

    // MARK: - Live Autocomplete

    private var autocompleteSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            Button {
                handleSubmit()
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.accent)

                    Text("Search all catalogs for \"\(trimmedQuery)\"")
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)

                    Spacer(minLength: 8)

                    if isLoadingSuggestions {
                        ProgressView()
                            .controlSize(.mini)
                            .tint(LumenfinTheme.accent)
                    } else {
                        Image(systemName: "arrow.right")
                            .font(.system(size: 12, weight: .bold))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                    }
                }
                .padding(13)
                .lumenfinGlassCard(cornerRadius: 13)
            }
            .buttonStyle(.plain)

            if !matchingHistorySuggestions.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    Text("RECENT SEARCHES")
                        .font(.system(size: 11, weight: .bold))
                        .tracking(0.8)
                        .foregroundStyle(LumenfinTheme.fgTertiary)

                    ForEach(matchingHistorySuggestions, id: \.self) { item in
                        Button {
                            store.searchQuery = item
                            isSearchFocused = false
                            handleSubmit()
                        } label: {
                            HStack(spacing: 10) {
                                Image(systemName: "clock.arrow.circlepath")
                                    .font(.system(size: 13, weight: .medium))
                                    .foregroundStyle(LumenfinTheme.fgTertiary)
                                Text(item)
                                    .font(.system(size: 14, weight: .medium))
                                    .foregroundStyle(LumenfinTheme.fgPrimary)
                                    .lineLimit(1)
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 12)
                            .padding(.vertical, 10)
                            .lumenfinGlassCard(cornerRadius: 12)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }

            if !autocompleteItems.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    Text("QUICK MATCHES")
                        .font(.system(size: 11, weight: .bold))
                        .tracking(0.8)
                        .foregroundStyle(LumenfinTheme.fgTertiary)

                    ForEach(autocompleteItems) { meta in
                        NavigationLink(value: meta) {
                            AutocompleteMetaRow(meta: meta)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
    }

    // MARK: - Per-Catalog Grouped Results

    private var groupedResultsSection: some View {
        let allLoadedEmpty = shelves.allSatisfy { !$0.isLoading && $0.items.isEmpty && $0.error == nil }

        return VStack(alignment: .leading, spacing: 22) {
            if allLoadedEmpty {
                noResultsState
            } else {
                ForEach(shelves) { shelf in
                    if shelf.isLoading || !shelf.items.isEmpty || shelf.error != nil {
                        searchShelfSection(shelf)
                    }
                }
            }
        }
    }

    private func searchShelfSection(_ shelf: SearchCatalogShelf) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Text(shelf.title)
                    .font(.system(size: 17, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                if shelf.isLoading {
                    ProgressView()
                        .controlSize(.mini)
                        .tint(LumenfinTheme.accent)
                }

                Spacer(minLength: 8)

                if shelf.canLoadMore && !shelf.items.isEmpty {
                    Button {
                        loadMore(for: shelf.id)
                    } label: {
                        HStack(spacing: 5) {
                            if shelf.isLoadingMore {
                                ProgressView()
                                    .controlSize(.mini)
                                    .tint(LumenfinTheme.fgPrimary)
                            }
                            Text(shelf.isLoadingMore ? "Loading…" : "Load more")
                                .font(.system(size: 12, weight: .semibold))
                        }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .padding(.horizontal, 11)
                        .padding(.vertical, 5)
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
                    .disabled(shelf.isLoadingMore)
                }
            }

            if let error = shelf.error, shelf.items.isEmpty {
                shelfErrorRow(message: error) {
                    retryShelf(id: shelf.id)
                }
            } else if shelf.isLoading && shelf.items.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 12) {
                        ForEach(0..<4, id: \.self) { _ in
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(LumenfinTheme.surface)
                                .frame(width: 118, height: 177)
                        }
                    }
                }
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: 12) {
                        ForEach(shelf.items) { meta in
                            NavigationLink(value: meta) {
                                PosterCard(
                                    meta: meta,
                                    width: 118,
                                    showWatchedBadge: store.isMediaWatched(meta)
                                )
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                if let error = shelf.error {
                    shelfErrorRow(message: error) {
                        loadMore(for: shelf.id)
                    }
                }
            }
        }
    }

    private func shelfErrorRow(message: String, onRetry: @escaping () -> Void) -> some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(LumenfinTheme.warning)

            Text(message)
                .font(.system(size: 12.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .lineLimit(2)

            Spacer(minLength: 8)

            Button(action: onRetry) {
                Text("Retry")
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
        .padding(12)
        .lumenfinGlassCard(cornerRadius: 13)
    }

    // MARK: - Empty States & History

    private var emptyPromptState: some View {
        VStack(alignment: .leading, spacing: 18) {
            if !store.searchHistory.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    HStack {
                        Text("RECENT SEARCHES")
                            .font(.system(size: 11, weight: .bold))
                            .tracking(0.8)
                            .foregroundStyle(LumenfinTheme.fgTertiary)

                        Spacer(minLength: 0)

                        Button {
                            store.clearSearchHistory()
                        } label: {
                            Text("Clear history")
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(LumenfinTheme.fgSecondary)
                        }
                        .buttonStyle(.plain)
                    }

                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 112), spacing: 8)],
                        spacing: 8
                    ) {
                        ForEach(Array(store.searchHistory.prefix(12)), id: \.self) { historyItem in
                            Button {
                                store.searchQuery = historyItem
                                isSearchFocused = false
                                handleSubmit()
                            } label: {
                                HStack(spacing: 6) {
                                    Image(systemName: "clock.arrow.circlepath")
                                        .font(.system(size: 11, weight: .semibold))
                                        .foregroundStyle(LumenfinTheme.fgTertiary)

                                    Text(historyItem)
                                        .font(.system(size: 12.5, weight: .medium))
                                        .foregroundStyle(LumenfinTheme.fgPrimary)
                                        .lineLimit(1)
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.horizontal, 12)
                                .padding(.vertical, 9)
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
                    }
                }
                .padding(16)
                .lumenfinGlassCard(cornerRadius: 16)
            }

            VStack(alignment: .leading, spacing: 10) {
                Text("PASTE TO JUMP DIRECTLY")
                    .font(.system(size: 11, weight: .bold))
                    .tracking(0.8)
                    .foregroundStyle(LumenfinTheme.fgTertiary)

                hintCard(
                    icon: "puzzlepiece.extension.fill",
                    iconColor: LumenfinTheme.accent,
                    title: "Add-on Manifests",
                    subtitle: "Paste a stremio:// or .../manifest.json link to install an add-on directly."
                )

                hintCard(
                    icon: "play.rectangle.fill",
                    iconColor: LumenfinTheme.action,
                    title: "Direct Stream URLs",
                    subtitle: "Paste an http(s):// .mkv, .mp4, or .m3u8 link to launch the player immediately."
                )

                hintCard(
                    icon: "film.fill",
                    iconColor: LumenfinTheme.imdbGold,
                    title: "IMDb IDs",
                    subtitle: "Enter an IMDb ID like tt15239678 to open its detail page directly."
                )
            }
            .padding(16)
            .lumenfinGlassCard(cornerRadius: 16)

            VStack(alignment: .leading, spacing: 10) {
                Text("POPULAR SEARCHES")
                    .font(.system(size: 11, weight: .bold))
                    .tracking(0.8)
                    .foregroundStyle(LumenfinTheme.fgTertiary)

                LazyVGrid(
                    columns: [GridItem(.adaptive(minimum: 108), spacing: 8)],
                    spacing: 8
                ) {
                    ForEach(Self.quickSuggestions, id: \.self) { suggestion in
                        Button {
                            store.searchQuery = suggestion
                            isSearchFocused = false
                            handleSubmit()
                        } label: {
                            HStack(spacing: 5) {
                                Image(systemName: "sparkle.magnifyingglass")
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(LumenfinTheme.accent)

                                Text(suggestion)
                                    .font(.system(size: 12.5, weight: .medium))
                                    .foregroundStyle(LumenfinTheme.fgPrimary)
                                    .lineLimit(1)
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 9)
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
                }
            }
            .padding(16)
            .lumenfinGlassCard(cornerRadius: 16)
        }
    }

    private func hintCard(
        icon: String,
        iconColor: Color,
        title: String,
        subtitle: String
    ) -> some View {
        HStack(alignment: .top, spacing: 11) {
            Image(systemName: icon)
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(iconColor)
                .frame(width: 28, height: 28)
                .background(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .fill(iconColor.opacity(0.15))
                )

            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Text(subtitle)
                    .font(.system(size: 12))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }
        }
    }

    private var noSearchableAddonsState: some View {
        VStack(spacing: 14) {
            Image(systemName: "puzzlepiece.extension")
                .font(.system(size: 28, weight: .light))
                .foregroundStyle(LumenfinTheme.fgTertiary)

            Text("No Searchable Add-ons Installed")
                .font(.system(size: 17, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("Install a catalog add-on with search support to find movies and series.")
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)

            Button {
                router.openSettings()
            } label: {
                Text("Open Add-ons")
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
        .padding(.vertical, 36)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private var noResultsState: some View {
        VStack(spacing: 10) {
            Image(systemName: "film.stack")
                .font(.system(size: 28, weight: .light))
                .foregroundStyle(LumenfinTheme.fgTertiary)

            Text("No Results Found")
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("No matches for \"\(trimmedQuery)\". Try another title or switch the filter.")
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 40)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private func feedbackBanner(message: String, isError: Bool) -> some View {
        HStack(spacing: 10) {
            Image(systemName: isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(isError ? LumenfinTheme.warning : LumenfinTheme.action)

            Text(message)
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(3)

            Spacer(minLength: 0)
        }
        .padding(13)
        .lumenfinGlassCard(cornerRadius: 13)
    }

    // MARK: - Actions & Search Execution

    private func consumePendingSearchQuery() {
        guard let pending = router.pendingSearchQuery?.trimmingCharacters(in: .whitespacesAndNewlines),
              !pending.isEmpty
        else {
            return
        }
        router.pendingSearchQuery = nil
        store.searchQuery = pending
        isSearchFocused = false
        handleSubmit()
    }

    private func handleSubmit() {
        isSearchFocused = false
        switch inputAction {
        case .empty:
            return
        case .addonManifest(let raw):
            installManifest(raw)
        case .streamURL(let url):
            playDirectStream(url: url)
        case .imdbId(let imdbId):
            openIMDbId(imdbId, preferredKind: "movie")
        case .query(let query):
            store.rememberSearch(query)
            submittedQuery = query
            Task {
                await runGroupedSearch(for: query)
            }
        }
    }

    private func installManifest(_ rawInput: String) {
        addonFeedback = nil
        Task {
            await store.installAddon(from: rawInput)
            if let error = store.addonErrorMessage {
                addonFeedback = (error, true)
            } else if let status = store.addonStatusMessage {
                addonFeedback = (status, false)
            } else {
                addonFeedback = ("Add-on installed.", false)
            }
        }
    }

    private func playDirectStream(url: URL) {
        let fallbackName = url.lastPathComponent.trimmingCharacters(in: .whitespacesAndNewlines)
        let title = fallbackName.isEmpty ? "Direct Stream" : fallbackName
        let meta = MediaMeta(
            id: "stream::\(url.absoluteString)",
            kind: "movie",
            name: title
        )
        let stream = StreamSource(
            addonName: "Direct URL",
            name: title,
            description: url.absoluteString,
            label: title,
            url: url
        )
        store.startPlayback(meta: meta, episode: nil, stream: stream)
    }

    private func openIMDbId(_ imdbId: String, preferredKind: String) {
        guard !isResolvingIMDb else { return }
        isResolvingIMDb = true
        imdbResolveError = nil

        Task {
            defer { isResolvingIMDb = false }
            let primaryStub = MediaMeta(id: imdbId, kind: preferredKind, name: imdbId)
            if let resolved = try? await store.fetchFullMeta(for: primaryStub),
               resolved.name != imdbId || resolved.poster != nil || !resolved.videos.isEmpty
            {
                navigationPath.append(resolved)
                return
            }

            let fallbackKind = preferredKind == "movie" ? "series" : "movie"
            let fallbackStub = MediaMeta(id: imdbId, kind: fallbackKind, name: imdbId)
            if let resolved = try? await store.fetchFullMeta(for: fallbackStub),
               resolved.name != imdbId || resolved.poster != nil || !resolved.videos.isEmpty
            {
                navigationPath.append(resolved)
                return
            }

            navigationPath.append(primaryStub)
        }
    }

    private func updateLiveSuggestions() async {
        guard case .query(let query) = inputAction else {
            autocompleteItems = []
            isLoadingSuggestions = false
            return
        }

        suggestionGeneration &+= 1
        let generation = suggestionGeneration

        let localPool = store.library + store.boardRails.flatMap(\.items)
        let localMatches = Self.rankMatches(query: query, candidates: localPool, remote: false, kindFilter: store.searchKindFilter)
        autocompleteItems = localMatches

        guard query.count >= 2 else {
            isLoadingSuggestions = false
            return
        }

        let targets = Array(searchableCatalogTargets.prefix(4))
        guard !targets.isEmpty else {
            isLoadingSuggestions = false
            return
        }

        isLoadingSuggestions = true
        do {
            try await Task.sleep(for: .milliseconds(220))
        } catch {
            if generation == suggestionGeneration {
                isLoadingSuggestions = false
            }
            return
        }
        guard !Task.isCancelled, generation == suggestionGeneration else { return }

        let client = Self.searchClient
        var remoteItems: [MediaMeta] = []

        await withTaskGroup(of: [MediaMeta].self) { group in
            for target in targets {
                group.addTask {
                    (try? await client.fetchCatalog(
                        addon: target.addon,
                        catalog: target.catalog,
                        search: query
                    )) ?? []
                }
            }
            for await batch in group {
                remoteItems.append(contentsOf: batch)
            }
        }

        guard !Task.isCancelled, generation == suggestionGeneration else { return }
        let combined = localMatches + remoteItems
        autocompleteItems = Self.rankMatches(
            query: query,
            candidates: combined,
            remote: true,
            kindFilter: store.searchKindFilter
        )
        isLoadingSuggestions = false
    }

    private func runGroupedSearch(for query: String) async {
        searchGeneration &+= 1
        let generation = searchGeneration
        let targets = searchableCatalogTargets

        guard !targets.isEmpty else {
            shelves = []
            return
        }

        shelves = targets.map { target in
            SearchCatalogShelf(
                id: target.shelfId,
                title: target.title,
                addon: target.addon,
                catalog: target.catalog,
                items: [],
                skip: 0,
                canLoadMore: false,
                isLoading: true,
                isLoadingMore: false,
                error: nil
            )
        }

        let client = Self.searchClient
        await withTaskGroup(of: (String, Result<[MediaMeta], any Error>).self) { group in
            for target in targets {
                group.addTask {
                    do {
                        let page = try await client.fetchCatalog(
                            addon: target.addon,
                            catalog: target.catalog,
                            search: query,
                            skip: 0
                        )
                        return (target.shelfId, .success(page))
                    } catch {
                        return (target.shelfId, .failure(error))
                    }
                }
            }

            for await (shelfId, result) in group {
                guard !Task.isCancelled, generation == searchGeneration else { return }
                guard let idx = shelves.firstIndex(where: { $0.id == shelfId }) else { continue }
                shelves[idx].isLoading = false
                switch result {
                case .success(let page):
                    let deduped = Self.deduplicated(page)
                    shelves[idx].items = deduped
                    shelves[idx].skip = page.count
                    shelves[idx].canLoadMore = Self.canPaginate(
                        catalog: shelves[idx].catalog,
                        rawCount: page.count,
                        addedCount: deduped.count
                    )
                    shelves[idx].error = nil
                case .failure(let error):
                    shelves[idx].error = error.localizedDescription
                    shelves[idx].canLoadMore = false
                }
            }
        }
    }

    private func retryShelf(id shelfId: String) {
        guard let idx = shelves.firstIndex(where: { $0.id == shelfId }),
              !shelves[idx].isLoading,
              !submittedQuery.isEmpty
        else {
            return
        }
        let shelf = shelves[idx]
        let query = submittedQuery
        let generation = searchGeneration
        shelves[idx].isLoading = true
        shelves[idx].error = nil

        Task {
            do {
                let page = try await Self.searchClient.fetchCatalog(
                    addon: shelf.addon,
                    catalog: shelf.catalog,
                    search: query,
                    skip: 0
                )
                guard generation == searchGeneration,
                      let currentIdx = shelves.firstIndex(where: { $0.id == shelfId })
                else {
                    return
                }
                let deduped = Self.deduplicated(page)
                shelves[currentIdx].items = deduped
                shelves[currentIdx].skip = page.count
                shelves[currentIdx].canLoadMore = Self.canPaginate(
                    catalog: shelf.catalog,
                    rawCount: page.count,
                    addedCount: deduped.count
                )
                shelves[currentIdx].isLoading = false
                shelves[currentIdx].error = nil
            } catch {
                guard generation == searchGeneration,
                      let currentIdx = shelves.firstIndex(where: { $0.id == shelfId })
                else {
                    return
                }
                shelves[currentIdx].isLoading = false
                shelves[currentIdx].error = error.localizedDescription
            }
        }
    }

    private func loadMore(for shelfId: String) {
        guard let idx = shelves.firstIndex(where: { $0.id == shelfId }),
              !shelves[idx].isLoadingMore,
              !shelves[idx].isLoading,
              shelves[idx].canLoadMore,
              !submittedQuery.isEmpty
        else {
            return
        }
        let shelf = shelves[idx]
        let query = submittedQuery
        let nextSkip = shelf.skip
        let generation = searchGeneration
        shelves[idx].isLoadingMore = true
        shelves[idx].error = nil

        Task {
            do {
                let page = try await Self.searchClient.fetchCatalog(
                    addon: shelf.addon,
                    catalog: shelf.catalog,
                    search: query,
                    skip: nextSkip
                )
                guard generation == searchGeneration,
                      let currentIdx = shelves.firstIndex(where: { $0.id == shelfId })
                else {
                    return
                }
                var seen = Set(shelves[currentIdx].items.map { "\($0.kind)::\($0.id)" })
                var added = 0
                for item in page {
                    let key = "\(item.kind)::\(item.id)"
                    if seen.insert(key).inserted {
                        shelves[currentIdx].items.append(item)
                        added += 1
                    }
                }
                shelves[currentIdx].skip = nextSkip + page.count
                shelves[currentIdx].canLoadMore = Self.canPaginate(
                    catalog: shelf.catalog,
                    rawCount: page.count,
                    addedCount: added
                )
                shelves[currentIdx].isLoadingMore = false
            } catch {
                guard generation == searchGeneration,
                      let currentIdx = shelves.firstIndex(where: { $0.id == shelfId })
                else {
                    return
                }
                shelves[currentIdx].isLoadingMore = false
                shelves[currentIdx].error = error.localizedDescription
            }
        }
    }

    // MARK: - Classification & Ranking Helpers

    private static func classify(_ raw: String) -> SearchInputAction {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .empty }
        let lower = trimmed.lowercased()

        if lower.hasPrefix("stremio://") || lower.hasSuffix("/manifest.json") || lower.contains("/manifest.json?") {
            return .addonManifest(trimmed)
        }

        if (lower.hasPrefix("http://") || lower.hasPrefix("https://")),
           let url = URL(string: trimmed)
        {
            let ext = url.pathExtension.lowercased()
            if videoExtensions.contains(ext) || lower.contains("stream") || lower.contains("play") || url.host != nil {
                return .streamURL(url)
            }
        }

        if isIMDbId(trimmed) {
            return .imdbId(lower)
        }

        return .query(trimmed)
    }

    private static func isIMDbId(_ value: String) -> Bool {
        let lower = value.lowercased()
        guard lower.hasPrefix("tt") else { return false }
        let digits = lower.dropFirst(2)
        guard digits.count >= 6 else { return false }
        return digits.allSatisfy(\.isASCII) && digits.allSatisfy(\.isNumber)
    }

    private static func rankMatches(
        query: String,
        candidates: [MediaMeta],
        remote: Bool,
        kindFilter: String
    ) -> [MediaMeta] {
        let q = query.lowercased()
        var seen = Set<String>()
        var scored: [(score: Int, order: Int, meta: MediaMeta)] = []

        for (idx, meta) in candidates.enumerated() {
            if kindFilter != "all" && meta.kind != kindFilter { continue }
            let key = "\(meta.kind)::\(meta.id)"
            guard seen.insert(key).inserted else { continue }

            let name = meta.name.lowercased()
            let score: Int?
            if name == q {
                score = 0
            } else if name.hasPrefix(q) {
                score = 1
            } else if name.contains(q) {
                score = 2
            } else if fuzzySubsequenceMatch(query: q, target: name) {
                score = 3
            } else {
                score = remote ? 4 : nil
            }

            if let score {
                scored.append((score, idx, meta))
            }
        }

        scored.sort { lhs, rhs in
            if lhs.score != rhs.score { return lhs.score < rhs.score }
            return lhs.order < rhs.order
        }

        return Array(scored.prefix(6).map(\.meta))
    }

    private static func fuzzySubsequenceMatch(query: String, target: String) -> Bool {
        let needle = query.filter { !$0.isWhitespace }
        guard !needle.isEmpty else { return false }
        var targetIndex = target.startIndex
        for ch in needle {
            guard let found = target[targetIndex...].firstIndex(of: ch) else {
                return false
            }
            targetIndex = target.index(after: found)
        }
        return true
    }

    private static func deduplicated(_ metas: [MediaMeta]) -> [MediaMeta] {
        var seen = Set<String>()
        var result: [MediaMeta] = []
        result.reserveCapacity(metas.count)
        for meta in metas {
            let key = "\(meta.kind)::\(meta.id)"
            if seen.insert(key).inserted {
                result.append(meta)
            }
        }
        return result
    }

    private static func canPaginate(catalog: AddonCatalog, rawCount: Int, addedCount: Int) -> Bool {
        guard rawCount > 0, addedCount > 0 else { return false }
        return catalog.paginate || rawCount >= 20
    }

    private static func normalizedKindLabel(_ kind: String) -> String {
        switch kind.lowercased() {
        case "tv": return "TV"
        case "movie": return "Movie"
        case "series": return "Series"
        case "channel": return "Channel"
        default: return kind.capitalized
        }
    }
}

private struct AutocompleteMetaRow: View {
    let meta: MediaMeta

    var body: some View {
        HStack(spacing: 12) {
            Group {
                if let url = meta.poster {
                    AsyncImage(url: url) { phase in
                        switch phase {
                        case let .success(image):
                            image
                                .resizable()
                                .scaledToFill()
                        case .empty, .failure:
                            posterPlaceholder
                        @unknown default:
                            posterPlaceholder
                        }
                    }
                } else {
                    posterPlaceholder
                }
            }
            .frame(width: 38, height: 56)
            .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
            }

            VStack(alignment: .leading, spacing: 3) {
                Text(meta.name)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                HStack(spacing: 6) {
                    Text(meta.isSeries ? "Series" : meta.kind.capitalized)
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(LumenfinTheme.fgSecondary)

                    if let year = meta.year?.trimmingCharacters(in: .whitespacesAndNewlines), !year.isEmpty {
                        Text("·")
                            .foregroundStyle(LumenfinTheme.fgMuted)
                        Text(year)
                            .font(.system(size: 11.5, weight: .medium).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                    }

                    if let rating = meta.rating?.trimmingCharacters(in: .whitespacesAndNewlines), !rating.isEmpty {
                        IMDbBadge(rating: rating)
                    }
                }
            }

            Spacer(minLength: 4)

            Image(systemName: "chevron.right")
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgTertiary)
        }
        .padding(10)
        .lumenfinGlassCard(cornerRadius: 12)
        .contentShape(Rectangle())
    }

    private var posterPlaceholder: some View {
        ZStack {
            LumenfinTheme.cardBg
            Image(systemName: meta.isSeries ? "tv" : "film")
                .font(.system(size: 14, weight: .light))
                .foregroundStyle(LumenfinTheme.fgMuted)
        }
    }
}
