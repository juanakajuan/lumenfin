import SwiftUI
import UIKit

public struct HomeView: View {
    private enum HomeRoute: Hashable {
        case continueWatching
    }

    private struct DetailTarget: Hashable {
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

    @FocusState private var isSearchFocused: Bool
    @State private var navigationPath = NavigationPath()
    @State private var isSearchPresented: Bool = false
    @State private var searchSubmitTrigger: Int = 0
    @State private var shelfOverrides: [String: [MediaMeta]] = [:]
    @State private var shelfErrors: [String: String] = [:]
    @State private var retryingShelves: Set<String> = []
    @State private var isInstallingCinemeta: Bool = false
    @State private var streamPickerTarget: StreamPickerTarget?

    private static let boardPosterWidth: CGFloat = 118
    private static let boardPosterSpacing: CGFloat = 10
    private static let continueWatchingCardWidth: CGFloat = 248
    private static let continueWatchingCardSpacing: CGFloat = 12

    public init() {}

    private var continueWatchingHydrationKey: String {
        store.continueWatchingEntries
            .filter(\.needsContinueWatchingMetadataHydration)
            .map(\.id)
            .joined(separator: "|")
    }

    private var isShowingSearch: Bool {
        isSearchPresented || !store.searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    public var body: some View {
        @Bindable var bindableStore = store

        NavigationStack(path: $navigationPath) {
            ZStack {
                LumenfinTheme.pageBackgroundGradient
                    .ignoresSafeArea()

                if isShowingSearch {
                    SearchContentView(
                        navigationPath: $navigationPath,
                        isSearchFocused: $isSearchFocused,
                        submitTrigger: searchSubmitTrigger
                    )
                } else {
                    boardContent
                }
            }
            .navigationTitle(L10n.tr(.navBoard))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button {
                        if isShowingSearch {
                            dismissSearch()
                        } else {
                            Task {
                                shelfOverrides = [:]
                                shelfErrors = [:]
                                await store.refreshBoard()
                            }
                        }
                    } label: {
                        LumenfinBrandMark(size: 22)
                    }
                    .accessibilityLabel("Lumenfin")
                }

                ToolbarItem(placement: .principal) {
                    NativeToolbarSearchBar(
                        text: $bindableStore.searchQuery,
                        isActive: $isSearchPresented,
                        placeholder: L10n.tr(.navSearch),
                        onSubmit: {
                            isSearchFocused = false
                            searchSubmitTrigger &+= 1
                        }
                    )
                    .frame(maxWidth: .infinity)
                }

                ToolbarItem(placement: .topBarTrailing) {
                    if isShowingSearch {
                        Button(L10n.tr(.downloadsCancel), systemImage: "xmark") {
                            dismissSearch()
                        }
                        .tint(LumenfinTheme.fgPrimary)
                    } else {
                        ProfileMenuButton()
                    }
                }
            }
            .navigationDestination(for: MediaMeta.self) { meta in
                DetailView(meta: meta)
            }
            .navigationDestination(for: DetailTarget.self) { target in
                DetailView(meta: target.meta, initialEpisodeId: target.initialEpisodeId)
            }
            .navigationDestination(for: HomeRoute.self) { route in
                switch route {
                case .continueWatching:
                    ContinueWatchingListView { meta, episodeId in
                        navigationPath.append(DetailTarget(meta: meta, initialEpisodeId: episodeId))
                    }
                }
            }
            .navigationDestination(for: DiscoverCatalogOption.self) { option in
                let seedItems = store.boardRails.first { rail in
                    store.catalogOption(for: rail)?.id == option.id
                }?.items ?? []
                CatalogGridView(option: option, initialItems: seedItems)
            }
            .sheet(item: $streamPickerTarget) { target in
                StreamPickerSheet(meta: target.meta, episode: target.episode)
            }
            .onAppear {
                activatePendingSearchIfNeeded()
            }
            .task(id: continueWatchingHydrationKey) {
                guard !continueWatchingHydrationKey.isEmpty else { return }
                await store.hydrateContinueWatchingMetadataIfNeeded()
            }
            .onChange(of: router.pendingSearchQuery) { _, _ in
                activatePendingSearchIfNeeded()
            }
        }
    }

