import SwiftUI
import UIKit

public struct DetailView: View {
    @Environment(AppStore.self) private var store
    private let meta: MediaMeta
    private let initialEpisodeId: String?

    public init(meta: MediaMeta, initialEpisodeId: String? = nil) {
        self.meta = meta
        self.initialEpisodeId = initialEpisodeId
    }

    public var body: some View {
        DetailContent(meta: store.detailSeed(for: meta), initialEpisodeId: initialEpisodeId)
            .id(store.detailGeneration)
    }
}

private struct DetailContent: View {
    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router
    @Environment(\.openURL) private var openURL

    private let initialMeta: MediaMeta
    private let initialEpisodeId: String?

    private struct DetailRowItem: Identifiable {
        let id: String
        let label: String
        let value: String
    }

    private struct ScrollHeaderMetrics: Equatable {
        let collapsed: Bool
        let topBarHeight: CGFloat
    }

    private struct EpisodeScrollRequest: Equatable, Sendable {
        let token: Int
        let episodeId: String
    }

    private static let heroHeight: CGFloat = 465
    private var hasBackdrop: Bool { !fullMeta.backdropArtworkURLs.isEmpty }
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var fullMeta: MediaMeta
    private var enrichment: DetailsEnrichment { fullMeta.details ?? .empty }
    @State private var isLoadingMeta = true
    @State private var metaLoadError: String?
    @State private var selectedSeason: Int?
    @State private var hasUserSelectedSeason = false
    @State private var showRating = false
    @State private var prefersSeasonPosters: Bool
    @State private var isSynopsisExpanded = false
    @State private var episodeSearchQuery = ""
    @State private var selectedTrailerType: String?
    @State private var isHeaderCollapsed = false
    @State private var topBarHeight: CGFloat = 108
    @State private var streamPickerTarget: StreamPickerTarget?
    @State private var episodeScrollRequest: EpisodeScrollRequest?
    @State private var episodeScrollToken = 0
    @State private var showSaveToListSheet = false

    public init(meta: MediaMeta, initialEpisodeId: String? = nil) {
        self.initialMeta = meta
        self.initialEpisodeId = initialEpisodeId
        self._fullMeta = State(initialValue: meta)
        self._prefersSeasonPosters = State(initialValue: meta.details?.seasonPosters.isEmpty == false)
    }

    private var historyEntry: WatchHistoryEntry? {
        store.historyEntry(for: fullMeta)
    }

    private var inWatchLater: Bool {
        store.isInWatchLater(fullMeta)
    }

    private var isFollowing: Bool {
        store.isFollowing(fullMeta)
    }

    private var isEpisodicTitle: Bool {
        fullMeta.isCalendarSeries
    }

    private var isSavedInSecondaryList: Bool {
        store.isInFavorites(fullMeta)
            || store.activeCustomLists.contains { store.isInList($0.id, meta: fullMeta) }
    }

    private var isMediaWatched: Bool {
        store.isMediaWatched(fullMeta)
    }

    private var isEpisodeNotificationsEnabled: Bool {
        fullMeta.isSeries && store.episodeNotificationsEnabled(for: fullMeta)
    }

    private var isReleaseNotificationsEnabled: Bool {
        !fullMeta.isSeries && store.releaseNotificationsEnabled(for: fullMeta)
    }

    private var isReleaseNotificationDelivered: Bool {
        !fullMeta.isSeries && store.releaseNotificationDelivered(for: fullMeta)
    }

    private var mergedCastMembers: [CastMember] {
        enrichment.mergedCast(for: fullMeta)
    }

    private var isSeasonPostersVisible: Bool {
        fullMeta.seasons.count > 1 && prefersSeasonPosters
    }

