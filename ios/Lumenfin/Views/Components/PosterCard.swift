import SwiftUI

struct DetailPreview: ViewModifier {
    @Environment(AppStore.self) private var store
    @State private var visible = false
    let meta: MediaMeta
    var search = false

    func body(content: Content) -> some View {
        content
            .onScrollVisibilityChange(threshold: 0.75) { visible = $0 }
            .task(id: visible ? WatchlistConstants.savedMetaKey(kind: meta.kind, id: meta.id) : nil, priority: .utility) {
                if visible { await store.previewDetails(meta, search: search) }
            }
    }
}

enum PosterLayout {
    static let aspectRatio: CGFloat = 2 / 3
    static let shelfWidth: CGFloat = 118

    static func columns(for size: DynamicTypeSize) -> [GridItem] {
        [GridItem(.adaptive(minimum: size.isAccessibilitySize ? 160 : 104), spacing: 12, alignment: .top)]
    }
}

struct WatchLaterButton: View {
    @Environment(AppStore.self) private var store
    let meta: MediaMeta

    var body: some View {
        let saved = store.isInWatchLater(meta)
        Button {
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
            store.toggleWatchLater(meta)
        } label: {
            Image(systemName: saved ? "bookmark.fill" : "bookmark")
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: 28, height: 28)
                .background(saved ? LumenfinTheme.accent : Color.black.opacity(0.68), in: Circle())
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(saved ? "Remove \(meta.name) from Watch Later" : "Add \(meta.name) to Watch Later")
    }
}

public struct PosterCard: View {
    @Environment(AppStore.self) private var store
    public let meta: MediaMeta
    public let width: CGFloat?
    public let showWatchedBadge: Bool
    public let progress: Double?
    public let showTitle: Bool

    public init(
        meta: MediaMeta,
        width: CGFloat? = nil,
        showWatchedBadge: Bool = false,
        progress: Double? = nil,
        showTitle: Bool = true
    ) {
        self.meta = meta
        self.width = width
        self.showWatchedBadge = showWatchedBadge
        self.progress = progress
        self.showTitle = showTitle
    }

    private var posterArtworkURLs: [URL] {
        meta.posterArtworkURLs
    }

    private var visibleProgress: Double? {
        guard let progress, progress.isFinite, progress >= 0.01, progress <= 0.99 else {
            return nil
        }
        return min(max(progress, 0.02), 1.0)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: showTitle ? 8 : 0) {
            Color.clear
                .aspectRatio(PosterLayout.aspectRatio, contentMode: .fit)
                .overlay {
                    posterImage
                }
                .overlay(alignment: .bottomLeading) {
                    if let stars = store.rating(for: meta) {
                        HStack(spacing: 3) {
                            Image(systemName: "star.fill").foregroundStyle(LumenfinTheme.imdbGold)
                            Text("\(stars.rawValue)/5").foregroundStyle(.white)
                        }
                        .font(.caption2.bold())
                        .padding(.horizontal, 6)
                        .padding(.vertical, 4)
                        .background(.black.opacity(0.8), in: Capsule())
                        .padding(8)
                        .padding(.bottom, visibleProgress == nil ? 0 : 10)
                    }
                }
                .overlay(alignment: .topLeading) {
                    if showWatchedBadge {
                        watchedBadge
                            .padding(8)
                    }
                }
                .overlay(alignment: .bottom) {
                    if let pct = visibleProgress {
                        LumenfinTheme.posterProgressScrim
                        .frame(height: 36)
                        .overlay(alignment: .bottom) {
                            posterProgressBar(progress: pct)
                                .padding(.horizontal, 8)
                                .padding(.bottom, 8)
                        }
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

            if showTitle {
                Text(meta.name)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(2, reservesSpace: true)
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .topLeading)
            }
        }
        .frame(width: width, alignment: .top)
        .frame(maxWidth: width == nil ? .infinity : nil, alignment: .top)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityLabel(meta.name)
        .accessibilityValue(accessibilityStatus)
        .modifier(DetailPreview(meta: meta))
    }

    private var accessibilityStatus: String {
        var status: [String] = []
        if showWatchedBadge { status.append("Watched") }
        if let stars = store.rating(for: meta) { status.append("\(stars.rawValue) out of 5 stars") }
        if let visibleProgress { status.append(visibleProgress.formatted(.percent)) }
        return status.joined(separator: ", ")
    }

    @ViewBuilder
    private var posterImage: some View {
        let maxPixels = max(360, (width ?? 160) * 3.0)
        CachedAsyncImage(urls: posterArtworkURLs, maxPixelSize: maxPixels) { image in
            image
                .resizable()
                .scaledToFill()
        } placeholder: {
            posterPlaceholder
        }
    }

    private var posterPlaceholder: some View {
        ZStack {
            LumenfinTheme.cardBg
            VStack(spacing: 8) {
                Image(systemName: meta.isSeries ? "tv" : "film")
                    .font(.system(size: 22, weight: .light))
                    .foregroundStyle(LumenfinTheme.fgMuted)

                if !showTitle {
                    Text(meta.name)
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(3)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 8)
                }
            }
        }
    }

    private var watchedBadge: some View {
        Circle()
            .fill(LumenfinTheme.accent)
            .frame(width: 24, height: 24)
            .overlay {
                Image(systemName: "checkmark")
                    .font(.system(size: 11, weight: .bold))
                    .foregroundStyle(Color.white)
            }
            .accessibilityLabel("Watched")
    }

    private func posterProgressBar(progress: Double) -> some View {
        ProgressView(value: progress)
            .tint(.white)
    }
}

