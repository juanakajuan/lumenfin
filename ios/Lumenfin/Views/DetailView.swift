import SwiftUI
import UIKit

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

    private struct DetailRowItem: Identifiable {
        let id: String
        let label: String
        let value: String
    }

    private struct ScrollHeaderMetrics: Equatable {
        let collapsed: Bool
        let topBarHeight: CGFloat
    }

    private static let heroHeight: CGFloat = 465
    private static let headerCollapseThreshold: CGFloat = 335

    @State private var fullMeta: MediaMeta
    @State private var isLoadingMeta = true
    @State private var metaLoadError: String?
    @State private var selectedSeason: Int?
    @State private var hasUserSelectedSeason = false
    @State private var isSynopsisExpanded = false
    @State private var episodeSearchQuery = ""
    @State private var selectedTrailerType: String?
    @State private var isHeaderCollapsed = false
    @State private var topBarHeight: CGFloat = 108
    @State private var streamPickerTarget: StreamPickerTarget?

    public init(meta: MediaMeta, initialEpisodeId: String? = nil) {
        self.initialMeta = meta
        self.initialEpisodeId = initialEpisodeId
        self._fullMeta = State(initialValue: meta)
    }

    // MARK: - Derived State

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

    private var detailRows: [DetailRowItem] {
        var rows: [DetailRowItem] = []
        if let status = fullMeta.resolvedStatus {
            rows.append(DetailRowItem(id: "status", label: "Status", value: status))
        }
        if let year = fullMeta.year?.trimmingCharacters(in: .whitespacesAndNewlines), !year.isEmpty {
            rows.append(DetailRowItem(id: "release", label: "Release Info", value: year))
        }
        if let runtime = fullMeta.formattedRuntime {
            rows.append(DetailRowItem(id: "runtime", label: "Runtime", value: runtime))
        }
        if let cert = fullMeta.certification?.trimmingCharacters(in: .whitespacesAndNewlines), !cert.isEmpty {
            rows.append(DetailRowItem(id: "certification", label: "Certification", value: cert))
        }
        if let country = fullMeta.country?.trimmingCharacters(in: .whitespacesAndNewlines), !country.isEmpty {
            rows.append(DetailRowItem(id: "country", label: "Origin Country", value: country))
        }
        if let lang = fullMeta.formattedOriginalLanguage {
            rows.append(DetailRowItem(id: "language", label: "Original Language", value: lang))
        }
        if let awards = fullMeta.awards?.trimmingCharacters(in: .whitespacesAndNewlines), !awards.isEmpty {
            rows.append(DetailRowItem(id: "awards", label: "Awards", value: awards))
        }
        return rows
    }

    private var hasMetadataRow: Bool {
        let hasYear = !(fullMeta.year?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        let hasRuntime = fullMeta.formattedRuntime != nil
        let hasCert = !(fullMeta.certification?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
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

    // MARK: - Body

    public var body: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 0) {
                heroSection

                VStack(alignment: .leading, spacing: 22) {
                    VStack(alignment: .leading, spacing: 16) {
                        primaryActionBar

                        if let metaLoadError {
                            metaErrorBanner(message: metaLoadError)
                        }

                        if hasMetadataRow {
                            metadataSummaryRow
                        }

                        if !fullMeta.directors.isEmpty || !fullMeta.writers.isEmpty {
                            creditsLinesSection
                        }

                        if let description = fullMeta.description?.trimmingCharacters(in: .whitespacesAndNewlines),
                           !description.isEmpty
                        {
                            synopsisSection(description)
                        }
                    }
                    .padding(.horizontal, 16)

                    if fullMeta.isSeries {
                        episodesSection
                            .padding(.horizontal, 16)
                    }

                    if !fullMeta.resolvedCastMembers.isEmpty {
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
            let collapsed = (geo.contentOffset.y + insetTop) > Self.headerCollapseThreshold
            return ScrollHeaderMetrics(collapsed: collapsed, topBarHeight: insetTop)
        } action: { _, metrics in
            if metrics.topBarHeight > 44, abs(metrics.topBarHeight - topBarHeight) > 0.5 {
                topBarHeight = metrics.topBarHeight
            }
            if metrics.collapsed != isHeaderCollapsed {
                withAnimation(.easeInOut(duration: 0.2)) {
                    isHeaderCollapsed = metrics.collapsed
                }
            }
        }
        .ignoresSafeArea(edges: .top)
        .overlay(alignment: .top) {
            if isHeaderCollapsed {
                VStack(spacing: 0) {
                    Color.black
                        .frame(height: topBarHeight)
                    Rectangle()
                        .fill(Color.white.opacity(0.12))
                        .frame(height: 0.5)
                }
                .ignoresSafeArea(edges: .top)
                .allowsHitTesting(false)
                .transition(.opacity)
            }
        }
        .background(Color.black.ignoresSafeArea())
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
                        store.toggleLibrary(fullMeta)
                    } label: {
                        Image(systemName: inLibrary ? "checkmark" : "plus")
                            .font(.system(size: 16, weight: .semibold))
                    }
                    .tint(inLibrary ? LumenfinTheme.action : .white)
                    .accessibilityLabel(inLibrary ? "Remove from Library" : "Add to Library")
                    .transition(.opacity)
                }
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

    // MARK: - Collapsed Navigation Bar Title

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
                    .foregroundStyle(Color.white)
                    .lineLimit(1)
            }
        } else {
            Text(fullMeta.name)
                .font(.headline.weight(.bold))
                .foregroundStyle(Color.white)
                .lineLimit(1)
        }
    }

    // MARK: - Hero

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
                    .init(color: Color.black.opacity(0.92), location: 0.87),
                    .init(color: Color.black, location: 1.0),
                ],
                startPoint: .top,
                endPoint: .bottom
            )
            .allowsHitTesting(false)

            VStack(spacing: 10) {
                titleOrLogoView

                if !fullMeta.genres.isEmpty {
                    centeredGenresLine
                }
            }
            .padding(.horizontal, 20)
            .padding(.bottom, 10)
        }
        .frame(height: Self.heroHeight)
    }

    @ViewBuilder
    private var heroBackdropImage: some View {
        CachedAsyncImage(url: fullMeta.background ?? fullMeta.poster, maxPixelSize: 1280) { image in
            image
                .resizable()
                .scaledToFill()
        } placeholder: {
            Color(hex: 0x111114)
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

    private var centeredGenresLine: some View {
        let genres = Array(fullMeta.genres.prefix(4))
        return HStack(spacing: 6) {
            ForEach(Array(genres.enumerated()), id: \.offset) { index, genre in
                if index > 0 {
                    Text("•")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(Color.white.opacity(0.48))
                }
                Button {
                    router.openDiscover(kind: fullMeta.kind, genre: genre)
                } label: {
                    Text(genre)
                        .font(.system(size: 13.5, weight: .medium))
                        .foregroundStyle(Color.white.opacity(0.68))
                        .lineLimit(1)
                }
                .buttonStyle(.plain)
            }
        }
        .frame(maxWidth: .infinity, alignment: .center)
    }

    // MARK: - Primary Action Bar

    private var primaryActionBar: some View {
        HStack(spacing: 12) {
            Button(action: handlePrimaryPlay) {
                HStack(spacing: 8) {
                    Image(systemName: "play.fill")
                        .font(.system(size: 14, weight: .bold))
                    Text(primaryActionTitle)
                        .font(.system(size: 16, weight: .semibold))
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                }
                .foregroundStyle(Color.black)
                .frame(maxWidth: .infinity)
                .frame(height: 50)
                .background(Color.white, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(primaryActionTitle)

            Menu {
                Button {
                    triggerLightHaptic()
                    store.toggleLibrary(fullMeta)
                } label: {
                    Label(
                        inLibrary ? "Remove from Library" : "Add to Library",
                        systemImage: inLibrary ? "checkmark.circle.fill" : "plus"
                    )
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
                    .foregroundStyle(Color.white)
                    .frame(width: 50, height: 50)
                    .background(Color.white.opacity(0.14), in: Circle())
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
            .foregroundStyle(Color.white)
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .background(Color.white.opacity(0.14), in: Capsule())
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

    // MARK: - Metadata Summary, Credits & Synopsis

    private var metadataSummaryRow: some View {
        HStack(spacing: 12) {
            if let year = fullMeta.year?.trimmingCharacters(in: .whitespacesAndNewlines), !year.isEmpty {
                Text(year)
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(Color.white)
            }

            if let runtime = fullMeta.formattedRuntime {
                Text(runtime)
                    .font(.system(size: 15, weight: .bold))
                    .foregroundStyle(Color.white)
            }

            if let cert = fullMeta.certification?.trimmingCharacters(in: .whitespacesAndNewlines), !cert.isEmpty {
                Text(cert)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(Color.white.opacity(0.84))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .overlay(
                        RoundedRectangle(cornerRadius: 5, style: .continuous)
                            .strokeBorder(Color.white.opacity(0.32), lineWidth: 1)
                    )
            }

            if let rating = fullMeta.rating?.trimmingCharacters(in: .whitespacesAndNewlines), !rating.isEmpty {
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
                        .foregroundStyle(LumenfinTheme.imdbGold)
                }
            }

            if isMediaWatched {
                Image(systemName: "checkmark.circle.fill")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.action)
                    .accessibilityLabel("Watched")
            }

            Spacer(minLength: 0)
        }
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
            .foregroundStyle(Color.white.opacity(0.55))
            + Text(joined)
            .font(.system(size: 14, weight: .regular))
            .foregroundStyle(Color.white.opacity(0.92))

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
                .font(.system(size: 15, weight: .regular))
                .foregroundStyle(Color.white.opacity(0.88))
                .lineSpacing(4)
                .lineLimit(isSynopsisExpanded ? nil : 4)
                .fixedSize(horizontal: false, vertical: true)

            if isLong {
                Button {
                    withAnimation(.easeInOut(duration: 0.2)) {
                        isSynopsisExpanded.toggle()
                    }
                } label: {
                    Text(isSynopsisExpanded ? "Less" : "More")
                        .font(.system(size: 13.5, weight: .semibold))
                        .foregroundStyle(Color.white.opacity(0.55))
                }
                .buttonStyle(.plain)
            }
        }
    }

    // MARK: - Cast Section

    private var castSection: some View {
        let members = Array(fullMeta.resolvedCastMembers.prefix(20))
        return VStack(alignment: .leading, spacing: 14) {
            Text("Cast")
                .font(.system(size: 21, weight: .bold))
                .foregroundStyle(Color.white)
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
                    .strokeBorder(Color.white.opacity(0.08), lineWidth: 1)
            )

            VStack(spacing: 2) {
                Text(member.name)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(Color.white)
                    .lineLimit(1)
                    .truncationMode(.tail)

                if let character = member.character, !character.isEmpty {
                    Text(character)
                        .font(.system(size: 11.5, weight: .regular))
                        .foregroundStyle(Color.white.opacity(0.50))
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
            }
            .frame(width: 82)
        }
    }

    private func castInitialsAvatar(_ initials: String) -> some View {
        ZStack {
            LinearGradient(
                colors: [Color(hex: 0x26262B), Color(hex: 0x151518)],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            Text(initials)
                .font(.system(size: 22, weight: .semibold, design: .rounded))
                .foregroundStyle(Color.white.opacity(0.74))
        }
    }

    // MARK: - Trailers Section

    private var trailersSection: some View {
        let trailers = filteredTrailers
        let types = trailerTypes

        return VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 12) {
                Text("Trailers")
                    .font(.system(size: 21, weight: .bold))
                    .foregroundStyle(Color.white)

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
                        .foregroundStyle(Color.white.opacity(0.90))
                        .padding(.horizontal, 13)
                        .padding(.vertical, 6)
                        .background(Color.white.opacity(0.11), in: Capsule())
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
                        .strokeBorder(Color.white.opacity(0.09), lineWidth: 0.75)
                )

            Text(trailer.title)
                .font(.system(size: 13.5, weight: .semibold))
                .foregroundStyle(Color.white)
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(width: 196, alignment: .leading)
        }
    }

    private var trailerPlaceholder: some View {
        ZStack {
            Color(hex: 0x18181C)
            Image(systemName: "play.fill")
                .font(.system(size: 20, weight: .semibold))
                .foregroundStyle(Color.white.opacity(0.65))
        }
    }

    // MARK: - Movie / Series Details Table

    private var detailsTableSection: some View {
        let rows = detailRows
        return VStack(alignment: .leading, spacing: 6) {
            Text(fullMeta.isSeries ? "Series Details" : "Movie Details")
                .font(.system(size: 21, weight: .bold))
                .foregroundStyle(Color.white)
                .padding(.bottom, 4)

            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.element.id) { index, row in
                    HStack(alignment: .firstTextBaseline, spacing: 16) {
                        Text(row.label)
                            .font(.system(size: 14.5, weight: .regular))
                            .foregroundStyle(Color.white.opacity(0.55))

                        Spacer(minLength: 12)

                        Text(row.value)
                            .font(.system(size: 14.5, weight: .medium))
                            .foregroundStyle(Color.white.opacity(0.92))
                            .multilineTextAlignment(.trailing)
                    }
                    .padding(.vertical, 13)

                    if index < rows.count - 1 {
                        Rectangle()
                            .fill(Color.white.opacity(0.10))
                            .frame(height: 0.5)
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
                    .font(.system(size: 21, weight: .bold))
                    .foregroundStyle(Color.white)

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
                if trimmedEpisodeQuery.isEmpty {
                    seasonPickerRow
                }

                episodeSearchBar

                let episodes = displayedEpisodes
                let today = CalendarYMD.today()
                if episodes.isEmpty {
                    Text("No episodes match \"\(trimmedEpisodeQuery)\".")
                        .font(.subheadline)
                        .foregroundStyle(Color.white.opacity(0.55))
                        .padding(16)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(Color.white.opacity(0.06))
                        )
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
                    .foregroundStyle(Color.white.opacity(0.55))
                    .padding(16)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(Color.white.opacity(0.06))
                    )
            }
        }
    }

    private var episodeSearchBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.subheadline)
                .foregroundStyle(Color.white.opacity(0.48))

            TextField("Search episodes (title, S01E02, date)…", text: $episodeSearchQuery)
                .font(.subheadline)
                .foregroundStyle(Color.white)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.search)

            if !episodeSearchQuery.isEmpty {
                Button {
                    episodeSearchQuery = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.subheadline)
                        .foregroundStyle(Color.white.opacity(0.48))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Clear episode search")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Color.white.opacity(0.07))
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(Color.white.opacity(0.08), lineWidth: 0.75)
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
                        .fill(Color.white.opacity(0.06))
                )
            }
        }
        .redacted(reason: .placeholder)
        .accessibilityHidden(true)
    }

    private var seasonPickerRow: some View {
        let currentSeason = activeSeason
        let stats = currentSeason.map { store.seasonWatchStats(for: fullMeta, season: $0) }
        let seasonTitle: String = {
            guard let currentSeason else { return "Season" }
            return currentSeason == 0 ? "Specials" : "Season \(currentSeason)"
        }()

        return HStack(spacing: 10) {
            Menu {
                ForEach(fullMeta.seasons, id: \.self) { season in
                    Button {
                        hasUserSelectedSeason = true
                        selectedSeason = season
                        store.setRememberedSeason(season, for: fullMeta.id)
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
                .foregroundStyle(Color.white)
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(Color.white.opacity(0.11), in: Capsule())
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
                        .foregroundStyle(Color.white.opacity(0.65))
                        .fixedSize()
                } else {
                    Text("\(stats.total) \(stats.total == 1 ? "episode" : "episodes")")
                        .font(.caption.weight(.medium).monospacedDigit())
                        .foregroundStyle(Color.white.opacity(0.50))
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
                    Image(systemName: stats.allReleasedWatched ? "checkmark.circle.fill" : "ellipsis")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(stats.allReleasedWatched ? LumenfinTheme.action : Color.white.opacity(0.75))
                        .frame(width: 34, height: 34)
                        .background(Color.white.opacity(0.10), in: Circle())
                }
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
                                .foregroundStyle(watched ? LumenfinTheme.action : Color.white)
                                .fixedSize()
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule()
                                        .fill(watched ? LumenfinTheme.actionSoft : Color.white.opacity(0.14))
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
                                    .foregroundStyle(Color.white.opacity(0.55))
                                    .fixedSize()
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(
                                        Capsule()
                                            .fill(Color.white.opacity(0.08))
                                            .overlay(
                                                Capsule()
                                                    .strokeBorder(Color.white.opacity(0.12), lineWidth: 1)
                                            )
                                    )
                            }

                            if let airDate = formattedReleaseDate(episode.released) {
                                Text(airDate)
                                    .font(.caption2)
                                    .foregroundStyle(Color.white.opacity(0.45))
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                    .layoutPriority(-1)
                            }
                        }

                        Text(episode.title.isEmpty ? "Episode \(episode.episode)" : episode.title)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(watched ? Color.white.opacity(0.65) : Color.white)
                            .lineLimit(1)

                        if let desc = episode.description?.trimmingCharacters(in: .whitespacesAndNewlines),
                           !desc.isEmpty
                        {
                            Text(desc)
                                .font(.caption)
                                .foregroundStyle(watched ? Color.white.opacity(0.42) : Color.white.opacity(0.62))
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
                    .foregroundStyle(watched ? LumenfinTheme.action : Color.white.opacity(0.40))
                    .frame(width: 32, height: 32)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(watched ? "Mark \(badgeCode) as Unwatched" : "Mark \(badgeCode) as Watched")
            .accessibilityIdentifier("episode-watch-toggle-\(episode.id)")
        }
        .padding(10)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(Color.white.opacity(0.055))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .strokeBorder(
                    watched ? LumenfinTheme.actionBorder.opacity(0.45) : Color.white.opacity(0.08),
                    lineWidth: 0.75
                )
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
                    .strokeBorder(watched ? LumenfinTheme.actionBorder.opacity(0.6) : Color.white.opacity(0.10), lineWidth: 0.75)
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
