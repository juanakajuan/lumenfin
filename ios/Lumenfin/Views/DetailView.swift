import SwiftUI

public struct DetailView: View {
    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router
    @Environment(\.openURL) private var openURL

    private let initialMeta: MediaMeta
    private let initialEpisodeId: String?

    private struct StreamPickerTarget: Identifiable, Hashable {
        let id = UUID()
        let meta: MediaMeta
        let episode: VideoEpisode?
    }

    @State private var fullMeta: MediaMeta
    @State private var isLoadingMeta = true
    @State private var metaLoadError: String?
    @State private var selectedSeason: Int?
    @State private var hasUserSelectedSeason = false
    @State private var isSynopsisExpanded = false
    @State private var episodeSearchQuery = ""
    @State private var streamPickerTarget: StreamPickerTarget?
    @State private var skeletonPulse = false

    public init(meta: MediaMeta, initialEpisodeId: String? = nil) {
        self.initialMeta = meta
        self.initialEpisodeId = initialEpisodeId
        self._fullMeta = State(initialValue: meta)
    }

    private var historyEntry: WatchHistoryEntry? {
        store.historyEntry(for: fullMeta)
    }

    private var inLibrary: Bool {
        store.isInLibrary(fullMeta)
    }

    private var isMediaWatched: Bool {
        store.isMediaWatched(fullMeta)
    }

    private var primaryEpisode: VideoEpisode? {
        guard fullMeta.isSeries else { return nil }

        if let initialEpisodeId,
           !initialEpisodeId.isEmpty,
           let matchedInitial = fullMeta.videos.first(where: { $0.id == initialEpisodeId })
        {
            return matchedInitial
        }

        if let history = historyEntry {
            if let match = fullMeta.videos.first(where: { $0.id == history.videoId }) {
                return match
            }
            if let season = history.season,
               let episodeNum = history.episode,
               let match = fullMeta.videos.first(where: { $0.season == season && $0.episode == episodeNum })
            {
                return match
            }
            return VideoEpisode(
                id: history.videoId,
                title: history.episodeTitle ?? "",
                season: history.season ?? 0,
                episode: history.episode ?? 0
            )
        }

        if let firstSeason = fullMeta.seasons.first,
           let firstEpisode = fullMeta.episodes(in: firstSeason).first
        {
            return firstEpisode
        }

        return fullMeta.videos.first
    }

    private var activeHistoryEntry: WatchHistoryEntry? {
        if fullMeta.isSeries {
            if let episode = primaryEpisode {
                return store.historyEntry(for: fullMeta, videoId: episode.id)
            }
            return historyEntry
        }
        return store.historyEntry(for: fullMeta, videoId: fullMeta.primaryVideoId) ?? historyEntry
    }

    private var canDirectResume: Bool {
        guard let entry = activeHistoryEntry,
              !entry.watched,
              entry.progress > 0,
              entry.lastStream?.url != nil
        else {
            return false
        }
        return true
    }

    private var primaryActionTitle: String {
        if let entry = activeHistoryEntry, !entry.watched, entry.progress > 0 {
            let remainingSuffix = remainingTimeSuffix(for: entry)
            if fullMeta.isSeries {
                let code = episodeCodeLabel(entry: entry, episode: primaryEpisode)
                if !code.isEmpty {
                    return remainingSuffix.isEmpty ? "Resume \(code)" : "Resume \(code) · \(remainingSuffix)"
                }
            }
            return remainingSuffix.isEmpty ? "Resume" : "Resume · \(remainingSuffix)"
        }

        guard fullMeta.isSeries else {
            return "Find Streams"
        }

        if let episode = primaryEpisode {
            let code = episode.shortCode
            return code.isEmpty ? "Watch Episode 1" : "Watch \(code)"
        }

        return "Watch S01E01"
    }

    private var activeSeason: Int? {
        if let selectedSeason, fullMeta.seasons.contains(selectedSeason) {
            return selectedSeason
        }
        if let initialEpisodeId,
           let targetSeason = fullMeta.videos.first(where: { $0.id == initialEpisodeId })?.season,
           fullMeta.seasons.contains(targetSeason)
        {
            return targetSeason
        }
        if let remembered = store.rememberedSeason(for: fullMeta.id)
            ?? store.rememberedSeason(for: initialMeta.id),
           fullMeta.seasons.contains(remembered)
        {
            return remembered
        }
        if let historySeason = historyEntry?.season, fullMeta.seasons.contains(historySeason) {
            return historySeason
        }
        return fullMeta.seasons.first
    }

