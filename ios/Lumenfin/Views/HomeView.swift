import SwiftUI

public struct HomeView: View {
    @Environment(AppStore.self) private var store

    public init() {}

    public var body: some View {
        NavigationStack {
            ZStack {
                LumenfinTheme.pageBackground
                    .ignoresSafeArea()

                ScrollView(.vertical, showsIndicators: false) {
                    LazyVStack(alignment: .leading, spacing: 26) {
                        heroSection

                        if let error = store.boardError {
                            boardErrorBanner(error)
                                .padding(.horizontal, 16)
                        }

                        if !store.history.isEmpty {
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
                    .padding(.bottom, 100)
                }
                .ignoresSafeArea(edges: .top)
                .refreshable {
                    await store.refreshBoard()
                }
            }
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: MediaMeta.self) { meta in
                DetailView(meta: meta)
            }
            .navigationDestination(for: DiscoverCatalogOption.self) { option in
                let seedItems = store.boardRails.first { rail in
                    store.catalogOption(for: rail)?.id == option.id
                }?.items ?? []
                CatalogGridView(option: option, initialItems: seedItems)
            }
        }
    }

    @ViewBuilder
    private func boardCatalogRail(_ rail: CatalogRail) -> some View {
        if let option = store.catalogOption(for: rail) {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 8) {
                    Text(rail.title)
                        .font(.system(size: 18, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)

                    Text("\(rail.items.count)")
                        .font(.system(size: 11, weight: .semibold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(
                            Capsule(style: .continuous)
                                .fill(LumenfinTheme.surface)
                                .overlay(
                                    Capsule(style: .continuous)
                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                )
                        )

                    Spacer(minLength: 8)

                    NavigationLink(value: option) {
                        HStack(spacing: 4) {
                            Text("See All")
                                .font(.system(size: 12.5, weight: .semibold))
                            Image(systemName: "chevron.right")
                                .font(.system(size: 10.5, weight: .bold))
                        }
                        .foregroundStyle(LumenfinTheme.accent)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(
                            Capsule(style: .continuous)
                                .fill(LumenfinTheme.accentSoft)
                                .overlay(
                                    Capsule(style: .continuous)
                                        .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                                )
                        )
                    }
                    .buttonStyle(.plain)
                }
                .padding(.horizontal, 16)

                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(alignment: .top, spacing: 14) {
                        ForEach(rail.items) { meta in
                            NavigationLink(value: meta) {
                                PosterCard(meta: meta, width: 124)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 16)
                }
            }
        } else {
            PosterRail(title: rail.title, items: rail.items)
        }
    }

    @ViewBuilder
    private var heroSection: some View {
        if let featured = store.featuredMeta {
            featuredHero(featured)
        } else if store.isLoadingBoard {
            heroSkeleton
        } else {
            compactBrandHeader
        }
    }

    private func featuredHero(_ featured: MediaMeta) -> some View {
        let inLibrary = store.isInLibrary(featured)
        let artworkURL = featured.background ?? featured.poster
        let genres = Array(featured.genres.prefix(3))

        return ZStack(alignment: .bottomLeading) {
            Color.clear
                .frame(height: 420)
                .overlay {
                    heroArtwork(url: artworkURL)
                }
                .overlay(alignment: .top) {
                    LumenfinTheme.heroTopScrim
                        .frame(height: 130)
                }
                .overlay(alignment: .bottom) {
                    LumenfinTheme.heroBottomScrim
                        .frame(height: 310)
                }
                .clipped()

            VStack(alignment: .leading, spacing: 0) {
                brandMark
                    .padding(.top, 56)

                Spacer(minLength: 0)

                VStack(alignment: .leading, spacing: 10) {
                    heroMetadataRow(featured: featured, genres: genres)

                    Text(featured.name)
                        .font(.system(size: 30, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)

                    if let description = featured.description?.trimmingCharacters(in: .whitespacesAndNewlines),
                       !description.isEmpty {
                        Text(description)
                            .font(.system(size: 13.5, weight: .regular))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                    }

                    HStack(spacing: 12) {
                        NavigationLink(value: featured) {
                            HStack(spacing: 7) {
                                Image(systemName: "play.fill")
                                    .font(.system(size: 13, weight: .bold))
                                Text("Watch Now")
                                    .font(.system(size: 14, weight: .semibold))
                            }
                            .foregroundStyle(Color.white)
                            .padding(.horizontal, 20)
                            .padding(.vertical, 11)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(LumenfinTheme.action)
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
                            HStack(spacing: 7) {
                                Image(systemName: inLibrary ? "checkmark" : "plus")
                                    .font(.system(size: 13, weight: .bold))
                                Text(inLibrary ? "In Library" : "Library")
                                    .font(.system(size: 14, weight: .semibold))
                            }
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 18)
                            .padding(.vertical, 11)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(inLibrary ? AnyShapeStyle(LumenfinTheme.accentSoft) : AnyShapeStyle(LumenfinTheme.glassNavGradient))
                                    .overlay(
                                        Capsule(style: .continuous)
                                            .strokeBorder(
                                                inLibrary ? LumenfinTheme.accentBorder : LumenfinTheme.borderGlass,
                                                lineWidth: 1
                                            )
                                    )
                            )
                        }
                        .buttonStyle(.plain)

                        Spacer(minLength: 0)
                    }
                    .padding(.top, 4)
                }
                .padding(.bottom, 16)
            }
            .padding(.horizontal, 16)
            .frame(height: 420)
        }
        .frame(height: 420)
    }

    @ViewBuilder
    private func heroArtwork(url: URL?) -> some View {
        if let url {
            AsyncImage(url: url, transaction: Transaction(animation: .easeInOut(duration: 0.25))) { phase in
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

    private func heroMetadataRow(featured: MediaMeta, genres: [String]) -> some View {
        HStack(spacing: 8) {
            if let rating = featured.rating?.trimmingCharacters(in: .whitespacesAndNewlines),
               !rating.isEmpty {
                HStack(spacing: 4) {
                    Image(systemName: "star.fill")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(LumenfinTheme.imdbGold)
                    Text(rating)
                        .font(.system(size: 11.5, weight: .bold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.overlayBadge)
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(LumenfinTheme.imdbGold.opacity(0.35), lineWidth: 1)
                        )
                )
            }

            if let year = featured.year?.trimmingCharacters(in: .whitespacesAndNewlines),
               !year.isEmpty {
                Text(year)
                    .font(.system(size: 12, weight: .semibold).monospacedDigit())
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }

            if !genres.isEmpty {
                Text("·")
                    .font(.system(size: 12, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgTertiary)

                Text(genres.joined(separator: " · "))
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .lineLimit(1)
            }
        }
    }

    private var brandMark: some View {
        HStack(spacing: 8) {
            ZStack {
                RoundedRectangle(cornerRadius: 8, style: .continuous)
                    .fill(LumenfinTheme.glassNavGradient)
                    .frame(width: 28, height: 28)
                    .overlay(
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                    )

                Image(systemName: "sparkles.tv.fill")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)
            }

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
    }

    private var compactBrandHeader: some View {
        HStack {
            brandMark
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.top, 58)
    }

    private var continueWatchingSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Text("Continue Watching")
                    .font(.system(size: 18, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Text("\(store.history.count)")
                    .font(.system(size: 11, weight: .semibold).monospacedDigit())
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )

                Spacer(minLength: 0)
            }
            .padding(.horizontal, 16)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 14) {
                    ForEach(store.history) { entry in
                        NavigationLink(value: entry.meta) {
                            ContinueWatchingCard(entry: entry)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 16)
            }
        }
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
                .frame(height: 420)
                .overlay(alignment: .bottom) {
                    LumenfinTheme.heroBottomScrim
                        .frame(height: 280)
                }

            VStack(alignment: .leading, spacing: 0) {
                brandMark
                    .padding(.top, 56)

                Spacer(minLength: 0)

                VStack(alignment: .leading, spacing: 12) {
                    SkeletonBlock(width: 150, height: 18, cornerRadius: 9)
                    SkeletonBlock(width: 240, height: 32, cornerRadius: 8)
                    SkeletonBlock(width: 300, height: 14, cornerRadius: 6)
                    SkeletonBlock(width: 220, height: 14, cornerRadius: 6)

                    HStack(spacing: 12) {
                        SkeletonBlock(width: 128, height: 40, cornerRadius: 20)
                        SkeletonBlock(width: 112, height: 40, cornerRadius: 20)
                    }
                    .padding(.top, 4)
                }
                .padding(.bottom, 16)
            }
            .padding(.horizontal, 16)
            .frame(height: 420)
        }
        .frame(height: 420)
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
        VStack(spacing: 12) {
            Image(systemName: "film.stack")
                .font(.system(size: 30, weight: .light))
                .foregroundStyle(LumenfinTheme.fgTertiary)

            Text("No Catalogs Yet")
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("Install catalog add-ons or pull down to refresh your board.")
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)

            Button {
                Task {
                    await store.refreshBoard()
                }
            } label: {
                Text("Refresh Board")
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
        .padding(.vertical, 36)
        .padding(.horizontal, 20)
        .lumenfinGlassCard(cornerRadius: 18)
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
