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

    private static let boardPosterWidth: CGFloat = 118
    private static let boardPosterSpacing: CGFloat = 10

    public init() {}

    private var continueWatchingEntries: [WatchHistoryEntry] {
        store.continueWatchingEntries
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
            .navigationTitle("")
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
                        placeholder: "Search",
                        onSubmit: {
                            isSearchFocused = false
                            searchSubmitTrigger &+= 1
                        }
                    )
                    .frame(maxWidth: .infinity)
                }

                ToolbarItem(placement: .topBarTrailing) {
                    if isShowingSearch {
                        Button("Cancel", systemImage: "xmark") {
                            dismissSearch()
                        }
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
                    ContinueWatchingListView()
                }
            }
            .navigationDestination(for: DiscoverCatalogOption.self) { option in
                let seedItems = store.boardRails.first { rail in
                    store.catalogOption(for: rail)?.id == option.id
                }?.items ?? []
                CatalogGridView(option: option, initialItems: seedItems)
            }
            .onAppear {
                activatePendingSearchIfNeeded()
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

    // MARK: - Board Content

    private var boardContent: some View {
        ScrollView(.vertical, showsIndicators: false) {
            LazyVStack(alignment: .leading, spacing: 26) {
                if let error = store.boardError {
                    boardErrorBanner(error)
                        .padding(.horizontal, 16)
                }

                if !continueWatchingEntries.isEmpty {
                    continueWatchingSection
                }

                if store.isLoadingBoard && store.boardRails.isEmpty {
                    skeletonRailsSection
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

    // MARK: - Continue Watching

    private var continueWatchingSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Text("Continue Watching")
                    .font(.title2.bold())
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer(minLength: 8)

                NavigationLink(value: HomeRoute.continueWatching) {
                    seeAllLabel
                }
                .nativeGlassButton()
                .controlSize(.small)
            }
            .padding(.horizontal, 16)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: Self.boardPosterSpacing) {
                    ForEach(continueWatchingEntries) { entry in
                        let progress: Double? = {
                            guard entry.durationSeconds.isFinite, entry.durationSeconds > 0 else { return nil }
                            return min(max(entry.progress, 0.02), 0.99)
                        }()

                        NavigationLink(value: DetailTarget(meta: entry.meta, initialEpisodeId: entry.videoId)) {
                            PosterCard(
                                meta: entry.meta,
                                width: Self.boardPosterWidth,
                                showWatchedBadge: entry.watched || store.isMediaWatched(entry.meta),
                                progress: progress,
                                showTitle: false
                            )
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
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

    // MARK: - Catalog Shelves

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
                    .nativeGlassButton()
                    .controlSize(.small)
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
                            NavigationLink(value: meta) {
                                PosterCard(
                                    meta: meta,
                                    width: Self.boardPosterWidth,
                                    showWatchedBadge: store.isMediaWatched(meta),
                                    showTitle: false
                                )
                            }
                            .buttonStyle(.plain)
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
                .font(.caption.weight(.semibold))
        }
        .foregroundStyle(.primary)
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
                    Text(isRetrying ? "Retrying" : "Retry")
                        .font(.system(size: 12, weight: .semibold))
                }
                .foregroundStyle(LumenfinTheme.fgPrimary)
            }
            .nativeGlassButton()
            .disabled(isRetrying)
        }
        .padding(14)
        .groupedCard(cornerRadius: 14)
    }

    // MARK: - Error, Skeleton & Empty States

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

            Button {
                Task {
                    await store.refreshBoard()
                }
            } label: {
                Text("Retry")
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
            }
            .nativeGlassButton()
        }
        .padding(14)
        .groupedCard(cornerRadius: 14)
    }

    private var skeletonRailsSection: some View {
        VStack(alignment: .leading, spacing: 26) {
            ForEach(0..<3, id: \.self) { _ in
                VStack(alignment: .leading, spacing: 12) {
                    SkeletonBlock(width: 180, height: 22, cornerRadius: 6)
                        .padding(.horizontal, 16)

                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: Self.boardPosterSpacing) {
                            ForEach(0..<4, id: \.self) { _ in
                                SkeletonBlock(width: Self.boardPosterWidth, height: 173, cornerRadius: 12)
                            }
                        }
                        .padding(.horizontal, 16)
                    }
                }
            }
        }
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
                        await store.installAddon(from: StremioClient.defaultCinemetaManifestURL)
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
                            .font(.system(size: 14, weight: .semibold))
                    }
                    .foregroundStyle(Color.white)
                    .frame(maxWidth: .infinity)
                }
                .nativeGlassButton(prominent: true)
                .disabled(isInstallingCinemeta)

                HStack(spacing: 10) {
                    Button {
                        router.openSettings()
                    } label: {
                        Text("Browse Add-ons")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .frame(maxWidth: .infinity)
                    }
                    .nativeGlassButton()

                    Button {
                        Task {
                            await store.refreshBoard()
                        }
                    } label: {
                        Text("Refresh Board")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .frame(maxWidth: .infinity)
                    }
                    .nativeGlassButton()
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

    @Environment(AppStore.self) private var store

    private let columns: [GridItem] = [
        GridItem(.flexible(), spacing: 10),
        GridItem(.flexible(), spacing: 10),
        GridItem(.flexible(), spacing: 10)
    ]

    public init() {}

    private var entries: [WatchHistoryEntry] {
        store.continueWatchingEntries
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
                    LazyVGrid(columns: columns, alignment: .leading, spacing: 12) {
                        ForEach(entries) { entry in
                            let progress: Double? = {
                                guard entry.durationSeconds.isFinite, entry.durationSeconds > 0 else { return nil }
                                return min(max(entry.progress, 0.02), 0.99)
                            }()

                            NavigationLink(value: EpisodeTarget(meta: entry.meta, initialEpisodeId: entry.videoId)) {
                                PosterCard(
                                    meta: entry.meta,
                                    showWatchedBadge: entry.watched || store.isMediaWatched(entry.meta),
                                    progress: progress,
                                    showTitle: false
                                )
                            }
                            .buttonStyle(.plain)
                            .contextMenu {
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
        .navigationTitle("Continue Watching")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .toolbarColorScheme(.dark, for: .navigationBar)
        .navigationDestination(for: EpisodeTarget.self) { target in
            DetailView(meta: target.meta, initialEpisodeId: target.initialEpisodeId)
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

private struct SkeletonBlock: View {
    let width: CGFloat
    let height: CGFloat
    let cornerRadius: CGFloat

    @State private var isPulsing = false

    var body: some View {
        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
            .fill(LumenfinTheme.surface)
            .frame(width: width, height: height)
            .opacity(isPulsing ? 0.45 : 0.95)
            .onAppear {
                withAnimation(.easeInOut(duration: 1.0).repeatForever(autoreverses: true)) {
                    isPulsing = true
                }
            }
    }
}