    private var trimmedEpisodeQuery: String {
        episodeSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var displayedEpisodes: [VideoEpisode] {
        let query = trimmedEpisodeQuery
        if !query.isEmpty {
            return fullMeta.videos
                .filter { episode in
                    if episode.title.localizedCaseInsensitiveContains(query) {
                        return true
                    }
                    if !episode.shortCode.isEmpty && episode.shortCode.localizedCaseInsensitiveContains(query) {
                        return true
                    }
                    if let released = episode.released, released.localizedCaseInsensitiveContains(query) {
                        return true
                    }
                    return false
                }
                .sorted { lhs, rhs in
                    if lhs.season != rhs.season {
                        if lhs.season == 0 { return false }
                        if rhs.season == 0 { return true }
                        return lhs.season < rhs.season
                    }
                    return lhs.episode < rhs.episode
                }
        }

        guard let season = activeSeason else { return [] }
        return fullMeta.episodes(in: season)
    }

    private var shareURL: URL? {
        guard fullMeta.id.hasPrefix("tt") else { return nil }
        return URL(string: "https://www.imdb.com/title/\(fullMeta.id)/")
    }

    private var shareText: String {
        if let year = fullMeta.year, !year.isEmpty {
            return "\(fullMeta.name) (\(year))"
        }
        return fullMeta.name
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                heroSection

                VStack(alignment: .leading, spacing: 20) {
                    primaryActionBar

                    if let metaLoadError {
                        metaErrorBanner(message: metaLoadError)
                    }

                    if hasSynopsisOrCredits {
                        synopsisAndCreditsSection
                    }

                    if fullMeta.isSeries {
                        episodesSection
                    }
                }
                .padding(.horizontal, 16)
            }
            .padding(.bottom, 100)
        }
        .ignoresSafeArea(edges: .top)
        .background(LumenfinTheme.pageBackgroundGradient.ignoresSafeArea())
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(.hidden, for: .navigationBar)
        .preferredColorScheme(.dark)
        .sheet(item: $streamPickerTarget) { target in
            StreamPickerSheet(meta: target.meta, episode: target.episode)
        }
        .onAppear {
            applyDefaultSeason(for: fullMeta)
            withAnimation(.easeInOut(duration: 1.0).repeatForever(autoreverses: true)) {
                skeletonPulse = true
            }
        }
        .task(id: initialMeta.id) {
            await loadFullMeta()
        }
    }

    // MARK: - Hero

    private var heroSection: some View {
        ZStack(alignment: .bottomLeading) {
            Color.clear
                .frame(height: 340)
                .overlay {
                    heroBackdropImage
                }
                .clipped()

            LumenfinTheme.heroTopScrim
                .frame(height: 120)
                .frame(maxHeight: .infinity, alignment: .top)
                .allowsHitTesting(false)

            LumenfinTheme.heroBottomScrim
                .allowsHitTesting(false)

            heroForegroundContent
                .padding(.horizontal, 16)
                .padding(.bottom, 16)
        }
        .frame(height: 340)
    }

    @ViewBuilder
    private var heroBackdropImage: some View {
        if let url = fullMeta.background ?? fullMeta.poster {
            AsyncImage(url: url) { phase in
                switch phase {
                case .success(let image):
                    image
                        .resizable()
                        .scaledToFill()
                case .failure, .empty:
                    LumenfinTheme.bgElevated
                @unknown default:
                    LumenfinTheme.bgElevated
                }
            }
        } else {
            LumenfinTheme.bgElevated
        }
    }

    private var heroForegroundContent: some View {
        HStack(alignment: .bottom, spacing: 14) {
            if let posterURL = fullMeta.poster {
                AsyncImage(url: posterURL) { phase in
                    switch phase {
                    case .success(let image):
                        image
                            .resizable()
                            .scaledToFill()
                    case .failure, .empty:
                        posterPlaceholder
                    @unknown default:
                        posterPlaceholder
                    }
                }
                .frame(width: 86, height: 128)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.45), radius: 10, y: 4)
            }

            VStack(alignment: .leading, spacing: 8) {
                titleOrLogoView

                metadataPillsRow

                if !fullMeta.genres.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 6) {
                            ForEach(fullMeta.genres, id: \.self) { genre in
                                Button {
                                    router.openDiscover(kind: fullMeta.kind, genre: genre)
                                } label: {
                                    Text(genre)
                                        .font(.caption2.weight(.medium))
                                        .foregroundStyle(LumenfinTheme.fgSecondary)
                                        .padding(.horizontal, 9)
                                        .padding(.vertical, 4)
                                        .background(
                                            Capsule()
                                                .fill(LumenfinTheme.overlayBadge)
                                                .overlay(
                                                    Capsule()
                                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                                )
                                        )
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    @ViewBuilder
    private var titleOrLogoView: some View {
        if let logoURL = fullMeta.logo {
            AsyncImage(url: logoURL) { phase in
                switch phase {
                case .success(let image):
                    image
                        .resizable()
                        .scaledToFit()
                        .frame(maxWidth: 220, maxHeight: 54, alignment: .leading)
                case .failure, .empty:
                    titleText
                @unknown default:
                    titleText
                }
            }
        } else {
            titleText
        }
    }

    private var titleText: some View {
        Text(fullMeta.name)
            .font(.title2.weight(.bold))
            .foregroundStyle(LumenfinTheme.fgPrimary)
            .lineLimit(2)
            .multilineTextAlignment(.leading)
    }

    private var posterPlaceholder: some View {
        ZStack {
            LumenfinTheme.cardBg
            Image(systemName: "film")
                .font(.title3)
                .foregroundStyle(LumenfinTheme.fgMuted)
        }
    }

    private var metadataPillsRow: some View {
        HStack(spacing: 6) {
            if let rating = fullMeta.rating, !rating.isEmpty {
                IMDbBadge(rating: rating)
            }

            if let year = fullMeta.year, !year.isEmpty {
                metadataPill(year)
            }

            if let runtime = fullMeta.runtime, !runtime.isEmpty {
                metadataPill(runtime)
            }

            metadataPill(fullMeta.isSeries ? "Series" : "Movie")
        }
    }

    private func metadataPill(_ text: String) -> some View {
        Text(text)
            .font(.caption2.weight(.semibold))
            .foregroundStyle(LumenfinTheme.fgPrimary)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(
                Capsule()
                    .fill(LumenfinTheme.overlayBadge)
                    .overlay(
                        Capsule()
                            .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                    )
            )
    }

    // MARK: - Primary Action Bar

    private var primaryActionBar: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Button {
                    handlePrimaryPlay()
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "play.fill")
                            .font(.subheadline.weight(.bold))
                        Text(primaryActionTitle)
                            .font(.subheadline.weight(.bold))
                            .lineLimit(1)
                            .minimumScaleFactor(0.85)
                    }
                    .foregroundStyle(LumenfinTheme.pureBlack)
                    .frame(maxWidth: .infinity)
                    .frame(height: 48)
                    .padding(.horizontal, 12)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(LumenfinTheme.action)
                    )
                }
                .buttonStyle(.plain)

                Button {
                    store.toggleLibrary(fullMeta)
                } label: {
                    Image(systemName: inLibrary ? "bookmark.fill" : "bookmark")
                        .font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(inLibrary ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                        .frame(width: 48, height: 48)
                        .background(
                            RoundedRectangle(cornerRadius: 14, style: .continuous)
                                .fill(inLibrary ? LumenfinTheme.actionSoft : LumenfinTheme.surface)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                                        .strokeBorder(
                                            inLibrary ? LumenfinTheme.actionBorder : LumenfinTheme.borderGlass,
                                            lineWidth: 1
                                        )
                                )
                        )
                }
                .buttonStyle(.plain)
                .accessibilityLabel(inLibrary ? "Remove from Library" : "Add to Library")

                Button {
                    if fullMeta.isSeries {
                        store.markSeriesWatched(meta: fullMeta, watched: !isMediaWatched)
                    } else {
                        store.markWatched(meta: fullMeta, episode: nil, watched: !isMediaWatched)
                    }
                } label: {
                    Image(systemName: isMediaWatched ? "checkmark.circle.fill" : "checkmark.circle")
                        .font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(isMediaWatched ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                        .frame(width: 48, height: 48)
                        .background(
                            RoundedRectangle(cornerRadius: 14, style: .continuous)
                                .fill(isMediaWatched ? LumenfinTheme.actionSoft : LumenfinTheme.surface)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                                        .strokeBorder(
                                            isMediaWatched ? LumenfinTheme.actionBorder : LumenfinTheme.borderGlass,
                                            lineWidth: 1
                                        )
                                )
                        )
                }
                .buttonStyle(.plain)
                .accessibilityLabel(isMediaWatched ? "Mark as Unwatched" : "Mark as Watched")

                shareButton
            }

            if canDirectResume || fullMeta.trailer != nil {
                HStack(spacing: 8) {
                    if canDirectResume {
                        Button {
                            streamPickerTarget = StreamPickerTarget(meta: fullMeta, episode: primaryEpisode)
                        } label: {
                            Label("Choose Stream", systemImage: "list.bullet.rectangle")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .padding(.horizontal, 12)
                                .padding(.vertical, 8)
                                .background(
                                    Capsule()
                                        .fill(LumenfinTheme.surface)
                                        .overlay(
                                            Capsule()
                                                .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                                        )
                                )
                        }
                        .buttonStyle(.plain)
                    }

                    if let trailerURL = fullMeta.trailer {
                        Button {
                            openURL(trailerURL)
                        } label: {
                            Label("Trailer", systemImage: "play.rectangle.fill")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .padding(.horizontal, 12)
                                .padding(.vertical, 8)
                                .background(
                                    Capsule()
                                        .fill(LumenfinTheme.surface)
                                        .overlay(
                                            Capsule()
                                                .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                                        )
                                )
                        }
                        .buttonStyle(.plain)
                    }

                    Spacer(minLength: 0)
                }
            }
        }
    }

    @ViewBuilder
    private var shareButton: some View {
        if let shareURL {
            ShareLink(item: shareURL, subject: Text(fullMeta.name), message: Text(shareText)) {
                shareButtonIcon
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Share \(fullMeta.name)")
        } else {
            ShareLink(item: shareText) {
                shareButtonIcon
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Share \(fullMeta.name)")
        }
    }

    private var shareButtonIcon: some View {
        Image(systemName: "square.and.arrow.up")
            .font(.system(size: 17, weight: .semibold))
            .foregroundStyle(LumenfinTheme.fgPrimary)
            .frame(width: 48, height: 48)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(LumenfinTheme.surface)
                    .overlay(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                    )
            )
    }

    private func metaErrorBanner(message: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.warning)

            Text(message)
                .font(.caption)
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(2)

            Spacer(minLength: 8)

            Button {
                Task {
                    await loadFullMeta()
                }
            } label: {
                Text("Retry")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .background(
                        Capsule()
                            .fill(LumenfinTheme.surfaceStrong)
                            .overlay(
                                Capsule()
                                    .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.plain)
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(LumenfinTheme.warningSoft)
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.warningBorder, lineWidth: 1)
                )
        )
    }

    // MARK: - Synopsis, Awards & Credits

    private var hasSynopsisOrCredits: Bool {
        let hasDesc = !(fullMeta.description?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        let hasAwards = !(fullMeta.awards?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        return hasDesc || hasAwards || !fullMeta.cast.isEmpty || !fullMeta.directors.isEmpty
    }

    private var synopsisAndCreditsSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let description = fullMeta.description?.trimmingCharacters(in: .whitespacesAndNewlines),
               !description.isEmpty
            {
                VStack(alignment: .leading, spacing: 6) {
                    Text(description)
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .lineLimit(isSynopsisExpanded ? nil : 3)
                        .fixedSize(horizontal: false, vertical: true)

                    Button {
                        withAnimation(.easeInOut(duration: 0.2)) {
                            isSynopsisExpanded.toggle()
                        }
                    } label: {
                        Text(isSynopsisExpanded ? "Show Less" : "Read More")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                    }
                    .buttonStyle(.plain)
                }
            }

            if let awards = fullMeta.awards?.trimmingCharacters(in: .whitespacesAndNewlines),
               !awards.isEmpty
            {
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: "trophy.fill")
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.imdbGold)
                        .padding(.top, 2)

                    Text(awards)
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }

            if !fullMeta.directors.isEmpty {
                interactiveCreditRow(
                    label: fullMeta.directors.count == 1 ? "Director" : "Directors",
                    names: fullMeta.directors
                )
            }

            if !fullMeta.cast.isEmpty {
                interactiveCreditRow(
                    label: "Cast",
                    names: Array(fullMeta.cast.prefix(10))
                )
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .lumenfinGlassCard(cornerRadius: 14)
    }

    private func interactiveCreditRow(label: String, names: [String]) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgTertiary)
                .textCase(.uppercase)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(names, id: \.self) { person in
                        Button {
                            router.openSearch(query: person)
                        } label: {
                            Text(person)
                                .font(.caption.weight(.medium))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 5)
                                .background(
                                    Capsule()
                                        .fill(LumenfinTheme.surface)
                                        .overlay(
                                            Capsule()
                                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                        )
                                )
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
    }

    // MARK: - Episodes

    @ViewBuilder
    private var episodesSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text("Episodes")
                    .font(.headline.weight(.bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer()

                if isLoadingMeta && fullMeta.seasons.isEmpty {
                    ProgressView()
                        .controlSize(.small)
                        .tint(LumenfinTheme.fgSecondary)
                }
            }

            if isLoadingMeta && fullMeta.seasons.isEmpty {
                episodeSkeletonList
            } else if !fullMeta.seasons.isEmpty {
                episodeSearchBar

                if trimmedEpisodeQuery.isEmpty {
                    seasonPickerRow
                }

                let episodes = displayedEpisodes
                if episodes.isEmpty {
                    Text("No episodes match \"\(trimmedEpisodeQuery)\".")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                        .padding(16)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .lumenfinGlassCard(cornerRadius: 14)
                } else {
                    LazyVStack(spacing: 10) {
                        ForEach(episodes) { episode in
                            episodeRow(episode, showSeasonCode: !trimmedEpisodeQuery.isEmpty)
                        }
                    }
                }
            } else {
                Text("No episodes available from installed metadata add-ons.")
                    .font(.subheadline)
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .padding(16)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .lumenfinGlassCard(cornerRadius: 14)
            }
        }
    }

    private var episodeSearchBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.caption.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgTertiary)

            TextField("Search episodes (title, S01E02, date)...", text: $episodeSearchQuery)
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()

            if !episodeSearchQuery.isEmpty {
                Button {
                    episodeSearchQuery = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Clear episode search")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private var episodeSkeletonList: some View {
        VStack(spacing: 10) {
            ForEach(0..<4, id: \.self) { _ in
                HStack(spacing: 12) {
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(LumenfinTheme.surfaceStrong)
                        .frame(width: 112, height: 63)

                    VStack(alignment: .leading, spacing: 8) {
                        RoundedRectangle(cornerRadius: 4, style: .continuous)
                            .fill(LumenfinTheme.surfaceStrong)
                            .frame(width: 72, height: 10)

                        RoundedRectangle(cornerRadius: 4, style: .continuous)
                            .fill(LumenfinTheme.surfaceStrong)
                            .frame(maxWidth: .infinity)
                            .frame(height: 14)

                        RoundedRectangle(cornerRadius: 4, style: .continuous)
                            .fill(LumenfinTheme.surface)
                            .frame(width: 140, height: 10)
                    }
                }
                .padding(10)
                .lumenfinGlassCard(cornerRadius: 14)
                .opacity(skeletonPulse ? 0.55 : 0.9)
            }
        }
    }

    private var seasonPickerRow: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(fullMeta.seasons, id: \.self) { season in
                    let isSelected = season == activeSeason
                    Button {
                        withAnimation(.easeInOut(duration: 0.15)) {
                            hasUserSelectedSeason = true
                            selectedSeason = season
                        }
                        store.setRememberedSeason(season, for: fullMeta.id)
                    } label: {
                        Text(season == 0 ? "Specials" : "Season \(season)")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(isSelected ? LumenfinTheme.pureBlack : LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 8)
                            .background(
                                Capsule()
                                    .fill(isSelected ? LumenfinTheme.borderActive : LumenfinTheme.surface)
                                    .overlay(
                                        Capsule()
                                            .strokeBorder(
                                                isSelected ? LumenfinTheme.borderActive : LumenfinTheme.borderSubtle,
                                                lineWidth: 1
                                            )
                                    )
                            )
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    private func episodeRow(_ episode: VideoEpisode, showSeasonCode: Bool) -> some View {
        let episodeHistory = store.historyEntry(for: fullMeta, videoId: episode.id)
        let watched = episodeHistory?.watched ?? store.isEpisodeWatched(metaId: fullMeta.id, videoId: episode.id)
        let progress = episodeHistory?.progress ?? 0
        let shouldBlurSpoiler = store.blurUnwatched && !watched
        let parsedReleaseDate = episode.released.flatMap { CalendarYMD.parse($0) }
        let today = CalendarYMD.today()
        let isUpcoming = parsedReleaseDate?.isFuture(from: today) ?? false
        let isTBA = parsedReleaseDate == nil
        let badgeCode = showSeasonCode && !episode.shortCode.isEmpty
            ? episode.shortCode
            : String(format: "E%02d", episode.episode)

        return HStack(alignment: .center, spacing: 10) {
            Button {
                streamPickerTarget = StreamPickerTarget(meta: fullMeta, episode: episode)
            } label: {
                HStack(alignment: .center, spacing: 12) {
                    episodeThumbnail(episode, progress: progress, blurSpoiler: shouldBlurSpoiler)

                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Text(badgeCode)
                                .font(.caption2.weight(.bold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule()
                                        .fill(LumenfinTheme.surfaceStrong)
                                )

                            if isUpcoming {
                                Text("UPCOMING")
                                    .font(.system(size: 9, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.notice)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(
                                        Capsule()
                                            .fill(LumenfinTheme.warningSoft)
                                            .overlay(
                                                Capsule()
                                                    .strokeBorder(LumenfinTheme.warningBorder, lineWidth: 1)
                                            )
                                    )
                            } else if isTBA {
                                Text("TBA")
                                    .font(.system(size: 9, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.fgTertiary)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(
                                        Capsule()
                                            .fill(LumenfinTheme.surface)
                                            .overlay(
                                                Capsule()
                                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                            )
                                    )
                            }

                            if let airDate = formattedReleaseDate(episode.released) {
                                Text(airDate)
                                    .font(.caption2)
                                    .foregroundStyle(LumenfinTheme.fgTertiary)
                            }

                            if watched {
                                Text("Watched")
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(LumenfinTheme.action)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Capsule().fill(LumenfinTheme.actionSoft))
                            }
                        }

                        Text(episode.title.isEmpty ? "Episode \(episode.episode)" : episode.title)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .lineLimit(1)

                        if let desc = episode.description?.trimmingCharacters(in: .whitespacesAndNewlines),
                           !desc.isEmpty
                        {
                            Text(desc)
                                .font(.caption)
                                .foregroundStyle(LumenfinTheme.fgSecondary)
                                .lineLimit(2)
                                .multilineTextAlignment(.leading)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            Button {
                store.markWatched(meta: fullMeta, episode: episode, watched: !watched)
            } label: {
                Image(systemName: watched ? "checkmark.circle.fill" : "checkmark.circle")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(watched ? LumenfinTheme.action : LumenfinTheme.fgTertiary)
                    .frame(width: 34, height: 34)
                    .background(
                        Circle()
                            .fill(watched ? LumenfinTheme.actionSoft : LumenfinTheme.surface)
                    )
            }
            .buttonStyle(.plain)
            .accessibilityLabel(watched ? "Mark as Unwatched" : "Mark as Watched")
        }
        .padding(10)
        .lumenfinGlassCard(cornerRadius: 14)
        .contextMenu {
            Button {
                store.markWatched(meta: fullMeta, episode: episode, watched: !watched)
            } label: {
                Label(
                    watched ? "Mark as Unwatched" : "Mark as Watched",
                    systemImage: watched ? "eye.slash" : "checkmark.circle"
                )
            }
        }
    }

    private func episodeThumbnail(
        _ episode: VideoEpisode,
        progress: Double,
        blurSpoiler: Bool
    ) -> some View {
        let thumbURL = episode.thumbnail ?? fullMeta.background ?? fullMeta.poster
        let clampedProgress = min(max(progress, 0), 1)

        return Color.clear
            .frame(width: 112, height: 63)
            .overlay {
                Group {
                    if let thumbURL {
                        AsyncImage(url: thumbURL) { phase in
                            switch phase {
                            case .success(let image):
                                image
                                    .resizable()
                                    .scaledToFill()
                            case .failure, .empty:
                                episodeThumbnailFallback
                            @unknown default:
                                episodeThumbnailFallback
                            }
                        }
                    } else {
                        episodeThumbnailFallback
                    }
                }
                .blur(radius: blurSpoiler ? 14 : 0)
            }
            .overlay {
                if blurSpoiler {
                    HStack(spacing: 4) {
                        Image(systemName: "eye.slash.fill")
                            .font(.system(size: 9, weight: .bold))
                        Text("Spoiler hidden")
                            .font(.system(size: 9, weight: .semibold))
                    }
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 3)
                    .background(
                        Capsule()
                            .fill(LumenfinTheme.overlayBadge)
                            .overlay(
                                Capsule()
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )
                } else {
                    Circle()
                        .fill(LumenfinTheme.overlayBadge)
                        .frame(width: 28, height: 28)
                        .overlay {
                            Image(systemName: "play.fill")
                                .font(.system(size: 11, weight: .bold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .offset(x: 1)
                        }
                }
            }
            .overlay(alignment: .bottomLeading) {
                if clampedProgress > 0.01 {
                    ZStack(alignment: .leading) {
                        Rectangle()
                            .fill(LumenfinTheme.progressTrack)
                        Rectangle()
                            .fill(LumenfinTheme.accent)
                            .frame(width: 112 * clampedProgress)
                    }
                    .frame(height: 3)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
            )
    }

    private var episodeThumbnailFallback: some View {
        ZStack {
            LumenfinTheme.cardBg
            Image(systemName: "play.rectangle.fill")
                .font(.title3)
                .foregroundStyle(LumenfinTheme.fgMuted)
        }
    }

    // MARK: - Helpers

    private func handlePrimaryPlay() {
        if canDirectResume,
           let saved = activeHistoryEntry?.lastStream,
           let streamURL = saved.url
        {
            let directStream = StreamSource(
                addonName: saved.name.isEmpty ? "Saved Stream" : saved.name,
                bingeGroup: saved.bingeGroup,
                name: saved.name,
                description: saved.description,
                label: saved.label,
                url: streamURL,
                external: false,
                headers: saved.headers,
                subtitles: [],
                providerURL: saved.providerURL
            )
            store.startPlayback(meta: fullMeta, episode: primaryEpisode, stream: directStream)
            return
        }
        streamPickerTarget = StreamPickerTarget(meta: fullMeta, episode: primaryEpisode)
    }

    private func remainingTimeSuffix(for entry: WatchHistoryEntry) -> String {
        guard entry.durationSeconds > 1 else { return "" }
        let remainingSeconds = max(0, entry.durationSeconds - entry.positionSeconds)
        let remainingMinutes = max(1, Int((remainingSeconds / 60.0).rounded()))
        return "\(remainingMinutes) min left"
    }

    private func episodeCodeLabel(entry: WatchHistoryEntry, episode: VideoEpisode?) -> String {
        if let season = entry.season, let ep = entry.episode, season > 0 || ep > 0 {
            return String(format: "S%02dE%02d", season, ep)
        }
        return episode?.shortCode ?? ""
    }

    private func formattedReleaseDate(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if trimmed.count >= 10 {
            return String(trimmed.prefix(10))
        }
        return trimmed
    }

    private func loadFullMeta() async {
        isLoadingMeta = true
        metaLoadError = nil
        applyDefaultSeason(for: fullMeta)

        do {
            let loaded = try await store.fetchFullMeta(for: initialMeta)
            fullMeta = loaded
            applyDefaultSeason(for: loaded)
        } catch is CancellationError {
            return
        } catch {
            metaLoadError = error.localizedDescription
        }

        isLoadingMeta = false
    }

    private func applyDefaultSeason(for meta: MediaMeta) {
        let seasons = meta.seasons
        guard !seasons.isEmpty else { return }

        if hasUserSelectedSeason, let current = selectedSeason, seasons.contains(current) {
            return
        }

        if let initialEpisodeId,
           let targetSeason = meta.videos.first(where: { $0.id == initialEpisodeId })?.season,
           seasons.contains(targetSeason)
        {
            selectedSeason = targetSeason
            return
        }

        if let remembered = store.rememberedSeason(for: meta.id)
            ?? store.rememberedSeason(for: initialMeta.id),
           seasons.contains(remembered)
        {
            selectedSeason = remembered
        } else if let historySeason = store.historyEntry(for: meta)?.season,
                  seasons.contains(historySeason)
        {
            selectedSeason = historySeason
        } else {
            selectedSeason = seasons.first
        }
    }
}
