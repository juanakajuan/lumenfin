import SwiftUI

public struct HomeView: View {
    private enum HomeRoute: Hashable {
        case continueWatching
    }

    private struct DetailTarget: Hashable {
        let meta: MediaMeta
        let initialEpisodeId: String?
    }

    private struct SpotlightTimerKey: Hashable {
        let index: Int
        let tick: Int
        let autoplay: Bool
        let count: Int
        let show: Bool
    }

    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router
    @Environment(\.openURL) private var openURL

    @State private var spotlightIndex: Int = 0
    @State private var spotlightTick: Int = 0
    @State private var kenBurnsActive: Bool = false
    @State private var shelfOverrides: [String: [MediaMeta]] = [:]
    @State private var shelfErrors: [String: String] = [:]
    @State private var retryingShelves: Set<String> = []
    @State private var isInstallingCinemeta: Bool = false

    public init() {}

    private var shouldAnimateSpotlight: Bool {
        store.showSpotlight && store.activePlayback == nil
    }

    private var spotlightItems: [MediaMeta] {
        guard store.showSpotlight else { return [] }
        var seen = Set<String>()
        var withBackdrop: [MediaMeta] = []
        var withoutBackdrop: [MediaMeta] = []

        for rail in store.boardRails {
            for meta in rail.items {
                let key = "\(meta.kind)::\(meta.id)"
                guard seen.insert(key).inserted else { continue }
                if meta.background != nil {
                    withBackdrop.append(meta)
                } else if meta.poster != nil {
                    withoutBackdrop.append(meta)
                }
            }
        }

        let ordered = withBackdrop + withoutBackdrop
        if ordered.isEmpty, let fallback = store.featuredMeta {
            return [fallback]
        }
        return Array(ordered.prefix(6))
    }

    private var activeSpotlightIndex: Int {
        guard !spotlightItems.isEmpty else { return 0 }
        return spotlightIndex % spotlightItems.count
    }

    private var activeSpotlightMeta: MediaMeta? {
        guard !spotlightItems.isEmpty else { return nil }
        return spotlightItems[activeSpotlightIndex]
    }

    private var continueWatchingEntries: [WatchHistoryEntry] {
        store.continueWatchingEntries
    }