    private func activatePendingSearchIfNeeded() {
        guard let pending = router.pendingSearchQuery?.trimmingCharacters(in: .whitespacesAndNewlines),
              !pending.isEmpty
        else {
            return
        }
        isSearchPresented = true
    }

    private func dismissSearch() {
        isSearchPresented = false
        isSearchFocused = false
        store.searchQuery = ""
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }

    private var boardContent: some View {
        let cwEntries = store.continueWatchingEntries
        return ScrollView(.vertical, showsIndicators: false) {
            LazyVStack(alignment: .leading, spacing: 26) {
                if let error = store.boardError {
                    boardErrorBanner(error)
                        .padding(.horizontal, 16)
                }

                if !cwEntries.isEmpty {
                    continueWatchingSection(entries: cwEntries)
                }

                if store.isLoadingBoard && store.boardRails.isEmpty {
                    HomeSkeletonRails(
                        posterWidth: Self.boardPosterWidth,
                        posterSpacing: Self.boardPosterSpacing
                    )
                } else if store.boardRails.isEmpty && store.boardError == nil {
                    emptyBoardState
                        .padding(.horizontal, 16)
                } else {
                    ForEach(store.boardRails) { rail in
                        boardCatalogRail(rail)
                    }
                }
            }
            .padding(.top, 8)
            .padding(.bottom, 20)
        }
        .refreshable {
            shelfOverrides = [:]
            shelfErrors = [:]
            await store.refreshBoard()
        }
    }

    private func continueWatchingSection(entries: [WatchHistoryEntry]) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Text(L10n.tr(.libraryContinueWatching))
                    .font(.title2.bold())
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer(minLength: 8)

