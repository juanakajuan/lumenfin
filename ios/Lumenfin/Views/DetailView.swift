import SwiftUI
import UIKit

public struct DetailView: View {
    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router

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
            let matched: VideoEpisode?
            if let exact = fullMeta.videos.first(where: { $0.id == history.videoId }) {
                matched = exact
            } else if let season = history.season,
                      let episodeNum = history.episode,
                      let bySE = fullMeta.videos.first(where: { $0.season == season && $0.episode == episodeNum })
            {
                matched = bySE
            } else {
                matched = nil
            }

            if history.watched {
                if let nextUnwatched = store.nextUnwatchedEpisode(for: fullMeta, after: matched) {
                    return nextUnwatched
                }
            }

            if let matched {
                return matched
            }
            if !history.watched {
                return VideoEpisode(
                    id: history.videoId,
                    title: history.episodeTitle ?? "",
                    season: history.season ?? 0,
                    episode: history.episode ?? 0,
                    thumbnail: history.resolvedEpisodeThumbnail
                )
            }
        }

        if let firstUnwatched = store.nextUnwatchedEpisode(for: fullMeta, after: nil) {
            return firstUnwatched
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
                return store.historyEntry(for: fullMeta, episode: episode)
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
            return isMediaWatched ? "Watch Again" : "Find Streams"
        }

        if let episode = primaryEpisode {
            let code = episode.shortCode
            if isMediaWatched {
                return code.isEmpty ? "Watch Again" : "Rewatch \(code)"
            }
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
            .padding(.bottom, 16)
        }
        .ignoresSafeArea(edges: .top)
        .background(LumenfinTheme.pageBackgroundGradient.ignoresSafeArea())
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button(inLibrary ? "Remove from Library" : "Add to Library",
                       systemImage: inLibrary ? "bookmark.fill" : "bookmark") {
                    store.toggleLibrary(fullMeta)
                }
                .tint(inLibrary ? LumenfinTheme.accent : LumenfinTheme.fgPrimary)

                Button(isMediaWatched ? "Mark as Unwatched" : "Mark as Watched",
                       systemImage: isMediaWatched ? "checkmark.circle.fill" : "checkmark.circle") {
                    if fullMeta.isSeries {
                        store.markSeriesWatched(meta: fullMeta, watched: !isMediaWatched)
                    } else {
                        store.markWatched(meta: fullMeta, episode: nil, watched: !isMediaWatched)
                    }
                }
                .tint(isMediaWatched ? LumenfinTheme.action : LumenfinTheme.fgPrimary)

                shareButton
                    .tint(LumenfinTheme.fgPrimary)
            }
        }
        .preferredColorScheme(.dark)
        .sheet(item: $streamPickerTarget) { target in
            StreamPickerSheet(meta: target.meta, episode: target.episode)
        }
        .onAppear {
            applyDefaultSeason(for: fullMeta)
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
        CachedAsyncImage(url: fullMeta.background ?? fullMeta.poster, maxPixelSize: 1080) { image in
            image
                .resizable()
                .scaledToFill()
        } placeholder: {
            LumenfinTheme.bgElevated
        }
    }

    private var heroForegroundContent: some View {
        HStack(alignment: .bottom, spacing: 14) {
            if let posterURL = fullMeta.poster {
                CachedAsyncImage(url: posterURL, maxPixelSize: 300) { image in
                    image
                        .resizable()
                        .scaledToFill()
                } placeholder: {
                    posterPlaceholder
                }
                .frame(width: 86, height: 128)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .background(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(LumenfinTheme.cardBg)
                        .shadow(color: Color.black.opacity(0.45), radius: 10, y: 4)
                )
            }

            VStack(alignment: .leading, spacing: 8) {
                titleOrLogoView

                metadataPillsRow

                if !fullMeta.genres.isEmpty {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 6) {
                            ForEach(fullMeta.genres, id: \.self) { genre in
                                Button(genre) {
                                    router.openDiscover(kind: fullMeta.kind, genre: genre)
                                }
                                .lumenfinButton(.secondary, size: .small)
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
            CachedAsyncImage(url: logoURL, maxPixelSize: 660) { image in
                image
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: 220, maxHeight: 54, alignment: .leading)
            } placeholder: {
                titleText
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

            if isMediaWatched {
                HStack(spacing: 3) {
                    Image(systemName: "checkmark.circle.fill")
                        .font(.system(size: 10, weight: .bold))
                    Text("Watched")
                        .font(.caption2.weight(.bold))
                }
                .foregroundStyle(LumenfinTheme.action)
                .fixedSize()
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(
                    Capsule()
                        .fill(LumenfinTheme.actionSoft)
                        .overlay(
                            Capsule()
                                .strokeBorder(LumenfinTheme.actionBorder, lineWidth: 1)
                        )
                )
            }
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
        VStack(spacing: 10) {
            Button(action: handlePrimaryPlay) {
                Label(primaryActionTitle, systemImage: "play.fill")
                    .frame(maxWidth: .infinity)
            }
            .lumenfinButton(.primary, size: .large)

            if canDirectResume || fullMeta.trailer != nil {
                HStack(spacing: 10) {
                    if canDirectResume {
                        Button {
                            streamPickerTarget = StreamPickerTarget(meta: fullMeta, episode: primaryEpisode)
                        } label: {
                            Label("Choose Stream", systemImage: "list.bullet.rectangle")
                                .frame(maxWidth: .infinity)
                        }
                        .lumenfinButton(.secondary)
                    }

                    if let trailerURL = fullMeta.trailer {
                        Link(destination: trailerURL) {
                            Label("Trailer", systemImage: "play.rectangle.fill")
                                .frame(maxWidth: .infinity)
                        }
                        .lumenfinButton(.secondary)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var shareButton: some View {
        if let shareURL {
            ShareLink(item: shareURL, subject: Text(fullMeta.name), message: Text(shareText))
                .accessibilityLabel("Share \(fullMeta.name)")
        } else {
            ShareLink(item: shareText)
                .accessibilityLabel("Share \(fullMeta.name)")
        }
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

            Button("Retry") {
                Task { await loadFullMeta() }
            }
            .lumenfinButton(.secondary, size: .small)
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
                            .foregroundStyle(LumenfinTheme.accent)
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
        .groupedCard(cornerRadius: 14)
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
                        Button(person) {
                            router.openSearch(query: person)
                        }
                        .lumenfinButton(.secondary, size: .small)
                    }
                }
                .padding(.horizontal, 14)
            }
            .padding(.horizontal, -14)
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
                let today = CalendarYMD.today()
                if episodes.isEmpty {
                    Text("No episodes match \"\(trimmedEpisodeQuery)\".")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                        .padding(16)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .groupedCard(cornerRadius: 14)
                } else {
                    LazyVStack(spacing: 10) {
                        ForEach(episodes) { episode in
                            episodeRow(episode, showSeasonCode: !trimmedEpisodeQuery.isEmpty, today: today)
                        }
                    }
                }
            } else {
                Text("No episodes available from installed metadata add-ons.")
                    .font(.subheadline)
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .padding(16)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .groupedCard(cornerRadius: 14)
            }
        }
    }

    private var episodeSearchBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgTertiary)

            TextField("Search episodes (title, S01E02, date)…", text: $episodeSearchQuery)
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.search)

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
        .groupedCard(cornerRadius: 12)
    }

    private var episodeSkeletonList: some View {
        VStack(spacing: 10) {
            ForEach(0..<4, id: \.self) { _ in
                HStack(spacing: 12) {
                    Image(systemName: "film")
                        .frame(width: 112, height: 63)
                        .background(.quaternary, in: RoundedRectangle(cornerRadius: 10))
                    VStack(alignment: .leading) {
                        Text("S01E01").font(.caption)
                        Text("Episode title").font(.headline)
                        Text("Episode description").font(.caption)
                    }
                    Spacer()
                }
                .padding(10)
                .groupedCard(cornerRadius: 14)
            }
        }
        .redacted(reason: .placeholder)
        .accessibilityHidden(true)
    }

    private var seasonPickerRow: some View {
        let currentSeason = activeSeason
        let stats = currentSeason.map { store.seasonWatchStats(for: fullMeta, season: $0) }

        return HStack(spacing: 10) {
            Picker("Season", selection: Binding(
                get: { activeSeason },
                set: { season in
                    guard let season else { return }
                    hasUserSelectedSeason = true
                    selectedSeason = season
                    store.setRememberedSeason(season, for: fullMeta.id)
                }
            )) {
                ForEach(fullMeta.seasons, id: \.self) { season in
                    Text(season == 0 ? "Specials" : "Season \(season)")
                        .tag(Optional(season))
                }
            }
            .pickerStyle(.menu)
            .fixedSize()
            .lumenfinButton(.secondary, size: .small)

            if let stats, stats.total > 0 {
                if stats.allReleasedWatched {
                    HStack(spacing: 4) {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.system(size: 11, weight: .bold))
                        Text("All watched")
                            .font(.caption.weight(.semibold))
                    }
                    .foregroundStyle(LumenfinTheme.action)
                    .fixedSize()
                } else if stats.watched > 0 {
                    Text("\(stats.watched)/\(stats.total) watched")
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .fixedSize()
                } else {
                    Text("\(stats.total) \(stats.total == 1 ? "episode" : "episodes")")
                        .font(.caption.weight(.medium).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                        .fixedSize()
                }
            }

            Spacer(minLength: 4)

            if let currentSeason, let stats, stats.total > 0 {
                let seasonName = currentSeason == 0 ? "Specials" : "Season \(currentSeason)"
                Menu {
                    if !stats.allReleasedWatched {
                        Button {
                            triggerLightHaptic()
                            store.markSeasonWatched(meta: fullMeta, season: currentSeason, watched: true)
                        } label: {
                            Label("Mark \(seasonName) as Watched", systemImage: "checkmark.circle.fill")
                        }
                    }

                    if stats.watched > 0 {
                        Button {
                            triggerLightHaptic()
                            store.markSeasonWatched(meta: fullMeta, season: currentSeason, watched: false)
                        } label: {
                            Label("Mark \(seasonName) as Unwatched", systemImage: "eye.slash")
                        }
                    }

                    if fullMeta.seasons.count > 1 {
                        Divider()

                        Button {
                            triggerLightHaptic()
                            store.markSeriesWatched(meta: fullMeta, watched: !isMediaWatched)
                        } label: {
                            Label(
                                isMediaWatched ? "Mark All Seasons Unwatched" : "Mark All Seasons Watched",
                                systemImage: isMediaWatched ? "eye.slash" : "checkmark.circle"
                            )
                        }
                    }
                } label: {
                    Image(systemName: stats.allReleasedWatched ? "checkmark.circle.fill" : "ellipsis.circle")
                        .font(.system(size: 16, weight: .semibold))
                }
                .lumenfinIconButton(
                    size: .small,
                    foreground: stats.allReleasedWatched ? LumenfinTheme.action : LumenfinTheme.fgSecondary
                )
                .accessibilityLabel("Season Watched Options")
            }
        }
    }

    private func episodeRow(_ episode: VideoEpisode, showSeasonCode: Bool, today: CalendarYMD) -> some View {
        let episodeHistory = store.historyEntry(for: fullMeta, episode: episode)
        let watched = episodeHistory?.watched ?? store.isEpisodeWatched(for: fullMeta, episode: episode)
        let rawProgress = episodeHistory?.progress ?? 0
        let inProgress: Double = (!watched && rawProgress > 0.01) ? rawProgress : 0
        let shouldBlurSpoiler = store.blurUnwatched && !watched
        let parsedReleaseDate = episode.released.flatMap { CalendarYMD.parse($0) }
        let isUpcoming = parsedReleaseDate?.isFuture(from: today) ?? false
        let isTBA = parsedReleaseDate == nil
        let badgeCode = showSeasonCode && !episode.shortCode.isEmpty
            ? episode.shortCode
            : String(format: "E%02d", episode.episode)
        let hasEarlierUnwatched = store.hasUnwatchedEpisodesBefore(meta: fullMeta, episode: episode)
        let seasonStats = store.seasonWatchStats(for: fullMeta, season: episode.season)
        let seasonName = episode.season == 0 ? "Specials" : "Season \(episode.season)"

        return HStack(alignment: .center, spacing: 10) {
            Button {
                streamPickerTarget = StreamPickerTarget(meta: fullMeta, episode: episode)
            } label: {
                HStack(alignment: .center, spacing: 12) {
                    episodeThumbnail(
                        episode,
                        watched: watched,
                        progress: inProgress,
                        blurSpoiler: shouldBlurSpoiler
                    )

                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Text(badgeCode)
                                .font(.caption2.weight(.bold).monospacedDigit())
                                .foregroundStyle(watched ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                                .fixedSize()
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule()
                                        .fill(watched ? LumenfinTheme.actionSoft : LumenfinTheme.surfaceStrong)
                                        .overlay(
                                            Capsule()
                                                .strokeBorder(
                                                    watched ? LumenfinTheme.actionBorder : Color.clear,
                                                    lineWidth: 0.75
                                                )
                                        )
                                )

                            if watched {
                                Text("Watched")
                                    .font(.caption2.weight(.bold))
                                    .foregroundStyle(LumenfinTheme.action)
                                    .fixedSize()
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Capsule().fill(LumenfinTheme.actionSoft))
                            } else if inProgress > 0.01 {
                                Text("\(Int((min(max(inProgress, 0.01), 0.99) * 100).rounded()))%")
                                    .font(.caption2.weight(.bold).monospacedDigit())
                                    .foregroundStyle(LumenfinTheme.accent)
                                    .fixedSize()
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Capsule().fill(LumenfinTheme.accentSoft))
                            } else if isUpcoming {
                                Text("UPCOMING")
                                    .font(.system(size: 9, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.notice)
                                    .fixedSize()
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
                                    .fixedSize()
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
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                    .layoutPriority(-1)
                            }
                        }

                        Text(episode.title.isEmpty ? "Episode \(episode.episode)" : episode.title)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(watched ? LumenfinTheme.fgSecondary : LumenfinTheme.fgPrimary)
                            .lineLimit(1)

                        if let desc = episode.description?.trimmingCharacters(in: .whitespacesAndNewlines),
                           !desc.isEmpty
                        {
                            Text(desc)
                                .font(.caption)
                                .foregroundStyle(watched ? LumenfinTheme.fgTertiary : LumenfinTheme.fgSecondary)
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
                triggerLightHaptic()
                store.markWatched(meta: fullMeta, episode: episode, watched: !watched)
            } label: {
                Image(systemName: watched ? "checkmark.circle.fill" : "checkmark.circle")
                    .font(.system(size: 18, weight: .semibold))
            }
            .lumenfinIconButton(size: .small, foreground: watched ? LumenfinTheme.action : LumenfinTheme.fgTertiary)
            .accessibilityLabel(watched ? "Mark \(badgeCode) as Unwatched" : "Mark \(badgeCode) as Watched")
            .accessibilityIdentifier("episode-watch-toggle-\(episode.id)")
        }
        .padding(10)
        .groupedCard(cornerRadius: 14)
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .strokeBorder(watched ? LumenfinTheme.actionBorder.opacity(0.45) : Color.clear, lineWidth: 1)
        )
        .contextMenu {
            Button {
                triggerLightHaptic()
                store.markWatched(meta: fullMeta, episode: episode, watched: !watched)
            } label: {
                Label(
                    watched ? "Mark as Unwatched" : "Mark as Watched",
                    systemImage: watched ? "eye.slash" : "checkmark.circle"
                )
            }

            if hasEarlierUnwatched {
                Button {
                    triggerLightHaptic()
                    store.markEpisodesWatchedUpTo(meta: fullMeta, episode: episode)
                } label: {
                    Label("Mark Previous Episodes Watched", systemImage: "checklist.checked")
                }
            }

            Divider()

            if !seasonStats.allReleasedWatched {
                Button {
                    triggerLightHaptic()
                    store.markSeasonWatched(meta: fullMeta, season: episode.season, watched: true)
                } label: {
                    Label("Mark \(seasonName) as Watched", systemImage: "checkmark.circle.fill")
                }
            }

            if seasonStats.watched > 0 {
                Button {
                    triggerLightHaptic()
                    store.markSeasonWatched(meta: fullMeta, season: episode.season, watched: false)
                } label: {
                    Label("Mark \(seasonName) as Unwatched", systemImage: "eye.slash")
                }
            }
        }
    }

    private func episodeThumbnail(
        _ episode: VideoEpisode,
        watched: Bool,
        progress: Double,
        blurSpoiler: Bool
    ) -> some View {
        let thumbURL = episode.thumbnail ?? fullMeta.background ?? fullMeta.poster
        let clampedProgress = min(max(progress, 0), 1)

        return Color.clear
            .frame(width: 112, height: 63)
            .overlay {
                CachedAsyncImage(
                    url: thumbURL,
                    maxPixelSize: 340,
                    blur: blurSpoiler
                ) { image in
                    image
                        .resizable()
                        .scaledToFill()
                } placeholder: {
                    episodeThumbnailFallback
                }
            }
            .overlay {
                if watched {
                    Color.black.opacity(0.32)
                }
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
                        .opacity(watched ? 0.72 : 1.0)
                }
            }
            .overlay(alignment: .topTrailing) {
                if watched {
                    Circle()
                        .fill(LumenfinTheme.action)
                        .frame(width: 20, height: 20)
                        .overlay {
                            Image(systemName: "checkmark")
                                .font(.system(size: 10, weight: .bold))
                                .foregroundStyle(Color.white)
                        }
                        .overlay {
                            Circle()
                                .strokeBorder(Color.black.opacity(0.55), lineWidth: 1)
                        }
                        .padding(5)
                        .accessibilityHidden(true)
                }
            }
            .overlay(alignment: .bottom) {
                if !watched && clampedProgress > 0.01 {
                    LumenfinTheme.posterProgressScrim
                        .frame(height: 18)
                        .overlay(alignment: .bottom) {
                            GeometryReader { geo in
                                let width = geo.size.width
                                ZStack(alignment: .leading) {
                                    Capsule()
                                        .fill(LumenfinTheme.progressTrack)
                                    Capsule()
                                        .fill(LumenfinTheme.accent)
                                        .frame(width: max(width * min(max(clampedProgress, 0.04), 1.0), 4))
                                }
                            }
                            .frame(height: 3.5)
                            .padding(.horizontal, 6)
                            .padding(.bottom, 5)
                        }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(watched ? LumenfinTheme.actionBorder.opacity(0.6) : LumenfinTheme.borderSubtle, lineWidth: 1)
            )
    }

    private func triggerLightHaptic() {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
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
           let directStream = activeHistoryEntry?.lastStream?.asStreamSource()
        {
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
