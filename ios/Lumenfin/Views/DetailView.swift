import SwiftUI

public struct DetailView: View {
    @Environment(AppStore.self) private var store

    private let initialMeta: MediaMeta

    private struct StreamPickerTarget: Identifiable, Hashable {
        let id = UUID()
        let meta: MediaMeta
        let episode: VideoEpisode?
    }

    @State private var fullMeta: MediaMeta
    @State private var isLoadingMeta = true
    @State private var selectedSeason: Int?
    @State private var hasUserSelectedSeason = false
    @State private var isSynopsisExpanded = false
    @State private var streamPickerTarget: StreamPickerTarget?

    public init(meta: MediaMeta) {
        self.initialMeta = meta
        self._fullMeta = State(initialValue: meta)
    }

    private var historyEntry: WatchHistoryEntry? {
        store.historyEntry(for: fullMeta)
    }

    private var inLibrary: Bool {
        store.isInLibrary(fullMeta)
    }

    private var primaryEpisode: VideoEpisode? {
        guard fullMeta.isSeries else { return nil }

        if let history = historyEntry {
            if let match = fullMeta.videos.first(where: { $0.id == history.videoId }) {
                return match
            }
            if let season = history.season,
               let episodeNum = history.episode,
               let match = fullMeta.videos.first(where: { $0.season == season && $0.episode == episodeNum }) {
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
           let firstEpisode = fullMeta.episodes(in: firstSeason).first {
            return firstEpisode
        }

        return fullMeta.videos.first
    }

    private var primaryActionTitle: String {
        guard fullMeta.isSeries else {
            return "Find Streams"
        }

        if let history = historyEntry {
            if let season = history.season, let episodeNum = history.episode, season > 0 || episodeNum > 0 {
                return String(format: "Resume S%02dE%02d", season, episodeNum)
            }
            if let code = primaryEpisode?.shortCode, !code.isEmpty {
                return "Resume \(code)"
            }
            return "Resume"
        }

        if let firstEpisode = primaryEpisode {
            let code = firstEpisode.shortCode
            return code.isEmpty ? "Watch Episode 1" : "Watch \(code)"
        }

        return "Watch S01E01"
    }

    private var activeSeason: Int? {
        if let selectedSeason, fullMeta.seasons.contains(selectedSeason) {
            return selectedSeason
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

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                heroSection

                VStack(alignment: .leading, spacing: 20) {
                    primaryActionBar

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
        .background(LumenfinTheme.pageBackground.ignoresSafeArea())
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(.hidden, for: .navigationBar)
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
                                Text(genre)
                                    .font(.caption2.weight(.medium))
                                    .foregroundStyle(LumenfinTheme.fgSecondary)
                                    .padding(.horizontal, 8)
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
                HStack(spacing: 3) {
                    Image(systemName: "star.fill")
                        .font(.system(size: 10, weight: .bold))
                    Text(rating)
                        .font(.caption2.weight(.bold))
                }
                .foregroundStyle(LumenfinTheme.pureBlack)
                .padding(.horizontal, 7)
                .padding(.vertical, 3)
                .background(
                    Capsule().fill(LumenfinTheme.imdbGold)
                )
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

    private var primaryActionBar: some View {
        HStack(spacing: 10) {
            Button {
                streamPickerTarget = StreamPickerTarget(meta: fullMeta, episode: primaryEpisode)
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: "play.fill")
                        .font(.subheadline.weight(.bold))
                    Text(primaryActionTitle)
                        .font(.subheadline.weight(.bold))
                }
                .foregroundStyle(LumenfinTheme.pureBlack)
                .frame(maxWidth: .infinity)
                .frame(height: 48)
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
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(inLibrary ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                    .frame(width: 52, height: 48)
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
        }
    }

    private var hasSynopsisOrCredits: Bool {
        let hasDesc = !(fullMeta.description?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        return hasDesc || !fullMeta.cast.isEmpty || !fullMeta.directors.isEmpty
    }

    private var synopsisAndCreditsSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let description = fullMeta.description?.trimmingCharacters(in: .whitespacesAndNewlines),
               !description.isEmpty {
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

            if !fullMeta.directors.isEmpty || !fullMeta.cast.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    if !fullMeta.directors.isEmpty {
                        creditLine(
                            label: fullMeta.directors.count == 1 ? "Director" : "Directors",
                            names: fullMeta.directors
                        )
                    }
                    if !fullMeta.cast.isEmpty {
                        creditLine(
                            label: "Cast",
                            names: Array(fullMeta.cast.prefix(6))
                        )
                    }
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .lumenfinGlassCard(cornerRadius: 14)
    }

    private func creditLine(label: String, names: [String]) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text("\(label):")
                .font(.caption.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgTertiary)
            Text(names.joined(separator: ", "))
                .font(.caption)
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .lineLimit(2)
        }
    }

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

            if !fullMeta.seasons.isEmpty {
                seasonPickerRow

                if let season = activeSeason {
                    let episodes = fullMeta.episodes(in: season)
                    LazyVStack(spacing: 10) {
                        ForEach(episodes) { episode in
                            episodeRow(episode)
                        }
                    }
                }
            } else if !isLoadingMeta {
                Text("No episodes available from installed metadata add-ons.")
                    .font(.subheadline)
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .padding(16)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .lumenfinGlassCard(cornerRadius: 14)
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

    private func episodeRow(_ episode: VideoEpisode) -> some View {
        let episodeHistory = store.historyEntry(for: fullMeta, videoId: episode.id)
        let watched = episodeHistory?.watched ?? store.isEpisodeWatched(metaId: fullMeta.id, videoId: episode.id)
        let progress = episodeHistory?.progress ?? 0

        return HStack(alignment: .center, spacing: 10) {
            Button {
                streamPickerTarget = StreamPickerTarget(meta: fullMeta, episode: episode)
            } label: {
                HStack(alignment: .center, spacing: 12) {
                    episodeThumbnail(episode, progress: progress)

                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Text(String(format: "E%02d", episode.episode))
                                .font(.caption2.weight(.bold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(
                                    Capsule()
                                        .fill(LumenfinTheme.surfaceStrong)
                                )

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
                           !desc.isEmpty {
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

    private func episodeThumbnail(_ episode: VideoEpisode, progress: Double) -> some View {
        let thumbURL = episode.thumbnail ?? fullMeta.background ?? fullMeta.poster
        let clampedProgress = min(max(progress, 0), 1)

        return Color.clear
            .frame(width: 112, height: 63)
            .overlay {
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
            .overlay {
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
        applyDefaultSeason(for: fullMeta)

        do {
            let loaded = try await store.fetchFullMeta(for: initialMeta)
            fullMeta = loaded
            applyDefaultSeason(for: loaded)
        } catch is CancellationError {
            return
        } catch {
            // Keep initial metadata visible if full metadata fetch fails.
        }

        isLoadingMeta = false
    }

    private func applyDefaultSeason(for meta: MediaMeta) {
        let seasons = meta.seasons
        guard !seasons.isEmpty else { return }

        if hasUserSelectedSeason, let current = selectedSeason, seasons.contains(current) {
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