                NavigationLink(value: HomeRoute.continueWatching) {
                    seeAllLabel
                }
                .lumenfinButton(.secondary, size: .small)
            }
            .padding(.horizontal, 16)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Self.continueWatchingCardSpacing) {
                    ForEach(entries) { entry in
                        Button {
                            resumeContinueWatching(entry)
                        } label: {
                            ContinueWatchingCard(
                                entry: entry,
                                width: Self.continueWatchingCardWidth
                            )
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(continueWatchingAccessibilityLabel(for: entry))
                        .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: 12, style: .continuous))
                        .contextMenu {
                            Button {
                                navigationPath.append(DetailTarget(meta: entry.meta, initialEpisodeId: entry.videoId))
                            } label: {
                                Label("Details", systemImage: "info.circle")
                            }

                            Button(role: .destructive) {
                                store.dismissContinueWatching(entry: entry)
                            } label: {
                                Label("Remove from Continue Watching", systemImage: "xmark.circle")
                            }
                        }
                    }
                }
                .padding(.horizontal, 16)
            }
        }
    }

    private func continueWatchingAccessibilityLabel(for entry: WatchHistoryEntry) -> String {
        if entry.isSeriesEpisode {
            return "\(entry.meta.name), \(entry.subtitleLabel)"
        }
        return entry.meta.name
    }

    private func resumeContinueWatching(_ entry: WatchHistoryEntry) {
        if !store.resumeContinueWatching(entry) {
            streamPickerTarget = StreamPickerTarget(meta: entry.meta, episode: entry.resolvedEpisode)
        }
    }

    private func boardCatalogRail(_ rail: CatalogRail) -> some View {
        let option = store.catalogOption(for: rail)
        let items = shelfOverrides[rail.id] ?? rail.items
        let shelfError = shelfErrors[rail.id]
        let isRetrying = retryingShelves.contains(rail.id)
        let headerTitle = formattedShelfTitle(rail: rail, option: option)

        return VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Text(headerTitle)
                    .font(.title2.bold())
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                Spacer(minLength: 8)

                if let option {
                    NavigationLink(value: option) {
                        seeAllLabel
                    }
                    .lumenfinButton(.secondary, size: .small)
                }
            }
            .padding(.horizontal, 16)

            if let shelfError {
                shelfErrorCard(message: shelfError, isRetrying: isRetrying) {
                    retryShelf(rail: rail, option: option)
                }
                .padding(.horizontal, 16)
            } else if items.isEmpty {
                shelfErrorCard(message: "Could not load titles for this shelf.", isRetrying: isRetrying) {
                    retryShelf(rail: rail, option: option)
                }
                .padding(.horizontal, 16)
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: Self.boardPosterSpacing) {
                        ForEach(items) { meta in
                            let inWatchLater = store.isInWatchLater(meta)
                            let isFollowing = store.isFollowing(meta)
                            let inFavorites = store.isInFavorites(meta)
                            let isWatched = store.isMediaWatched(meta)

                            ZStack(alignment: .topTrailing) {
                                NavigationLink(value: meta) {
                                    PosterCard(
                                        meta: meta,
                                        width: Self.boardPosterWidth,
                                        showWatchedBadge: isWatched,
                                        showTitle: false
                                    )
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
                            }
                        }
                    }
                    .padding(.horizontal, 16)
                }
            }
        }
    }

    private var seeAllLabel: some View {
        HStack(spacing: 3) {
            Text("See All")
            Image(systemName: "chevron.right")
                .font(.caption2.weight(.semibold))
        }
    }

    private func formattedShelfTitle(rail: CatalogRail, option: DiscoverCatalogOption?) -> String {
        let kindLabel = Self.normalizedKindLabel(rail.kind)
        if let option {
            let trimmed = option.displayTitle.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                return "\(trimmed) – \(kindLabel)"
            }
        }
        let cleaned = rail.title
            .replacingOccurrences(of: " · ", with: " – ")
            .replacingOccurrences(of: " - ", with: " – ")
        if cleaned.contains(" – ") {
            return cleaned
        }
        return "\(cleaned) – \(kindLabel)"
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

    private func retryShelf(rail: CatalogRail, option: DiscoverCatalogOption?) {
        guard !retryingShelves.contains(rail.id) else { return }
        retryingShelves.insert(rail.id)
        shelfErrors.removeValue(forKey: rail.id)

        Task {
            defer { retryingShelves.remove(rail.id) }
            if let option {
                do {
                    let fetched = try await store.fetchDiscoverCatalog(option: option, genre: nil, skip: 0)
                    shelfOverrides[rail.id] = fetched
                } catch {
                    shelfErrors[rail.id] = error.localizedDescription
                }
            } else {
                await store.refreshBoard()
            }
        }
    }

    private func shelfErrorCard(
        message: String,
        isRetrying: Bool,
        onRetry: @escaping () -> Void
    ) -> some View {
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
                HStack(spacing: 6) {
                    if isRetrying {
                        ProgressView()
                            .controlSize(.mini)
                            .tint(LumenfinTheme.fgPrimary)
                    }
                    Text(isRetrying ? "Retrying" : L10n.tr(.downloadsRetry))
                }
            }
            .lumenfinButton(.secondary, size: .small)
            .disabled(isRetrying)
        }
        .padding(14)
        .groupedCard(cornerRadius: 14)
    }

    private func boardErrorBanner(_ message: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(LumenfinTheme.warning)

            VStack(alignment: .leading, spacing: 2) {
                Text("Could not load catalog")
                    .font(.system(size: 13.5, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Text(message)
                    .font(.system(size: 12))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .lineLimit(2)
            }

            Spacer(minLength: 8)

            Button(L10n.tr(.downloadsRetry)) {
                Task {
                    await store.refreshBoard()
                }
            }
            .lumenfinButton(.secondary, size: .small)
        }
        .padding(14)
        .groupedCard(cornerRadius: 14)
    }

    private var emptyBoardState: some View {
        ContentUnavailableView {
            Label("No Catalogs Yet", systemImage: "film.stack")
        } description: {
            Text("Install Cinemeta or add catalog add-ons to populate your board.")
        } actions: {
            VStack(spacing: 10) {
                Button {
                    guard !isInstallingCinemeta else { return }
                    isInstallingCinemeta = true
                    Task {
                        defer { isInstallingCinemeta = false }
                        await store.installAddon(from: AddonClient.defaultCinemetaManifestURL)
                    }
                } label: {
                    HStack(spacing: 7) {
                        if isInstallingCinemeta {
                            ProgressView()
                                .controlSize(.small)
                                .tint(Color.white)
                        } else {
                            Image(systemName: "arrow.down.circle.fill")
                                .font(.system(size: 14, weight: .semibold))
                        }
                        Text(isInstallingCinemeta ? "Installing Cinemeta..." : "Install Cinemeta")
                    }
                    .frame(maxWidth: .infinity)
                }
                .lumenfinButton(.primary)
                .disabled(isInstallingCinemeta)

                HStack(spacing: 10) {
                    Button {
                        router.openSettings()
                    } label: {
                        Text("Browse Add-ons")
                            .frame(maxWidth: .infinity)
                    }
                    .lumenfinButton(.secondary)

                    Button {
                        Task {
                            await store.refreshBoard()
                        }
                    } label: {
                        Text("Refresh Board")
                            .frame(maxWidth: .infinity)
                    }
                    .lumenfinButton(.secondary)
                }
            }
            .padding(.top, 4)
        }
    }
}