public struct ContinueWatchingCard: View {
    public let entry: WatchHistoryEntry
    public let width: CGFloat?

    public init(
        entry: WatchHistoryEntry,
        width: CGFloat? = 240
    ) {
        self.entry = entry
        self.width = width
    }

    private var matchedVideo: VideoEpisode? {
        entry.matchedVideo
    }

    private var artworkURLs: [URL] {
        entry.continueWatchingArtworkURLs
    }

    private var episodeCodeLabel: String? {
        if let video = matchedVideo, video.season > 0 || video.episode > 0 {
            return "S\(video.season) E\(video.episode)"
        }
        if let season = entry.season, let episode = entry.episode, season > 0 || episode > 0 {
            return "S\(season) E\(episode)"
        }
        if let parsed = WatchHistoryEntry.parseSeasonEpisode(from: entry.videoId, metaId: entry.meta.id) {
            return "S\(parsed.season) E\(parsed.episode)"
        }
        return nil
    }

    private var episodeTitleLabel: String? {
        let showName = entry.meta.name.trimmingCharacters(in: .whitespacesAndNewlines)
        if let raw = matchedVideo?.title.trimmingCharacters(in: .whitespacesAndNewlines),
           !raw.isEmpty, raw != showName {
            return raw
        }
        if let raw = entry.episodeTitle?.trimmingCharacters(in: .whitespacesAndNewlines),
           !raw.isEmpty, raw != showName {
            return raw
        }
        return nil
    }

    private var remainingTimeLabel: String? {
        let duration = entry.durationSeconds
        guard duration.isFinite, duration > 0 else { return nil }
        let position = entry.positionSeconds.isFinite ? max(entry.positionSeconds, 0) : 0
        let remaining = max(duration - position, 0)
        guard remaining > 0 else { return nil }
        let totalMinutes = max(Int(ceil(remaining / 60.0)), 1)
        let hours = totalMinutes / 60
        let minutes = totalMinutes % 60
        if hours > 0 && minutes > 0 {
            return "\(hours)h \(minutes)m left"
        } else if hours > 0 {
            return "\(hours)h left"
        } else {
            return "\(minutes)m left"
        }
    }

    private var clampedProgress: Double? {
        guard entry.durationSeconds.isFinite, entry.durationSeconds > 0 else { return nil }
        return min(max(entry.progress, 0.02), 1.0)
    }

    public var body: some View {
        Color.clear
            .aspectRatio(16.0 / 9.0, contentMode: .fit)
            .overlay {
                backdropImage
            }
            .overlay {
                LumenfinTheme.cardBottomScrim
            }
            .overlay(alignment: .topTrailing) {
                if let remaining = remainingTimeLabel {
                    Text(remaining)
                        .font(.system(size: 11, weight: .bold).monospacedDigit())
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .fill(Color.black.opacity(0.72))
                        )
                        .padding(10)
                }
            }
            .overlay(alignment: .bottomLeading) {
                VStack(alignment: .leading, spacing: 8) {
                    VStack(alignment: .leading, spacing: 1) {
                        if let code = episodeCodeLabel {
                            Text(code)
                                .font(.system(size: 11, weight: .semibold))
                                .foregroundStyle(.white.opacity(0.9))
                                .lineLimit(1)
                        }

                        Text(entry.meta.name)
                            .font(.system(size: 15, weight: .bold))
                            .foregroundStyle(.white)
                            .lineLimit(1)

                        if let epTitle = episodeTitleLabel {
                            Text(epTitle)
                                .font(.system(size: 12, weight: .regular))
                                .foregroundStyle(.white.opacity(0.9))
                                .lineLimit(1)
                        }
                    }

                    if let progress = clampedProgress {
                        progressBar(progress: progress)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 10)
            }
            .frame(width: width)
            .frame(maxWidth: width == nil ? .infinity : nil)
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1.5)
            }
            .contentShape(Rectangle())
            .modifier(DetailPreview(meta: entry.meta))
    }

    @ViewBuilder
    private var backdropImage: some View {
        let maxPixels = max(480, (width ?? 360) * 3.0)
        CachedAsyncImage(urls: artworkURLs, maxPixelSize: maxPixels) { image in
            image
                .resizable()
                .scaledToFill()
        } placeholder: {
            backdropPlaceholder
        }
    }

    private var backdropPlaceholder: some View {
        ZStack {
            LumenfinTheme.cardBg
            Image(systemName: entry.meta.isSeries ? "tv" : "film")
                .font(.system(size: 24, weight: .light))
                .foregroundStyle(LumenfinTheme.fgMuted)
        }
    }

    private func progressBar(progress: Double) -> some View {
        ProgressView(value: progress)
            .tint(.white)
    }
}

struct PosterMenuActions: View {
    @Environment(AppStore.self) private var store
    let meta: MediaMeta

    var body: some View {
        let inWatchLater = store.isInWatchLater(meta)
        let isFollowing = store.isFollowing(meta)
        let inFavorites = store.isInFavorites(meta)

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