    public var body: some View {
        NavigationStack {
            ZStack {
                LumenfinTheme.pageBackgroundGradient
                    .ignoresSafeArea()

                ScrollView(.vertical, showsIndicators: false) {
                    LazyVStack(alignment: .leading, spacing: 26) {
                        heroOrTopHeader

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
                    .padding(.bottom, 104)
                }
                .ignoresSafeArea(edges: store.showSpotlight && (activeSpotlightMeta != nil || store.isLoadingBoard) ? .top : [])
                .refreshable {
                    shelfOverrides = [:]
                    shelfErrors = [:]
                    await store.refreshBoard()
                }
            }
            .toolbar(.hidden, for: .navigationBar)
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
            .task(id: SpotlightTimerKey(
                index: activeSpotlightIndex,
                tick: spotlightTick,
                autoplay: store.spotlightAutoplay,
                count: spotlightItems.count,
                show: shouldAnimateSpotlight
            )) {
                guard shouldAnimateSpotlight, !spotlightItems.isEmpty else {
                    kenBurnsActive = false
                    return
                }
                kenBurnsActive = false
                withAnimation(.linear(duration: 8.0)) {
                    kenBurnsActive = true
                }
                guard store.spotlightAutoplay, spotlightItems.count > 1 else { return }
                do {
                    try await Task.sleep(for: .seconds(8))
                } catch {
                    return
                }
                guard !Task.isCancelled, !spotlightItems.isEmpty else { return }
                withAnimation(.easeInOut(duration: 0.5)) {
                    spotlightIndex = (activeSpotlightIndex + 1) % spotlightItems.count
                }
            }
            .onChange(of: spotlightItems.count) { _, newCount in
                if newCount == 0 {
                    spotlightIndex = 0
                } else if spotlightIndex >= newCount {
                    spotlightIndex = 0
                }
            }
        }
    }

    // MARK: - Top Bar & Spotlight Hero

    @ViewBuilder
    private var heroOrTopHeader: some View {
        if !store.showSpotlight {
            topNavigationBar
                .padding(.horizontal, 16)
                .padding(.top, 12)
        } else if let featured = activeSpotlightMeta {
            spotlightHero(featured)
        } else if store.isLoadingBoard {
            heroSkeleton
        } else {
            topNavigationBar
                .padding(.horizontal, 16)
                .padding(.top, 12)
        }
    }

    private var topNavigationBar: some View {
        HStack(spacing: 10) {
            HStack(spacing: 8) {
                LumenfinBrandMark(size: 20)

                Text("Lumenfin")
                    .font(.system(size: 18, weight: .bold, design: .rounded))
                    .tracking(-0.2)
                    .foregroundStyle(LumenfinTheme.fgPrimary)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(
                Capsule(style: .continuous)
                    .fill(LumenfinTheme.overlayPanel)
                    .overlay(
                        Capsule(style: .continuous)
                            .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                    )
            )

            Spacer(minLength: 8)

            ProfileMenuButton()
        }
    }

    private func spotlightHero(_ featured: MediaMeta) -> some View {
        let inLibrary = store.isInLibrary(featured)
        let artworkURL = featured.background ?? featured.poster
        let genres = Array(featured.genres.prefix(3))
        let count = spotlightItems.count
        let currentIdx = activeSpotlightIndex

        return ZStack(alignment: .bottomLeading) {
            Color.clear
                .frame(height: 468)
                .overlay {
                    ZStack {
                        heroArtwork(url: artworkURL)
                            .id(featured.id)
                            .scaleEffect(kenBurnsActive ? 1.0 : 1.06)
                            .transition(.opacity)
                    }
                    .animation(.easeInOut(duration: 0.5), value: featured.id)
                }
                .overlay(alignment: .top) {
                    LumenfinTheme.heroTopScrim
                        .frame(height: 140)
                }
                .overlay(alignment: .bottom) {
                    LumenfinTheme.heroBottomScrim
                        .frame(height: 340)
                }
                .clipped()

            VStack(alignment: .leading, spacing: 0) {
                topNavigationBar
                    .padding(.top, 56)

                Spacer(minLength: 0)

                VStack(alignment: .leading, spacing: 10) {
                    spotlightTitleOrLogo(featured)

                    spotlightFactsRow(featured: featured, genres: genres)

                    if let description = featured.description?.trimmingCharacters(in: .whitespacesAndNewlines),
                       !description.isEmpty {
                        Text(description)
                            .font(.system(size: 13.5, weight: .regular))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(3)
                            .multilineTextAlignment(.leading)
                    }

                    HStack(spacing: 10) {
                        NavigationLink(value: featured) {
                            HStack(spacing: 7) {
                                Image(systemName: "play.fill")
                                    .font(.system(size: 13, weight: .bold))
                                Text("Watch")
                                    .font(.system(size: 14, weight: .semibold))
                            }
                            .foregroundStyle(Color.white)
                            .padding(.horizontal, 22)
                            .frame(height: 44)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(LumenfinTheme.accent)
                                    .overlay(
                                        Capsule(style: .continuous)
                                            .strokeBorder(Color.white.opacity(0.18), lineWidth: 1)
                                    )
                            )
                        }
                        .buttonStyle(.plain)

                        Button {
                            store.toggleLibrary(featured)
                        } label: {
                            ZStack(alignment: .bottomTrailing) {
                                Circle()
                                    .fill(inLibrary ? AnyShapeStyle(LumenfinTheme.accentSoft) : AnyShapeStyle(LumenfinTheme.glassNavGradient))
                                    .frame(width: 44, height: 44)
                                    .overlay(
                                        Circle()
                                            .strokeBorder(
                                                inLibrary ? LumenfinTheme.accentBorder : LumenfinTheme.borderGlass,
                                                lineWidth: 1
                                            )
                                    )
                                    .overlay {
                                        Image(systemName: inLibrary ? "bookmark.fill" : "plus")
                                            .font(.system(size: 15, weight: .semibold))
                                            .foregroundStyle(LumenfinTheme.fgPrimary)
                                    }

                                if inLibrary {
                                    Circle()
                                        .fill(LumenfinTheme.accent)
                                        .frame(width: 16, height: 16)
                                        .overlay {
                                            Image(systemName: "checkmark")
                                                .font(.system(size: 9, weight: .bold))
                                                .foregroundStyle(Color.white)
                                        }
                                        .offset(x: 2, y: 2)
                                }
                            }
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(inLibrary ? "Remove from Library" : "Add to Library")

                        if let trailerURL = featured.trailer {
                            Button {
                                openURL(trailerURL)
                            } label: {
                                Circle()
                                    .fill(LumenfinTheme.glassNavGradient)
                                    .frame(width: 44, height: 44)
                                    .overlay(
                                        Circle()
                                            .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                                    )
                                    .overlay {
                                        Image(systemName: "film")
                                            .font(.system(size: 15, weight: .semibold))
                                            .foregroundStyle(LumenfinTheme.fgPrimary)
                                    }
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("Watch Trailer")
                        }

                        Spacer(minLength: 0)
                    }
                    .padding(.top, 2)

                    if count > 1 {
                        spotlightControlsRow(count: count, currentIndex: currentIdx)
                            .padding(.top, 4)
                    }
                }
                .padding(.bottom, 16)
            }
            .padding(.horizontal, 16)
            .frame(height: 468)
        }
        .frame(height: 468)
    }

    @ViewBuilder
    private func spotlightTitleOrLogo(_ featured: MediaMeta) -> some View {
        if let logoURL = featured.logo {
            AsyncImage(url: logoURL, transaction: Transaction(animation: .easeInOut(duration: 0.2))) { phase in
                switch phase {
                case let .success(image):
                    image
                        .resizable()
                        .scaledToFit()
                        .frame(maxWidth: 280, maxHeight: 72, alignment: .leading)
                case .empty, .failure:
                    spotlightFallbackTitle(featured.name)
                @unknown default:
                    spotlightFallbackTitle(featured.name)
                }
            }
        } else {
            spotlightFallbackTitle(featured.name)
        }
    }

    private func spotlightFallbackTitle(_ title: String) -> some View {
        Text(title)
            .font(.system(size: 30, weight: .bold))
            .foregroundStyle(LumenfinTheme.fgPrimary)
            .lineLimit(2)
            .multilineTextAlignment(.leading)
    }

    private func spotlightFactsRow(featured: MediaMeta, genres: [String]) -> some View {
        HStack(spacing: 8) {
            if let year = featured.year?.trimmingCharacters(in: .whitespacesAndNewlines),
               !year.isEmpty {
                Text(year)
                    .font(.system(size: 12.5, weight: .semibold).monospacedDigit())
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }

            if let runtime = featured.runtime?.trimmingCharacters(in: .whitespacesAndNewlines),
               !runtime.isEmpty {
                Text(runtime)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }

            if let rating = featured.rating?.trimmingCharacters(in: .whitespacesAndNewlines),
               !rating.isEmpty {
                IMDbBadge(rating: rating)
            }

            if !genres.isEmpty {
                Text(genres.joined(separator: ", "))
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .lineLimit(1)
            }
        }
    }

    private func spotlightControlsRow(count: Int, currentIndex: Int) -> some View {
        HStack(spacing: 8) {
            HStack(spacing: 6) {
                ForEach(0..<count, id: \.self) { idx in
                    let isActive = idx == currentIndex
                    Button {
                        jumpSpotlight(to: idx)
                    } label: {
                        Capsule(style: .continuous)
                            .fill(isActive ? LumenfinTheme.accent : Color.white.opacity(0.32))
                            .frame(width: isActive ? 24 : 7, height: 5)
                            .animation(.snappy(duration: 0.25), value: currentIndex)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Spotlight item \(idx + 1)")
                }
            }

            Spacer(minLength: 8)

            HStack(spacing: 6) {
                spotlightControlCircle(systemImage: "chevron.left", label: "Previous Spotlight") {
                    let prev = (currentIndex - 1 + count) % count
                    jumpSpotlight(to: prev)
                }

                spotlightControlCircle(systemImage: "chevron.right", label: "Next Spotlight") {
                    let next = (currentIndex + 1) % count
                    jumpSpotlight(to: next)
                }

                spotlightControlCircle(
                    systemImage: store.spotlightAutoplay ? "pause.fill" : "play.fill",
                    label: store.spotlightAutoplay ? "Pause Spotlight Autoplay" : "Resume Spotlight Autoplay"
                ) {
                    store.spotlightAutoplay.toggle()
                    spotlightTick &+= 1
                }
            }
        }
    }

    private func spotlightControlCircle(
        systemImage: String,
        label: String,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Circle()
                .fill(LumenfinTheme.overlayPanel)
                .frame(width: 30, height: 30)
                .overlay(
                    Circle()
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .overlay {
                    Image(systemName: systemImage)
                        .font(.system(size: 11, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }

    private func jumpSpotlight(to index: Int) {
        withAnimation(.easeInOut(duration: 0.45)) {
            spotlightIndex = index
        }
        spotlightTick &+= 1
    }

    @ViewBuilder
    private func heroArtwork(url: URL?) -> some View {
        if let url {
            AsyncImage(url: url, transaction: Transaction(animation: .easeInOut(duration: 0.3))) { phase in
                switch phase {
                case let .success(image):
                    image
                        .resizable()
                        .scaledToFill()
                case .empty, .failure:
                    LumenfinTheme.bgElevated
                @unknown default:
                    LumenfinTheme.bgElevated
                }
            }
        } else {
            LumenfinTheme.bgElevated
        }
    }

    // MARK: - Continue Watching

    private var continueWatchingSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Text("Continue Watching")
                    .font(.system(size: 18, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer(minLength: 8)

                NavigationLink(value: HomeRoute.continueWatching) {
                    seeAllPillLabel
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, 16)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 14) {
                    ForEach(continueWatchingEntries) { entry in
                        NavigationLink(value: DetailTarget(meta: entry.meta, initialEpisodeId: entry.videoId)) {
                            ContinueWatchingCard(
                                entry: entry,
                                onDismiss: {
                                    store.dismissContinueWatching(entry: entry)
                                }
                            )
                        }
                        .buttonStyle(.plain)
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
                    .font(.system(size: 18, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                Spacer(minLength: 8)

                if let option {
                    NavigationLink(value: option) {
                        seeAllPillLabel
                    }
                    .buttonStyle(.plain)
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
                    LazyHStack(alignment: .top, spacing: 14) {
                        ForEach(items) { meta in
                            NavigationLink(value: meta) {
                                PosterCard(
                                    meta: meta,
                                    width: 124,
                                    showWatchedBadge: store.isMediaWatched(meta)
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

    private var seeAllPillLabel: some View {
        HStack(spacing: 4) {
            Text("See All")
                .font(.system(size: 12.5, weight: .semibold))
            Image(systemName: "chevron.right")
                .font(.system(size: 10.5, weight: .bold))
        }
        .foregroundStyle(LumenfinTheme.fgSecondary)
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(
            Capsule(style: .continuous)
                .fill(LumenfinTheme.surface)
                .overlay(
                    Capsule(style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private func formattedShelfTitle(rail: CatalogRail, option: DiscoverCatalogOption?) -> String {
        let kindLabel = Self.normalizedKindLabel(rail.kind)
        if let option {
            let trimmed = option.displayTitle.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                return "\(trimmed) - \(kindLabel)"
            }
        }
        let cleaned = rail.title.replacingOccurrences(of: " · ", with: " - ")
        if cleaned.contains(" - ") {
            return cleaned
        }
        return "\(cleaned) - \(kindLabel)"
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
            .disabled(isRetrying)
        }
        .padding(14)
        .lumenfinGlassCard(cornerRadius: 14)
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
                    .padding(.horizontal, 12)
                    .padding(.vertical, 7)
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

    private var heroSkeleton: some View {
        ZStack(alignment: .bottomLeading) {
            LumenfinTheme.cardBg
                .frame(height: 468)
                .overlay(alignment: .bottom) {
                    LumenfinTheme.heroBottomScrim
                        .frame(height: 300)
                }

            VStack(alignment: .leading, spacing: 0) {
                topNavigationBar
                    .padding(.top, 56)

                Spacer(minLength: 0)

                VStack(alignment: .leading, spacing: 12) {
                    SkeletonBlock(width: 220, height: 34, cornerRadius: 8)
                    SkeletonBlock(width: 170, height: 18, cornerRadius: 9)
                    SkeletonBlock(width: 300, height: 14, cornerRadius: 6)
                    SkeletonBlock(width: 230, height: 14, cornerRadius: 6)

                    HStack(spacing: 12) {
                        SkeletonBlock(width: 112, height: 44, cornerRadius: 22)
                        SkeletonBlock(width: 44, height: 44, cornerRadius: 22)
                    }
                    .padding(.top, 4)
                }
                .padding(.bottom, 16)
            }
            .padding(.horizontal, 16)
            .frame(height: 468)
        }
        .frame(height: 468)
    }

    private var skeletonRailsSection: some View {
        VStack(alignment: .leading, spacing: 26) {
            ForEach(0..<2, id: \.self) { _ in
                VStack(alignment: .leading, spacing: 12) {
                    SkeletonBlock(width: 164, height: 20, cornerRadius: 6)
                        .padding(.horizontal, 16)

                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 14) {
                            ForEach(0..<4, id: \.self) { _ in
                                VStack(alignment: .leading, spacing: 8) {
                                    SkeletonBlock(width: 124, height: 186, cornerRadius: 12)
                                    SkeletonBlock(width: 102, height: 12, cornerRadius: 4)
                                    SkeletonBlock(width: 68, height: 10, cornerRadius: 4)
                                }
                            }
                        }
                        .padding(.horizontal, 16)
                    }
                }
            }
        }
    }

    private var emptyBoardState: some View {
        VStack(spacing: 14) {
            ZStack {
                Circle()
                    .fill(LumenfinTheme.accentSoft)
                    .frame(width: 56, height: 56)
                    .overlay(
                        Circle()
                            .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                    )

                Image(systemName: "film.stack")
                    .font(.system(size: 22, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)
            }

            Text("No Catalogs Yet")
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("Install Cinemeta or add catalog add-ons to populate your board.")
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)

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
                    .padding(.vertical, 11)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.accent)
                    )
                }
                .buttonStyle(.plain)
                .disabled(isInstallingCinemeta)

                HStack(spacing: 10) {
                    Button {
                        router.openSettings()
                    } label: {
                        Text("Browse Add-ons")
                            .font(.system(size: 13, weight: .semibold))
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

                    Button {
                        Task {
                            await store.refreshBoard()
                        }
                    } label: {
                        Text("Refresh Board")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 10)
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
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 32)
        .padding(.horizontal, 20)
        .lumenfinGlassCard(cornerRadius: 18)
    }
}

public struct ContinueWatchingListView: View {
    private struct EpisodeTarget: Hashable {
        let meta: MediaMeta
        let initialEpisodeId: String?
    }

    @Environment(AppStore.self) private var store

    private let columns: [GridItem] = [
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12)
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
                VStack(spacing: 12) {
                    Image(systemName: "play.tv")
                        .font(.system(size: 30, weight: .light))
                        .foregroundStyle(LumenfinTheme.fgTertiary)

                    Text("Nothing in Progress")
                        .font(.system(size: 17, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Text("Movies and episodes you start watching will appear here.")
                        .font(.system(size: 13.5))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .multilineTextAlignment(.center)
                }
                .padding(.horizontal, 24)
            } else {
                ScrollView(.vertical, showsIndicators: false) {
                    LazyVGrid(columns: columns, alignment: .leading, spacing: 16) {
                        ForEach(entries) { entry in
                            NavigationLink(value: EpisodeTarget(meta: entry.meta, initialEpisodeId: entry.videoId)) {
                                ContinueWatchingGridTile(entry: entry) {
                                    store.dismissContinueWatching(entry: entry)
                                }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 14)
                    .padding(.bottom, 100)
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

private struct ContinueWatchingGridTile: View {
    let entry: WatchHistoryEntry
    let onDismiss: () -> Void

    private var artworkURL: URL? {
        entry.meta.background ?? entry.meta.poster
    }

    private var clampedProgress: Double {
        min(max(entry.progress, 0), 1)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            ZStack(alignment: .bottomLeading) {
                Color.clear
                    .aspectRatio(16.0 / 9.0, contentMode: .fit)
                    .overlay {
                        if let url = artworkURL {
                            AsyncImage(url: url, transaction: Transaction(animation: .easeInOut(duration: 0.2))) { phase in
                                switch phase {
                                case let .success(image):
                                    image
                                        .resizable()
                                        .scaledToFill()
                                case .empty, .failure:
                                    placeholder
                                @unknown default:
                                    placeholder
                                }
                            }
                        } else {
                            placeholder
                        }
                    }
                    .overlay {
                        LumenfinTheme.thumbScrim
                    }
                    .overlay(alignment: .topTrailing) {
                        Button(action: onDismiss) {
                            Image(systemName: "xmark")
                                .font(.system(size: 10, weight: .bold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .frame(width: 26, height: 26)
                                .background(
                                    Circle()
                                        .fill(LumenfinTheme.overlayBadge)
                                        .overlay(
                                            Circle()
                                                .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                                        )
                                )
                        }
                        .buttonStyle(.plain)
                        .padding(7)
                        .accessibilityLabel("Dismiss \(entry.meta.name)")
                    }
                    .overlay(alignment: .bottom) {
                        GeometryReader { proxy in
                            ZStack(alignment: .leading) {
                                Capsule(style: .continuous)
                                    .fill(LumenfinTheme.progressTrack)

                                Capsule(style: .continuous)
                                    .fill(LumenfinTheme.accent)
                                    .frame(width: max(0, proxy.size.width * clampedProgress))
                            }
                        }
                        .frame(height: 3)
                        .padding(.horizontal, 8)
                        .padding(.bottom, 8)
                    }
            }
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
            }

            VStack(alignment: .leading, spacing: 2) {
                Text(entry.meta.name)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                Text(entry.subtitleLabel)
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .lineLimit(1)
            }
        }
        .contentShape(Rectangle())
    }

    private var placeholder: some View {
        ZStack {
            LumenfinTheme.cardBg
            Image(systemName: entry.meta.isSeries ? "tv" : "film")
                .font(.system(size: 20, weight: .light))
                .foregroundStyle(LumenfinTheme.fgMuted)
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