public struct ContinueWatchingListView: View {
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

    private let onOpenDetails: ((MediaMeta, String?) -> Void)?
    @State private var fallbackDetailTarget: EpisodeTarget?
    @State private var streamPickerTarget: StreamPickerTarget?

    private let columns: [GridItem] = [
        GridItem(.adaptive(minimum: 280), spacing: 14)
    ]

    public init(onOpenDetails: ((MediaMeta, String?) -> Void)? = nil) {
        self.onOpenDetails = onOpenDetails
    }

    private var entries: [WatchHistoryEntry] {
        store.continueWatchingEntries
    }

    private var hydrationKey: String {
        entries
            .filter(\.needsContinueWatchingMetadataHydration)
            .map(\.id)
            .joined(separator: "|")
    }

    private func resumeContinueWatching(_ entry: WatchHistoryEntry) {
        if !store.resumeContinueWatching(entry) {
            streamPickerTarget = StreamPickerTarget(meta: entry.meta, episode: entry.resolvedEpisode)
        }
    }

    private func openDetails(for entry: WatchHistoryEntry) {
        if let onOpenDetails {
            onOpenDetails(entry.meta, entry.videoId)
        } else {
            fallbackDetailTarget = EpisodeTarget(meta: entry.meta, initialEpisodeId: entry.videoId)
        }
    }