    private var primaryOfflineDownload: DownloadItem? {
        let videoId = primaryEpisode?.id ?? fullMeta.primaryVideoId
        if let item = store.downloadManager.localVideoDownload(metaId: fullMeta.id, videoId: videoId) {
            return item
        }
        if initialMeta.id != fullMeta.id {
            return store.downloadManager.localVideoDownload(metaId: initialMeta.id, videoId: videoId)
        }
        return nil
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
                    return remainingSuffix.isEmpty ? "Resume \(code)" : "Resume \(code) (\(remainingSuffix))"
                }
            }
            return remainingSuffix.isEmpty ? "Resume" : "Resume (\(remainingSuffix))"
        }

        guard fullMeta.isSeries else {
            return isMediaWatched ? "Play Again" : "Play"
        }

        if let episode = primaryEpisode {
            let code = episode.shortCode
            if isMediaWatched {
                return code.isEmpty ? "Play Again" : "Rewatch \(code)"
            }
            return code.isEmpty ? "Play" : "Play \(code)"
        }

        return "Play"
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

    private var trailerTypes: [String] {
        var seen = Set<String>()
        var types: [String] = []
        for trailer in fullMeta.resolvedTrailers {
            if seen.insert(trailer.type).inserted {
                types.append(trailer.type)
            }
        }
        return types
    }

    private var effectiveTrailerFilterLabel: String {
        if let selectedTrailerType, trailerTypes.contains(selectedTrailerType) {
            return selectedTrailerType
        }
        if trailerTypes.count == 1, let only = trailerTypes.first {
            return only
        }
        return "All"
    }

    private var filteredTrailers: [MediaTrailer] {
        let all = fullMeta.resolvedTrailers
        guard let selectedTrailerType, trailerTypes.contains(selectedTrailerType) else {
            return all
        }
        return all.filter { $0.type == selectedTrailerType }
    }

    private var resolvedCertification: String? {
        enrichment.resolvedCertification(for: fullMeta)
    }

    private var detailRows: [DetailRowItem] {
        var rows: [DetailRowItem] = []
        if let status = nonEmptyTrimmed(fullMeta.resolvedStatus) ?? nonEmptyTrimmed(enrichment.status) {
            rows.append(DetailRowItem(id: "status", label: "Status", value: status))
        }
        if let year = nonEmptyTrimmed(fullMeta.year) {
            rows.append(DetailRowItem(id: "release", label: "Release Info", value: year))
        }
        if let runtime = fullMeta.formattedRuntime {
            rows.append(DetailRowItem(id: "runtime", label: "Runtime", value: runtime))
        }
        if let cert = resolvedCertification {
            rows.append(DetailRowItem(id: "certification", label: "Certification", value: cert))
        }
        if let country = nonEmptyTrimmed(fullMeta.country) ?? nonEmptyTrimmed(enrichment.country) {
            rows.append(DetailRowItem(id: "country", label: "Origin Country", value: country))
        }
        if let lang = nonEmptyTrimmed(fullMeta.formattedOriginalLanguage) ?? nonEmptyTrimmed(enrichment.language) {
            rows.append(DetailRowItem(id: "language", label: "Original Language", value: lang))
        }
        if let awards = nonEmptyTrimmed(fullMeta.awards) {
            rows.append(DetailRowItem(id: "awards", label: "Awards", value: awards))
        }
        return rows
    }

    private var hasMetadataRow: Bool {
        let hasYear = !(fullMeta.year?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        let hasRuntime = fullMeta.formattedRuntime != nil
        let hasCert = resolvedCertification != nil
        let hasRating = !(fullMeta.rating?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        return hasYear || hasRuntime || hasCert || hasRating || isMediaWatched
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
        ScrollViewReader { scrollProxy in
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 0) {
                    if hasBackdrop {
                        heroSection
                    } else {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(fullMeta.name)
                                .font(.largeTitle.bold())
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .accessibilityAddTraits(.isHeader)
                            genresLine
                        }
                        .padding(.horizontal, 16)
                        .padding(.top, topBarHeight + 8)
                        .padding(.bottom, 16)
                    }

                    VStack(alignment: .leading, spacing: 22) {
                        VStack(alignment: .leading, spacing: 16) {
                            primaryActionBar

                            if let metaLoadError {
                                metaErrorBanner(message: metaLoadError)
                            }

                            if hasMetadataRow || isLoadingMeta || fullMeta.kind != "local" {
                                ViewThatFits(in: .horizontal) {
                                    HStack {
                                        metadataSummaryRow.fixedSize()
                                        Spacer(minLength: 0)
                                        ratingButton
                                    }
                                    VStack(alignment: .leading, spacing: 4) {
                                        metadataSummaryRow
                                        ratingButton
                                    }
                                }
                                .frame(minHeight: 22)
                            }

                            if let titleStats = store.titleStats(for: fullMeta) {
                                titleWatchStatsRow(titleStats)
                            }

                            if !fullMeta.directors.isEmpty || !fullMeta.writers.isEmpty {
                                creditsLinesSection
                            }

                            if let description = nonEmptyTrimmed(fullMeta.description) {
                                synopsisSection(description)
                            }
                        }
                        .padding(.horizontal, 16)

                        if fullMeta.isSeries {
                            episodesSection
                                .padding(.horizontal, 16)
                        } else {
                            digitalReleaseNotificationsRow
                                .padding(.horizontal, 16)
                        }

                        if !mergedCastMembers.isEmpty {
                            castSection
                        }

                        if !fullMeta.resolvedTrailers.isEmpty {
                            trailersSection
                        }

                        if !detailRows.isEmpty {
                            detailsTableSection
                                .padding(.horizontal, 16)
                        }
                    }
                    .padding(.top, 12)
                    .padding(.bottom, 36)
                }
            }
            .onScrollGeometryChange(for: ScrollHeaderMetrics.self) { geo in
                let insetTop = max(geo.contentInsets.top, 0)
                let collapsed = (geo.contentOffset.y + insetTop) > (hasBackdrop ? 335 : 72)
                return ScrollHeaderMetrics(collapsed: collapsed, topBarHeight: insetTop)
            } action: { _, metrics in
                if metrics.topBarHeight > 44, abs(metrics.topBarHeight - topBarHeight) > 0.5 {
                    topBarHeight = metrics.topBarHeight
                }
                if metrics.collapsed != isHeaderCollapsed {
                    withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.2)) {
                        isHeaderCollapsed = metrics.collapsed
                    }
                }
            }
            .task(id: episodeScrollRequest) {
                guard let request = episodeScrollRequest else { return }
                await Task.yield()
                guard !Task.isCancelled else { return }
                withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.3)) {
                    scrollProxy.scrollTo(request.episodeId, anchor: .center)
                }
            }
        }
        .ignoresSafeArea(edges: .top)
        .overlay(alignment: .top) {
            if isHeaderCollapsed {
                VStack(spacing: 0) {
                    LumenfinTheme.bgPrimary
                        .frame(height: topBarHeight)
                    Rectangle()
                        .fill(LumenfinTheme.borderSubtle)
                        .frame(height: 0.5)
                }
                .ignoresSafeArea(edges: .top)
                .allowsHitTesting(false)
                .transition(.opacity)
            }
        }
        .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.visible, for: .navigationBar)
        .toolbar(.hidden, for: .tabBar)
        .toolbarBackgroundVisibility(.hidden, for: .navigationBar)
        .toolbar {
            if isHeaderCollapsed {
                ToolbarItem(placement: .principal) {
                    collapsedToolbarTitle
                        .transition(.opacity)
                }

                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        triggerLightHaptic()
                        store.toggleWatchLater(fullMeta)
                    } label: {
                        Image(systemName: inWatchLater ? "bookmark.fill" : "bookmark")
                            .font(.system(size: 16, weight: .semibold))
                    }
                    .tint(inWatchLater ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                    .accessibilityLabel(inWatchLater ? "Remove from Watch Later" : "Add to Watch Later")
                    .transition(.opacity)
                }
            }
        }
        .preferredColorScheme(LumenfinTheme.preferredColorScheme)
        .streamPickerSheet(item: $streamPickerTarget)
        .sheet(isPresented: $showRating) {
            RatingSheet(meta: fullMeta)
        }
        .sheet(isPresented: $showSaveToListSheet) {
            SaveToListSheet(meta: fullMeta)
        }
        .onAppear {
            applyDefaultSeason(for: fullMeta)
        }
        .task(id: initialMeta.id) {
            await loadFullMeta()
        }
        .task(id: warmVideoId, priority: .utility) {
            guard let id = warmVideoId, !id.isEmpty, store.canWarmDetails else { return }
            _ = try? await store.fetchStreams(kind: fullMeta.kind, videoId: id)
        }
        .task(id: isLoadingMeta ? nil : activeSeason ?? -1, priority: .utility) {
            guard !isLoadingMeta else { return }
            await store.warmArtwork(fullMeta, season: activeSeason)
        }
    }

    @ViewBuilder
    private var collapsedToolbarTitle: some View {
        if let logoURL = fullMeta.logo {
            CachedAsyncImage(url: logoURL, maxPixelSize: 420) { image in
                image
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: 150, maxHeight: 30)
            } placeholder: {
                Text(fullMeta.name)
                    .font(.headline.weight(.bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)
            }
        } else {
            Text(fullMeta.name)
                .font(.headline.weight(.bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(1)
        }
    }

    private var heroSection: some View {
        ZStack(alignment: .bottom) {
            Color.clear
                .frame(height: Self.heroHeight)
                .overlay {
                    heroBackdropImage
                }
                .clipped()

            LinearGradient(
                stops: [
                    .init(color: Color.black.opacity(0.48), location: 0.0),
                    .init(color: Color.black.opacity(0.0), location: 1.0),
                ],
                startPoint: .top,
                endPoint: .bottom
            )
            .frame(height: 115)
            .frame(maxHeight: .infinity, alignment: .top)
            .allowsHitTesting(false)

            LinearGradient(
                stops: [
                    .init(color: Color.black.opacity(0.0), location: 0.0),
                    .init(color: Color.black.opacity(0.06), location: 0.42),
                    .init(color: Color.black.opacity(0.55), location: 0.68),
                    .init(color: Color.black.opacity(0.90), location: 0.87),
                    .init(color: LumenfinTheme.isLight ? Color.black.opacity(0.92) : LumenfinTheme.bgPrimary, location: 1.0),
                ],
                startPoint: .top,
                endPoint: .bottom
            )
            .allowsHitTesting(false)

            VStack(spacing: 10) {
                titleOrLogoView
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(fullMeta.name)
                    .accessibilityAddTraits(.isHeader)
                    .frame(height: 86, alignment: .bottom)

                genresLine
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 10)
        }
        .frame(height: Self.heroHeight)
    }

    @ViewBuilder
    private var heroBackdropImage: some View {
        CachedAsyncImage(urls: fullMeta.backdropArtworkURLs, maxPixelSize: 1280) { image in
            image
                .resizable()
                .scaledToFill()
        } placeholder: {
            LumenfinTheme.bgElevated
        }
    }

    @ViewBuilder
    private var titleOrLogoView: some View {
        if let logoURL = fullMeta.logo {
            CachedAsyncImage(url: logoURL, maxPixelSize: 780) { image in
                image
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: 268, maxHeight: 86, alignment: .bottom)
                    .shadow(color: Color.black.opacity(0.5), radius: 10, y: 3)
            } placeholder: {
                titleText
            }
        } else {
            titleText
        }
    }

    private var titleText: some View {
        Text(fullMeta.name)
            .font(.system(size: 30, weight: .bold))
            .foregroundStyle(Color.white)
            .lineLimit(2)
            .multilineTextAlignment(.center)
            .shadow(color: Color.black.opacity(0.6), radius: 8, y: 2)
    }

    @ViewBuilder
    private var genresLine: some View {
        if !fullMeta.genres.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 16) {
                    ForEach(Array(fullMeta.genres.prefix(4)), id: \.self) { genre in
                        Button {
                            router.openDiscover(kind: fullMeta.kind, genre: genre)
                        } label: {
                            Text(genre)
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(hasBackdrop ? Color.white.opacity(0.9) : LumenfinTheme.fgSecondary)
                                .frame(minWidth: 44, minHeight: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .defaultScrollAnchor(hasBackdrop ? .center : .leading, for: .alignment)
        }
    }

    private var primaryActionBar: some View {
        HStack(spacing: 8) {
            Button(action: handlePrimaryPlay) {
                HStack(spacing: 8) {
                    Image(systemName: "play.fill")
                        .font(.system(size: 14, weight: .bold))
                    Text(primaryActionTitle)
                        .font(.system(size: 16, weight: .semibold))
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                }
                .foregroundStyle(LumenfinTheme.isLight ? Color.white : Color.black)
                .frame(maxWidth: .infinity)
                .frame(height: 48)
                .background(
                    LumenfinTheme.isLight ? LumenfinTheme.fgPrimary : Color.white,
                    in: Capsule()
                )
            }
            .buttonStyle(.plain)
            .accessibilityLabel(primaryActionTitle)

            if fullMeta.kind != "local" {
                Button {
                    triggerLightHaptic()
                    store.toggleWatchLater(fullMeta)
                } label: {
                    Image(systemName: inWatchLater ? "bookmark.fill" : "bookmark")
                        .font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(inWatchLater ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                        .frame(width: 46, height: 46)
                        .background(
                            inWatchLater ? LumenfinTheme.actionSoft : LumenfinTheme.surfaceHover,
                            in: Circle()
                        )
                        .overlay(
                            Circle()
                                .strokeBorder(
                                    inWatchLater ? LumenfinTheme.actionBorder : LumenfinTheme.borderSubtle,
                                    lineWidth: 0.75
                                )
                        )
                }
                .buttonStyle(.plain)
                .accessibilityLabel(inWatchLater ? "Remove from Watch Later" : "Add to Watch Later")

                if isEpisodicTitle {
                    Button {
                        triggerLightHaptic()
                        store.toggleFollowing(fullMeta)
                    } label: {
                        Image(systemName: isFollowing ? "calendar.badge.checkmark" : "calendar")
                            .font(.system(size: 17, weight: .semibold))
                            .foregroundStyle(isFollowing ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                            .frame(width: 46, height: 46)
                            .background(
                                isFollowing ? LumenfinTheme.actionSoft : LumenfinTheme.surfaceHover,
                                in: Circle()
                            )
                            .overlay(
                                Circle()
                                    .strokeBorder(
                                        isFollowing ? LumenfinTheme.actionBorder : LumenfinTheme.borderSubtle,
                                        lineWidth: 0.75
                                    )
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(isFollowing ? "Unfollow" : "Follow")
                }

                Button {
                    triggerLightHaptic()
                    showSaveToListSheet = true
                } label: {
                    Image(systemName: isSavedInSecondaryList ? "text.badge.checkmark" : "text.badge.plus")
                        .font(.system(size: 17, weight: .semibold))
                        .foregroundStyle(isSavedInSecondaryList ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                        .frame(width: 46, height: 46)
                        .background(
                            isSavedInSecondaryList ? LumenfinTheme.actionSoft : LumenfinTheme.surfaceHover,
                            in: Circle()
                        )
                        .overlay(
                            Circle()
                                .strokeBorder(
                                    isSavedInSecondaryList ? LumenfinTheme.actionBorder : LumenfinTheme.borderSubtle,
                                    lineWidth: 0.75
                                )
                        )
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Save to List")
            }

            Menu {
                if let offlineItem = primaryOfflineDownload {
                    Button {
                        triggerLightHaptic()
                        _ = store.startOfflinePlayback(for: offlineItem)
                    } label: {
                        Label(L10n.tr(.downloadsPlayOffline), systemImage: "arrow.down.circle.fill")
                    }
                }

                if fullMeta.isSeries {
                    Button {
                        handleToggleEpisodeNotifications()
                    } label: {
                        Label(
                            isEpisodeNotificationsEnabled
                                ? L10n.tr(.detailsEpisodeNotificationsOn)
                                : L10n.tr(.detailsEpisodeNotificationsOff),
                            systemImage: isEpisodeNotificationsEnabled ? "bell.fill" : "bell"
                        )
                    }
                } else {
                    Button {
                        handleToggleReleaseNotifications()
                    } label: {
                        Label(
                            isReleaseNotificationsEnabled
                                ? L10n.tr(.detailsDigitalReleaseNotificationsOn)
                                : L10n.tr(.detailsDigitalReleaseNotificationsOff),
                            systemImage: isReleaseNotificationsEnabled ? "bell.fill" : "bell"
                        )
                    }
                }

                Button {
                    triggerLightHaptic()
                    if fullMeta.isSeries {
                        store.markSeriesWatched(meta: fullMeta, watched: !isMediaWatched)
                    } else {
                        store.markWatched(meta: fullMeta, episode: nil, watched: !isMediaWatched)
                    }
                } label: {
                    Label(
                        isMediaWatched ? "Mark as Unwatched" : "Mark as Watched",
                        systemImage: isMediaWatched ? "eye.slash" : "checkmark.circle"
                    )
                }

                Button {
                    streamPickerTarget = StreamPickerTarget(meta: fullMeta, episode: primaryEpisode)
                } label: {
                    Label("Choose Stream", systemImage: "list.bullet.rectangle")
                }

                if let firstTrailer = fullMeta.resolvedTrailers.first {
                    Button {
                        openURL(firstTrailer.url)
                    } label: {
                        Label("Watch Trailer", systemImage: "play.rectangle")
                    }
                }

                Divider()

                shareMenuButton
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .frame(width: 46, height: 46)
                    .background(LumenfinTheme.surfaceHover, in: Circle())
                    .overlay(
                        Circle()
                            .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
                    )
            }
            .accessibilityLabel("More Options")
        }
    }

    @ViewBuilder
    private var shareMenuButton: some View {
        if let shareURL {
            ShareLink(item: shareURL, subject: Text(fullMeta.name), message: Text(shareText)) {
                Label("Share", systemImage: "square.and.arrow.up")
            }
        } else {
            ShareLink(item: shareText) {
                Label("Share", systemImage: "square.and.arrow.up")
            }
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
            .font(.caption.weight(.semibold))
            .foregroundStyle(LumenfinTheme.fgPrimary)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(LumenfinTheme.surfaceHover, in: Capsule())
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

    @ViewBuilder
    private var ratingButton: some View {
        if fullMeta.canRate {
            let stars = store.rating(for: fullMeta)
            Button {
                showRating = true
            } label: {
                Label(stars.map { "\($0.rawValue)/5" } ?? L10n.tr(.rateTitle),
                      systemImage: stars == nil ? "star" : "star.fill")
                    .font(.subheadline.bold())
                    .foregroundStyle(stars == nil ? LumenfinTheme.fgPrimary : LumenfinTheme.action)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 7)
                    .background(LumenfinTheme.surfaceHover, in: Capsule())
                    .frame(minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(L10n.tr(.rateTitle))
            .accessibilityValue(stars.map { "\($0.rawValue)/5" } ?? "")
        }
    }

    private var metadataSummaryRow: some View {
        HStack(spacing: 12) {
            if let year = nonEmptyTrimmed(fullMeta.year) {
                Text(year)
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
            }

            if let runtime = fullMeta.formattedRuntime {
                Text(runtime)
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
            }

            if let rating = nonEmptyTrimmed(fullMeta.rating) {
                HStack(spacing: 5) {
                    Text("IMDb")
                        .font(.system(size: 11, weight: .black))
                        .foregroundStyle(Color.black)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 2)
                        .background(
                            RoundedRectangle(cornerRadius: 3.5, style: .continuous)
                                .fill(LumenfinTheme.imdbGold)
                        )

                    Text(rating)
                        .font(.system(size: 15, weight: .bold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.isLight ? LumenfinTheme.fgPrimary : LumenfinTheme.imdbGold)
                }
            }

            if isMediaWatched {
                Image(systemName: "checkmark.circle.fill")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.action)
                    .accessibilityLabel("Watched")
            }

            if let cert = resolvedCertification {
                Text(cert)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .overlay(
                        RoundedRectangle(cornerRadius: 5, style: .continuous)
                            .strokeBorder(LumenfinTheme.borderMedium, lineWidth: 1)
                    )
            }

            Spacer(minLength: 0)
        }
    }

    private func titleWatchStatsRow(_ stats: TitleStats) -> some View {
        HStack(spacing: 7) {
            Image(systemName: "chart.bar.xaxis")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgSecondary)

            Text(WatchStatsFormatter.detailSummary(stats))
                .font(.subheadline.weight(.medium))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .fixedSize(horizontal: false, vertical: true)

            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("detail-watch-stats")
    }

    private var creditsLinesSection: some View {
        VStack(alignment: .leading, spacing: 6) {
            if !fullMeta.directors.isEmpty {
                creditLine(label: "Director", names: fullMeta.directors)
            }
            if !fullMeta.writers.isEmpty {
                creditLine(label: "Writer", names: fullMeta.writers)
            }
        }
    }

    @ViewBuilder
    private func creditLine(label: String, names: [String]) -> some View {
        let joined = names.joined(separator: ", ")
        let lineText = Text("\(label): ")
            .font(.system(size: 14, weight: .medium))
            .foregroundStyle(LumenfinTheme.fgSecondary)
            + Text(joined)
            .font(.system(size: 14, weight: .regular))
            .foregroundStyle(LumenfinTheme.fgPrimary)

        if names.count == 1, let single = names.first {
            Button {
                router.openSearch(query: single)
            } label: {
                lineText
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .buttonStyle(.plain)
        } else {
            Menu {
                ForEach(names, id: \.self) { person in
                    Button {
                        router.openSearch(query: person)
                    } label: {
                        Label("Search \(person)", systemImage: "magnifyingglass")
                    }
                }
            } label: {
                lineText
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .buttonStyle(.plain)
        }
    }

    private func synopsisSection(_ description: String) -> some View {
        let isLong = description.count > 190
        return VStack(alignment: .leading, spacing: 6) {
            Text(description)
                .font(.body)
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineSpacing(3)
                .lineLimit(isLong && !isSynopsisExpanded ? 4 : nil)
                .fixedSize(horizontal: false, vertical: true)

            if isLong {
                Button {
                    withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.2)) {
                        isSynopsisExpanded.toggle()
                    }
                } label: {
                    Text(isSynopsisExpanded ? "Less" : "More")
                        .font(.subheadline.weight(.semibold))
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
                .buttonStyle(.plain)
            }
        }
    }

    private var castSection: some View {
        let members = Array(mergedCastMembers.prefix(20))
        return VStack(alignment: .leading, spacing: 14) {
            Text(L10n.tr(.detailsCast))
                .font(.title2.bold())
                .accessibilityAddTraits(.isHeader)
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .padding(.horizontal, 16)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 14) {
                    ForEach(members) { member in
                        Button {
                            router.openSearch(query: member.name)
                        } label: {
                            castMemberCard(member)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 16)
            }
        }
    }

    @ScaledMetric(relativeTo: .footnote) private var castWidth: CGFloat = 96

    private func castMemberCard(_ member: CastMember) -> some View {
        VStack(spacing: 8) {
            Group {
                if let photoURL = member.photo {
                    CachedAsyncImage(url: photoURL, maxPixelSize: 240) { image in
                        image
                            .resizable()
                            .scaledToFill()
                    } placeholder: {
                        castInitialsAvatar(member.initials)
                    }
                } else {
                    castInitialsAvatar(member.initials)
                }
            }
            .frame(width: 76, height: 76)
            .clipShape(Circle())
            .overlay(
                Circle()
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
            )

            VStack(spacing: 2) {
                Text(member.name)
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(2, reservesSpace: true)
                    .truncationMode(.tail)

                if let character = member.character, !character.isEmpty {
                    Text(character)
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .lineLimit(2)
                        .truncationMode(.tail)
                }
            }
            .multilineTextAlignment(.center)
            .frame(width: castWidth)
        }
    }

    private func castInitialsAvatar(_ initials: String) -> some View {
        ZStack {
            LinearGradient(
                colors: [LumenfinTheme.surfaceHover, LumenfinTheme.cardBg],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            Text(initials)
                .font(.system(size: 22, weight: .semibold, design: .rounded))
                .foregroundStyle(LumenfinTheme.fgSecondary)
        }
    }

    private var trailersSection: some View {
        let trailers = filteredTrailers
        let types = trailerTypes

        return VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                Text(L10n.tr(.detailsTrailers))
                    .font(.title2.bold())
                    .accessibilityAddTraits(.isHeader)
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                if !types.isEmpty {
                    Menu {
                        if types.count > 1 {
                            Button {
                                selectedTrailerType = nil
                            } label: {
                                HStack {
                                    Text("All")
                                    if selectedTrailerType == nil {
                                        Image(systemName: "checkmark")
                                    }
                                }
                            }
                        }

                        ForEach(types, id: \.self) { type in
                            Button {
                                selectedTrailerType = type
                            } label: {
                                HStack {
                                    Text(type)
                                    if effectiveTrailerFilterLabel == type {
                                        Image(systemName: "checkmark")
                                    }
                                }
                            }
                        }
                    } label: {
                        HStack(spacing: 6) {
                            Text(effectiveTrailerFilterLabel)
                                .font(.system(size: 13.5, weight: .semibold))
                            Image(systemName: "chevron.down")
                                .font(.system(size: 11, weight: .semibold))
                        }
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .padding(.horizontal, 13)
                        .padding(.vertical, 6)
                        .background(LumenfinTheme.surface, in: Capsule())
                        .overlay(
                            Capsule()
                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
                        )
                    }
                    .buttonStyle(.plain)
                }

                Spacer()
            }
            .padding(.horizontal, 16)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 12) {
                    ForEach(trailers) { trailer in
                        Button {
                            openURL(trailer.url)
                        } label: {
                            trailerCard(trailer)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 16)
            }
        }
    }

    private func trailerCard(_ trailer: MediaTrailer) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            Color.clear
                .frame(width: 196, height: 110)
                .overlay {
                    if !trailer.thumbnailURLs.isEmpty {
                        CachedAsyncImage(urls: trailer.thumbnailURLs, maxPixelSize: 540) { image in
                            image
                                .resizable()
                                .scaledToFill()
                        } placeholder: {
                            trailerPlaceholder
                        }
                    } else {
                        trailerPlaceholder
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
                )

            Text(trailer.title)
                .font(.system(size: 13.5, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(width: 196, alignment: .leading)
        }
    }

    private var trailerPlaceholder: some View {
        ZStack {
            LumenfinTheme.cardBg
            Image(systemName: "play.fill")
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgSecondary)
        }
    }

    private var detailsTableSection: some View {
        let rows = detailRows
        return VStack(alignment: .leading, spacing: 6) {
            Text(fullMeta.isSeries ? L10n.tr(.detailsSeriesDetails) : L10n.tr(.detailsMovieDetails))
                .font(.title2.bold())
                .accessibilityAddTraits(.isHeader)
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .padding(.bottom, 4)

            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                    HStack(alignment: .firstTextBaseline, spacing: 16) {
                        Text(row.label)
                            .font(.system(size: 14.5, weight: .regular))
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        Spacer(minLength: 12)

                        Text(row.value)
                            .font(.system(size: 14.5, weight: .medium))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .multilineTextAlignment(.trailing)
                    }
                    .padding(.vertical, 13)

                    if index < rows.count - 1 {
                        Rectangle()
                            .fill(LumenfinTheme.borderSubtle)
                            .frame(height: 0.5)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var episodesSection: some View {
        let episodes = displayedEpisodes
        let today = CalendarYMD.today()
        let focusInfo = trimmedEpisodeQuery.isEmpty ? focusEpisodeInfo(in: episodes, today: today) : nil

        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 10) {
                Text(L10n.tr(.detailsEpisodes))
                    .font(.title2.bold())
                    .accessibilityAddTraits(.isHeader)
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer()

                if let focusInfo, focusInfo.index > 0 {
                    let focusCode = focusInfo.episode.shortCode.isEmpty
                        ? String(format: "E%02d", focusInfo.episode.episode)
                        : focusInfo.episode.shortCode
                    Button {
                        triggerLightHaptic()
                        requestEpisodeScroll(to: focusInfo.episode)
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: "arrow.down.to.line")
                                .font(.system(size: 11, weight: .semibold))
                            Text("Jump to \(focusCode)")
                                .font(.caption.weight(.semibold).monospacedDigit())
                        }
                        .foregroundStyle(LumenfinTheme.accent)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(
                            Capsule()
                                .fill(LumenfinTheme.accentSoft)
                                .overlay(
                                    Capsule()
                                        .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 0.75)
                                )
                        )
                    }
                    .buttonStyle(.plain)
                }

                if isLoadingMeta && fullMeta.seasons.isEmpty {
                    ProgressView()
                        .controlSize(.small)
                        .tint(LumenfinTheme.fgSecondary)
                }
            }

            episodeNotificationsRow

            if isLoadingMeta && fullMeta.seasons.isEmpty {
                episodeSkeletonList
            } else if !fullMeta.seasons.isEmpty {
                let watchSnapshot = store.detailWatchSnapshot(for: fullMeta, on: today)
                if trimmedEpisodeQuery.isEmpty {
                    seasonPickerRow(watchSnapshot: watchSnapshot)

                    if isSeasonPostersVisible {
                        seasonPostersRail(watchSnapshot: watchSnapshot)
                    }
                }

                episodeSearchBar

                if episodes.isEmpty {
                    Text("No episodes match \"\(trimmedEpisodeQuery)\".")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .padding(16)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(LumenfinTheme.surface)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
                                )
                        )
                } else {
                    LazyVStack(spacing: 10) {
                        ForEach(episodes) { episode in
                            episodeRow(
                                episode,
                                watchSnapshot: watchSnapshot,
                                showSeasonCode: !trimmedEpisodeQuery.isEmpty,
                                today: today,
                                isFocused: focusInfo?.episode.id == episode.id && (focusInfo?.index ?? 0) > 0
                            )
                            .id(episodeScrollId(episode))
                        }
                    }
                }
            } else {
                Text("No episodes available from installed metadata add-ons.")
                    .font(.subheadline)
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .padding(16)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
                            )
                    )
            }
        }
    }

    private var episodeNotificationsRow: some View {
        let enabled = isEpisodeNotificationsEnabled
        return notificationToggleRow(
            title: L10n.tr(.detailsEpisodeNotifications),
            statusText: enabled
                ? L10n.tr(.detailsEpisodeNotificationsOn)
                : L10n.tr(.detailsEpisodeNotificationsOff),
            enabled: enabled,
            tintColor: enabled ? LumenfinTheme.accent : LumenfinTheme.fgSecondary,
            softColor: enabled ? LumenfinTheme.accentSoft : LumenfinTheme.surfaceHover,
            borderColor: enabled ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
            action: handleToggleEpisodeNotifications
        )
    }

    private var digitalReleaseNotificationsRow: some View {
        let enabled = isReleaseNotificationsEnabled
        let delivered = enabled && isReleaseNotificationDelivered
        let statusText: String = {
            if delivered {
                return L10n.tr(.detailsDigitalReleaseAvailable)
            }
            return enabled
                ? L10n.tr(.detailsDigitalReleaseNotificationsOn)
                : L10n.tr(.detailsDigitalReleaseNotificationsOff)
        }()
        return notificationToggleRow(
            title: L10n.tr(.detailsDigitalReleaseNotifications),
            statusText: statusText,
            enabled: enabled,
            tintColor: delivered ? LumenfinTheme.action : (enabled ? LumenfinTheme.accent : LumenfinTheme.fgSecondary),
            softColor: delivered ? LumenfinTheme.actionSoft : (enabled ? LumenfinTheme.accentSoft : LumenfinTheme.surfaceHover),
            borderColor: delivered ? LumenfinTheme.actionBorder : (enabled ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle),
            action: handleToggleReleaseNotifications
        )
    }

    private func notificationToggleRow(
        title: String,
        statusText: String,
        enabled: Bool,
        tintColor: Color,
        softColor: Color,
        borderColor: Color,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: enabled ? "bell.fill" : "bell")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(tintColor)
                    .frame(width: 30, height: 30)
                    .background(
                        Circle()
                            .fill(softColor)
                    )

                VStack(alignment: .leading, spacing: 3) {
                    Text(title)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)

                    Text(statusText)
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(tintColor)
                        .lineLimit(1)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 2)
                        .background(
                            Capsule()
                                .fill(softColor)
                                .overlay(
                                    Capsule()
                                        .strokeBorder(borderColor, lineWidth: 0.75)
                                )
                        )
                }

                Spacer(minLength: 8)

                Image(systemName: enabled ? "checkmark.circle.fill" : "bell.badge")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(enabled ? tintColor : LumenfinTheme.fgMuted)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(LumenfinTheme.surface)
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(borderColor, lineWidth: 0.75)
                    )
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityValue(statusText)
    }

    private func seasonPostersRail(watchSnapshot: DetailWatchSnapshot) -> some View {
        let currentSeason = activeSeason
        return ScrollViewReader { proxy in
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 10) {
                    ForEach(fullMeta.seasons, id: \.self) { season in
                        seasonPosterCard(
                            season: season,
                            isSelected: season == currentSeason,
                            stats: watchSnapshot.seasonStats(for: season)
                        )
                        .id(season)
                    }
                }
                .padding(.vertical, 2)
            }
            .onAppear {
                if let currentSeason {
                    proxy.scrollTo(currentSeason, anchor: .center)
                }
            }
            .onChange(of: currentSeason) { _, nextSeason in
                if let nextSeason {
                    withAnimation(.easeInOut(duration: 0.25)) {
                        proxy.scrollTo(nextSeason, anchor: .center)
                    }
                }
            }
            .onChange(of: fullMeta.seasons) { _, _ in
                if let currentSeason {
                    proxy.scrollTo(currentSeason, anchor: .center)
                }
            }
        }
    }

    private func seasonPosterCard(
        season: Int,
        isSelected: Bool,
        stats: SeasonWatchSummary
    ) -> some View {
        let posterURL = enrichment.seasonPosters[season] ?? fullMeta.poster
        let label = season == 0 ? "Specials" : "Season \(season)"
        let countSummary: String = {
            guard stats.total > 0 else { return "" }
            if stats.allReleasedWatched {
                return "\(stats.total)/\(stats.total)"
            }
            if stats.watched > 0 {
                return "\(stats.watched)/\(stats.total)"
            }
            return "\(stats.total) ep"
        }()

        return Button {
            triggerLightHaptic()
            selectSeason(season)
        } label: {
            ZStack(alignment: .bottomLeading) {
                Color.clear
                    .frame(width: 82, height: 122)
                    .overlay {
                        if let posterURL {
                            CachedAsyncImage(url: posterURL, maxPixelSize: 280) { image in
                                image
                                    .resizable()
                                    .scaledToFill()
                            } placeholder: {
                                seasonPosterFallback(season: season)
                            }
                        } else {
                            seasonPosterFallback(season: season)
                        }
                    }

                LumenfinTheme.cardBottomScrim
                    .allowsHitTesting(false)

                VStack(alignment: .leading, spacing: 1) {
                    Text(label)
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(Color.white)
                        .lineLimit(1)

                    if !countSummary.isEmpty {
                        Text(countSummary)
                            .font(.system(size: 10, weight: .semibold).monospacedDigit())
                            .foregroundStyle(stats.allReleasedWatched ? LumenfinTheme.action : Color.white.opacity(0.75))
                            .lineLimit(1)
                    }
                }
                .padding(.horizontal, 7)
                .padding(.bottom, 6)
            }
            .frame(width: 82, height: 122)
            .overlay(alignment: .topTrailing) {
                if stats.allReleasedWatched {
                    Circle()
                        .fill(LumenfinTheme.action)
                        .frame(width: 18, height: 18)
                        .overlay {
                            Image(systemName: "checkmark")
                                .font(.system(size: 9, weight: .bold))
                                .foregroundStyle(Color.white)
                        }
                        .padding(5)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(
                        isSelected ? LumenfinTheme.accent : LumenfinTheme.borderSubtle,
                        lineWidth: isSelected ? 2 : 0.75
                    )
            )
            .opacity(isSelected ? 1.0 : 0.82)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }

    private func seasonPosterFallback(season: Int) -> some View {
        ZStack {
            LumenfinTheme.cardBg
            Text(season == 0 ? "SP" : "S\(season)")
                .font(.headline.weight(.bold).monospacedDigit())
                .foregroundStyle(LumenfinTheme.fgSecondary)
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
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
                )
        )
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
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(LumenfinTheme.surface)
                )
            }
        }
        .redacted(reason: .placeholder)
        .accessibilityHidden(true)
    }

    private func seasonPickerRow(watchSnapshot: DetailWatchSnapshot) -> some View {
        let currentSeason = activeSeason
        let stats = currentSeason.map { watchSnapshot.seasonStats(for: $0) }
        let seasonTitle: String = {
            guard let currentSeason else { return "Season" }
            return currentSeason == 0 ? "Specials" : "Season \(currentSeason)"
        }()

        return HStack(spacing: 10) {
            Menu {
                ForEach(fullMeta.seasons, id: \.self) { season in
                    Button {
                        selectSeason(season)
                    } label: {
                        HStack {
                            Text(season == 0 ? "Specials" : "Season \(season)")
                            if season == currentSeason {
                                Image(systemName: "checkmark")
                            }
                        }
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    Text(seasonTitle)
                        .font(.system(size: 14, weight: .semibold))
                    Image(systemName: "chevron.down")
                        .font(.system(size: 11, weight: .semibold))
                }
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(LumenfinTheme.surface, in: Capsule())
                .overlay(
                    Capsule()
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
                )
            }
            .buttonStyle(.plain)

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

            if fullMeta.seasons.count > 1 {
                Button {
                    triggerLightHaptic()
                    withAnimation(reduceMotion ? nil : .easeInOut(duration: 0.2)) {
                        prefersSeasonPosters = !isSeasonPostersVisible
                    }
                } label: {
                    Image(systemName: isSeasonPostersVisible ? "rectangle.stack.fill" : "rectangle.stack")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(isSeasonPostersVisible ? LumenfinTheme.accent : LumenfinTheme.fgSecondary)
                        .frame(width: 34, height: 34)
                        .background(
                            isSeasonPostersVisible ? LumenfinTheme.accentSoft : LumenfinTheme.surface,
                            in: Circle()
                        )
                        .overlay(
                            Circle()
                                .strokeBorder(
                                    isSeasonPostersVisible ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                    lineWidth: 0.75
                                )
                        )
                }
                .buttonStyle(.plain)
                .accessibilityLabel(L10n.tr(.detailsSeasons))
            }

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
                    Image(systemName: stats.allReleasedWatched ? "checkmark.circle.fill" : "ellipsis")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(stats.allReleasedWatched ? LumenfinTheme.action : LumenfinTheme.fgSecondary)
                        .frame(width: 34, height: 34)
                        .background(LumenfinTheme.surface, in: Circle())
                        .overlay(
                            Circle()
                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
                        )
                }
                .accessibilityLabel("Season Watched Options")
            }
        }
    }

    private func episodeRow(
        _ episode: VideoEpisode,
        watchSnapshot: DetailWatchSnapshot,
        showSeasonCode: Bool,
        today: CalendarYMD,
        isFocused: Bool
    ) -> some View {
        let episodeHistory = watchSnapshot.historyEntry(for: episode)
        let watched = watchSnapshot.isWatched(episode)
        let episodeCompletions = episodeHistory?.completions ?? (watched ? 1 : 0)
        let rawProgress = episodeHistory?.progress ?? 0
        let inProgress: Double = (!watched && rawProgress > 0.01) ? rawProgress : 0
        let shouldBlurSpoiler = store.blurUnwatched && !watched
        let parsedReleaseDate = episode.released.flatMap { CalendarYMD.parse($0) }
        let isUpcoming = parsedReleaseDate?.isFuture(from: today) ?? false
        let isTBA = parsedReleaseDate == nil
        let badgeCode = showSeasonCode && !episode.shortCode.isEmpty
            ? episode.shortCode
            : String(format: "E%02d", episode.episode)
        let hasEarlierUnwatched = watchSnapshot.hasUnwatchedEpisodesBefore(episode)
        let seasonStats = watchSnapshot.seasonStats(for: episode.season)
        let seasonName = episode.season == 0 ? "Specials" : "Season \(episode.season)"
        let episodeKey = EpisodeKey(season: episode.season, episode: episode.episode)
        let episodeRating = enrichment.episodeRatings[episodeKey] ?? episode.rating
        let episodeRuntime = enrichment.episodeRuntimes[episodeKey]
            ?? episode.runtime.flatMap { Int($0).flatMap(DetailsEnrichmentService.formatRuntimeMinutes) ?? $0 }
        let offlineDownloadItem = offlineDownload(for: episode)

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
                        HStack(spacing: 5) {
                            Text(badgeCode)
                                .font(.caption2.weight(.bold).monospacedDigit())
                                .foregroundStyle(watched ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                                .fixedSize()
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule()
                                        .fill(watched ? LumenfinTheme.actionSoft : LumenfinTheme.surfaceHover)
                                        .overlay(
                                            Capsule()
                                                .strokeBorder(
                                                    watched ? LumenfinTheme.actionBorder : Color.clear,
                                                    lineWidth: 0.75
                                                )
                                        )
                                )

                            if episodeCompletions > 0 {
                                Text("Watched \(episodeCompletions)×")
                                    .font(.caption2.weight(.bold).monospacedDigit())
                                    .foregroundStyle(LumenfinTheme.action)
                                    .fixedSize()
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Capsule().fill(LumenfinTheme.actionSoft))
                            }

                            if !watched && inProgress > 0.01 {
                                Text("\(Int((min(max(inProgress, 0.01), 0.99) * 100).rounded()))%")
                                    .font(.caption2.weight(.bold).monospacedDigit())
                                    .foregroundStyle(LumenfinTheme.accent)
                                    .fixedSize()
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Capsule().fill(LumenfinTheme.accentSoft))
                            } else if !watched && isUpcoming {
                                Text("Upcoming")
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
                            } else if !watched && isTBA {
                                Text("TBA")
                                    .font(.system(size: 9, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.fgSecondary)
                                    .fixedSize()
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(
                                        Capsule()
                                            .fill(LumenfinTheme.surfaceHover)
                                            .overlay(
                                                Capsule()
                                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                            )
                                    )
                            }

                            if offlineDownloadItem != nil {
                                Image(systemName: "arrow.down.circle.fill")
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(LumenfinTheme.action)
                                    .accessibilityLabel(L10n.tr(.downloadsCompleted))
                            }

                            if let episodeRating, !episodeRating.isEmpty {
                                HStack(spacing: 2) {
                                    Image(systemName: "star.fill")
                                        .font(.system(size: 8.5, weight: .bold))
                                    Text(episodeRating)
                                        .font(.caption2.weight(.bold).monospacedDigit())
                                }
                                .foregroundStyle(LumenfinTheme.imdbGold)
                                .fixedSize()
                            }

                            if let episodeRuntime, !episodeRuntime.isEmpty {
                                Text(episodeRuntime)
                                    .font(.caption2.weight(.medium).monospacedDigit())
                                    .foregroundStyle(LumenfinTheme.fgTertiary)
                                    .fixedSize()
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

                        if let desc = nonEmptyTrimmed(episode.description) {
                            Text(desc)
                                .font(.caption)
                                .foregroundStyle(watched ? LumenfinTheme.fgMuted : LumenfinTheme.fgSecondary)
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
                    .foregroundStyle(watched ? LumenfinTheme.action : LumenfinTheme.fgTertiary)
                    .frame(width: 32, height: 32)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(watched ? "Mark \(badgeCode) as Unwatched" : "Mark \(badgeCode) as Watched")
            .accessibilityIdentifier("episode-watch-toggle-\(episode.id)")
        }
        .padding(10)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(LumenfinTheme.surface)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .strokeBorder(
                    watched
                        ? LumenfinTheme.actionBorder.opacity(0.6)
                        : (isFocused ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle),
                    lineWidth: isFocused && !watched ? 1 : 0.75
                )
        )
        .contextMenu {
            if let offlineDownloadItem {
                Button {
                    triggerLightHaptic()
                    _ = store.startOfflinePlayback(for: offlineDownloadItem)
                } label: {
                    Label(L10n.tr(.downloadsPlayOffline), systemImage: "arrow.down.circle.fill")
                }

                Divider()
            }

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
        let thumbURLs = fullMeta.episodeArtworkURLs(for: episode)
        let clampedProgress = min(max(progress, 0), 1)

        return Color.clear
            .frame(width: 112, height: 63)
            .overlay {
                CachedAsyncImage(
                    urls: thumbURLs,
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
                    .foregroundStyle(Color.white)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 3)
                    .background(
                        Capsule()
                            .fill(LumenfinTheme.overlayBadge)
                            .overlay(
                                Capsule()
                                    .strokeBorder(Color.white.opacity(0.18), lineWidth: 1)
                            )
                    )
                } else {
                    Circle()
                        .fill(LumenfinTheme.overlayBadge)
                        .frame(width: 28, height: 28)
                        .overlay {
                            Image(systemName: "play.fill")
                                .font(.system(size: 11, weight: .bold))
                                .foregroundStyle(Color.white)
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
                                        .fill(Color.white)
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
                    .strokeBorder(
                        watched ? LumenfinTheme.actionBorder.opacity(0.6) : LumenfinTheme.borderSubtle,
                        lineWidth: 0.75
                    )
            )
    }

    private func triggerLightHaptic() {
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }

    private func nonEmptyTrimmed(_ raw: String?) -> String? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty
        else {
            return nil
        }
        return trimmed
    }

    private func episodeScrollId(_ episode: VideoEpisode) -> String {
        "episode::\(episode.id)"
    }

    private func requestEpisodeScroll(to episode: VideoEpisode) {
        episodeScrollToken += 1
        episodeScrollRequest = EpisodeScrollRequest(
            token: episodeScrollToken,
            episodeId: episodeScrollId(episode)
        )
    }

    private func selectSeason(_ season: Int) {
        let changed = activeSeason != season
        hasUserSelectedSeason = true
        selectedSeason = season
        store.setRememberedSeason(season, for: fullMeta.id)

        if changed && trimmedEpisodeQuery.isEmpty {
            let seasonEpisodes = fullMeta.episodes(in: season)
            let today = CalendarYMD.today()
            if let focus = focusEpisodeInfo(in: seasonEpisodes, today: today),
               focus.index > 0
            {
                requestEpisodeScroll(to: focus.episode)
            }
        }
    }

    private func focusEpisodeInfo(
        in episodes: [VideoEpisode],
        today: CalendarYMD
    ) -> (index: Int, episode: VideoEpisode)? {
        guard !episodes.isEmpty else { return nil }

        if let history = historyEntry, !history.watched, history.progress > 0 {
            if let idx = episodes.firstIndex(where: { $0.id == history.videoId }) {
                return (idx, episodes[idx])
            }
            if let season = history.season,
               let epNum = history.episode,
               let idx = episodes.firstIndex(where: { $0.season == season && $0.episode == epNum })
            {
                return (idx, episodes[idx])
            }
        }

        if let idx = episodes.firstIndex(where: { episode in
            guard let epHistory = store.historyEntry(for: fullMeta, episode: episode) else {
                return false
            }
            return !epHistory.watched && epHistory.progress > 0.01
        }) {
            return (idx, episodes[idx])
        }

        if let idx = episodes.firstIndex(where: { episode in
            let epHistory = store.historyEntry(for: fullMeta, episode: episode)
            let watched = epHistory?.watched ?? store.isEpisodeWatched(for: fullMeta, episode: episode)
            let parsedRelease = episode.released.flatMap { CalendarYMD.parse($0) }
            let isUpcoming = parsedRelease?.isFuture(from: today) ?? false
            return !watched && !isUpcoming
        }) {
            return (idx, episodes[idx])
        }

        return (0, episodes[0])
    }

    private func offlineDownload(for episode: VideoEpisode) -> DownloadItem? {
        if let item = store.downloadManager.localVideoDownload(metaId: fullMeta.id, videoId: episode.id) {
            return item
        }
        if initialMeta.id != fullMeta.id {
            return store.downloadManager.localVideoDownload(metaId: initialMeta.id, videoId: episode.id)
        }
        return nil
    }

    private func handleToggleEpisodeNotifications() {
        triggerLightHaptic()
        let appStore = store
        let targetMeta = fullMeta
        Task { @MainActor in
            _ = await appStore.toggleEpisodeNotifications(for: targetMeta)
        }
    }

    private func handleToggleReleaseNotifications() {
        triggerLightHaptic()
        let appStore = store
        let targetMeta = fullMeta
        Task { @MainActor in
            _ = await appStore.toggleReleaseNotifications(for: targetMeta)
        }
    }

    private var episodeThumbnailFallback: some View {
        ZStack {
            LumenfinTheme.cardBg
            Image(systemName: "play.rectangle.fill")
                .font(.title3)
                .foregroundStyle(LumenfinTheme.fgMuted)
        }
    }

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
        return "\(remainingMinutes)m left"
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
        let generation = store.detailGeneration
        do {
            let loaded = try await store.fetchFullMeta(for: initialMeta)
            guard !Task.isCancelled, generation == store.detailGeneration else { return }
            if loaded.id == fullMeta.id, loaded.kind == fullMeta.kind {
                fullMeta = fullMeta.mergedPreservingRicher(with: loaded)
            } else {
                fullMeta = loaded
            }
            applyDefaultSeason(for: fullMeta)
            store.rememberDetails(fullMeta)
        } catch is CancellationError {
            return
        } catch {
            metaLoadError = error.localizedDescription
        }
        isLoadingMeta = false
        let fresh = await store.enrichDetails(for: fullMeta)
        guard !Task.isCancelled, generation == store.detailGeneration, !fresh.isEmpty else { return }
        fullMeta.details = fresh.merged(with: enrichment)
        store.rememberDetails(fullMeta)
    }

    private var warmVideoId: String? {
        guard !isLoadingMeta, fullMeta.kind != "local", !canDirectResume, primaryOfflineDownload == nil else {
            return nil
        }
        return fullMeta.isCalendarSeries ? primaryEpisode?.id : fullMeta.primaryVideoId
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

private struct SaveToListSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    let meta: MediaMeta

    @State private var newListName = ""
    @State private var errorMessage: String?

    private var inFavorites: Bool {
        store.isInFavorites(meta)
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    Button {
                        store.toggleFavorites(meta)
                    } label: {
                        HStack(spacing: 12) {
                            Image(systemName: inFavorites ? "heart.fill" : "heart")
                                .font(.system(size: 16, weight: .semibold))
                                .foregroundStyle(inFavorites ? LumenfinTheme.action : LumenfinTheme.fgSecondary)
                                .frame(width: 24)

                            Text("Favorites")
                                .font(.body.weight(.medium))
                                .foregroundStyle(inFavorites ? LumenfinTheme.action : LumenfinTheme.fgPrimary)

                            Spacer()

                            if inFavorites {
                                Image(systemName: "checkmark")
                                    .font(.system(size: 14, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.action)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(inFavorites ? "Remove from Favorites" : "Add to Favorites")
                }

                if !store.activeCustomLists.isEmpty {
                    Section("Your Lists") {
                        ForEach(store.activeCustomLists) { list in
                            let isMember = store.isInList(list.id, meta: meta)
                            Button {
                                store.toggleListItem(list.id, meta: meta)
                            } label: {
                                HStack(spacing: 12) {
                                    Image(systemName: "list.bullet")
                                        .font(.system(size: 15, weight: .semibold))
                                        .foregroundStyle(isMember ? LumenfinTheme.action : LumenfinTheme.fgSecondary)
                                        .frame(width: 24)

                                    Text(list.name)
                                        .font(.body.weight(.medium))
                                        .foregroundStyle(isMember ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                                        .lineLimit(1)

                                    Spacer()

                                    if isMember {
                                        Image(systemName: "checkmark")
                                            .font(.system(size: 14, weight: .bold))
                                            .foregroundStyle(LumenfinTheme.action)
                                    }
                                }
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                Section {
                    TextField("New list name", text: $newListName)
                        .submitLabel(.done)
                        .onSubmit(createAndAttach)
                        .accessibilityLabel("New list name")

                    Button {
                        createAndAttach()
                    } label: {
                        Label("Create & Add", systemImage: "plus.circle.fill")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.accent)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(newListName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityLabel("Create and Add List")
                } header: {
                    Text("New List")
                } footer: {
                    if let errorMessage {
                        Text(errorMessage)
                            .foregroundStyle(LumenfinTheme.danger)
                    } else {
                        Text("Creates the list and saves \"\(meta.name)\" to it.")
                    }
                }
            }
            .navigationTitle("Save to List")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") {
                        dismiss()
                    }
                    .fontWeight(.semibold)
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func createAndAttach() {
        do {
            _ = try store.createCustomList(name: newListName, attachMeta: meta)
            newListName = ""
            errorMessage = nil
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