    public var body: some View {
        ZStack {
            LumenfinTheme.pageBackgroundGradient
                .ignoresSafeArea()

            if entries.isEmpty {
                ContentUnavailableView(
                    "Nothing in Progress",
                    systemImage: "play.tv",
                    description: Text("Movies and episodes you start watching will appear here.")
                )
            } else {
                ScrollView(.vertical, showsIndicators: false) {
                    LazyVGrid(columns: columns, alignment: .leading, spacing: 14) {
                        ForEach(entries) { entry in
                            Button {
                                resumeContinueWatching(entry)
                            } label: {
                                ContinueWatchingCard(
                                    entry: entry,
                                    width: nil
                                )
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(
                                entry.isSeriesEpisode
                                    ? "\(entry.meta.name), \(entry.subtitleLabel)"
                                    : entry.meta.name
                            )
                            .contentShape(.contextMenuPreview, RoundedRectangle(cornerRadius: 12, style: .continuous))
                            .contextMenu {
                                Button {
                                    openDetails(for: entry)
                                } label: {
                                    Label("Details", systemImage: "info.circle")
                                }

                                Button(role: .destructive) {
                                    store.dismissContinueWatching(entry: entry)
                                } label: {
                                    Label("Remove from Continue Watching", systemImage: "xmark.circle")
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 14)
                    .padding(.bottom, 20)
                }
            }
        }
        .navigationTitle(L10n.tr(.libraryContinueWatching))
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .toolbarColorScheme(LumenfinTheme.preferredColorScheme, for: .navigationBar)
        .task(id: hydrationKey) {
            guard !hydrationKey.isEmpty else { return }
            await store.hydrateContinueWatchingMetadataIfNeeded()
        }
        .navigationDestination(item: $fallbackDetailTarget) { target in
            DetailView(meta: target.meta, initialEpisodeId: target.initialEpisodeId)
        }
        .sheet(item: $streamPickerTarget) { target in
            StreamPickerSheet(meta: target.meta, episode: target.episode)
        }
    }
}

private struct NativeToolbarSearchBar: UIViewRepresentable {
    @Binding var text: String
    @Binding var isActive: Bool
    let placeholder: String
    let onSubmit: () -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    func makeUIView(context: Context) -> UISearchBar {
        let searchBar = UISearchBar()
        searchBar.searchBarStyle = .minimal
        searchBar.placeholder = placeholder
        searchBar.autocapitalizationType = .none
        searchBar.autocorrectionType = .no
        searchBar.returnKeyType = .search
        searchBar.delegate = context.coordinator
        searchBar.setContentHuggingPriority(.defaultLow, for: .horizontal)
        searchBar.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return searchBar
    }

    func updateUIView(_ uiView: UISearchBar, context: Context) {
        context.coordinator.parent = self
        if uiView.placeholder != placeholder {
            uiView.placeholder = placeholder
        }
        if uiView.text != text {
            uiView.text = text
        }
        if !isActive && uiView.isFirstResponder {
            uiView.resignFirstResponder()
        }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UISearchBar, context: Context) -> CGSize? {
        let width = proposal.width ?? 240
        let height = uiView.sizeThatFits(CGSize(width: width, height: 44)).height
        return CGSize(width: width, height: min(height, 44))
    }

    final class Coordinator: NSObject, UISearchBarDelegate {
        var parent: NativeToolbarSearchBar

        init(_ parent: NativeToolbarSearchBar) {
            self.parent = parent
        }

        func searchBarTextDidBeginEditing(_ searchBar: UISearchBar) {
            parent.isActive = true
        }

        func searchBar(_ searchBar: UISearchBar, textDidChange searchText: String) {
            parent.text = searchText
            if !searchText.isEmpty && !parent.isActive {
                parent.isActive = true
            }
        }

        func searchBarSearchButtonClicked(_ searchBar: UISearchBar) {
            searchBar.resignFirstResponder()
            parent.onSubmit()
        }
    }
}

private struct HomeSkeletonRails: View {
    let posterWidth: CGFloat
    let posterSpacing: CGFloat

    var body: some View {
        VStack(alignment: .leading, spacing: 26) {
            ForEach(0..<3, id: \.self) { _ in
                VStack(alignment: .leading, spacing: 12) {
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .fill(LumenfinTheme.surface)
                        .frame(width: 180, height: 22)
                        .padding(.horizontal, 16)

                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: posterSpacing) {
                            ForEach(0..<4, id: \.self) { _ in
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.surface)
                                    .frame(width: posterWidth, height: 173)
                            }
                        }
                        .padding(.horizontal, 16)
                    }
                }
            }
        }
        .opacity(0.75)
        .accessibilityHidden(true)
    }
}
