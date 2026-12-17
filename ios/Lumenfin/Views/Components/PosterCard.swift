import SwiftUI

public struct PosterCard: View {
    public let meta: MediaMeta
    public let width: CGFloat?
    public let showWatchedBadge: Bool
    public let progress: Double?
    public let onDismiss: (() -> Void)?

    public init(
        meta: MediaMeta,
        width: CGFloat? = nil,
        showWatchedBadge: Bool = false,
        progress: Double? = nil,
        onDismiss: (() -> Void)? = nil
    ) {
        self.meta = meta
        self.width = width
        self.showWatchedBadge = showWatchedBadge
        self.progress = progress
        self.onDismiss = onDismiss
    }

    private var posterArtworkURL: URL? {
        meta.poster ?? meta.background
    }

    private var visibleProgress: Double? {
        guard let progress, progress.isFinite, progress >= 0.01, progress <= 0.99 else {
            return nil
        }
        return min(max(progress, 0.02), 1.0)
    }

    public var body: some View {
        VStack(alignment: .center, spacing: 8) {
            Color.clear
                .aspectRatio(1.0 / 1.464, contentMode: .fit)
                .overlay {
                    posterImage
                }
                .overlay(alignment: .topLeading) {
                    if showWatchedBadge {
                        watchedBadge
                            .padding(8)
                    }
                }
                .overlay(alignment: .topTrailing) {
                    if let onDismiss {
                        dismissButton(action: onDismiss)
                            .padding(8)
                    }
                }
                .overlay(alignment: .bottom) {
                    if let pct = visibleProgress {
                        posterProgressBar(progress: pct)
                            .padding(.horizontal, 10)
                            .padding(.bottom, 10)
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1.5)
                }

            Text(meta.name)
                .font(.system(size: 13, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(2)
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity, minHeight: 34, alignment: .top)
                .padding(.horizontal, 4)
        }
        .frame(width: width, alignment: .top)
        .frame(maxWidth: width == nil ? .infinity : nil, alignment: .top)
        .contentShape(Rectangle())
    }

    @ViewBuilder
    private var posterImage: some View {
        if let url = posterArtworkURL {
            AsyncImage(url: url, transaction: Transaction(animation: .easeInOut(duration: 0.2))) { phase in
                switch phase {
                case let .success(image):
                    image
                        .resizable()
                        .scaledToFill()
                case .empty, .failure:
                    posterPlaceholder
                @unknown default:
                    posterPlaceholder
                }
            }
        } else {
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

                Text(meta.name)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .lineLimit(2)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 8)
            }
        }
    }

    private var watchedBadge: some View {
        Circle()
            .fill(LumenfinTheme.notice)
            .frame(width: 24, height: 24)
            .overlay {
                Image(systemName: "checkmark")
                    .font(.system(size: 11, weight: .bold))
                    .foregroundStyle(LumenfinTheme.noticeFg)
            }
            .accessibilityLabel("Watched")
    }

    private func dismissButton(action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Circle()
                .fill(LumenfinTheme.overlayBadge)
                .frame(width: 26, height: 26)
                .overlay {
                    Image(systemName: "xmark")
                        .font(.system(size: 11, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Remove")
    }

    private func posterProgressBar(progress: Double) -> some View {
        GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Capsule(style: .continuous)
                    .fill(Color.white.opacity(0.24))

                Capsule(style: .continuous)
                    .fill(LumenfinTheme.fgPrimary)
                    .frame(width: max(0, proxy.size.width * progress))
            }
        }
        .frame(height: 4)
    }
}

public struct ContinueWatchingCard: View {
    public let entry: WatchHistoryEntry
    public let onDismiss: (() -> Void)?

    public init(entry: WatchHistoryEntry, onDismiss: (() -> Void)? = nil) {
        self.entry = entry
        self.onDismiss = onDismiss
    }

    private var matchedVideo: VideoEpisode? {
        entry.meta.videos.first(where: { $0.id == entry.videoId })
    }

    private var artworkURL: URL? {
        matchedVideo?.thumbnail ?? entry.meta.background ?? entry.meta.poster
    }

    private var episodeCodeLabel: String? {
        if let video = matchedVideo, video.season > 0 || video.episode > 0 {
            return "S\(video.season) E\(video.episode)"
        }
        if let season = entry.season, let episode = entry.episode, season > 0 || episode > 0 {
            return "S\(season) E\(episode)"
        }
        guard entry.videoId != entry.meta.id else { return nil }
        let prefix = "\(entry.meta.id):"
        if entry.videoId.hasPrefix(prefix) {
            let rest = entry.videoId.dropFirst(prefix.count)
            let parts = rest.split(separator: ":")
            if parts.count == 2, let season = Int(parts[0]), let episode = Int(parts[1]) {
                return "S\(season) E\(episode)"
            }
        }
        if entry.meta.isSeries {
            let parts = entry.videoId.split(separator: ":")
            if parts.count == 3, !parts[0].isEmpty,
               let season = Int(parts[1]), let episode = Int(parts[2]) {
                return "S\(season) E\(episode)"
            }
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
        ZStack(alignment: .bottomLeading) {
            Color.clear
                .frame(width: 240, height: 135)
                .overlay {
                    backdropImage
                }
                .overlay {
                    LumenfinTheme.cardBottomScrim
                }
                .overlay(alignment: .topLeading) {
                    if let onDismiss {
                        dismissButton(action: onDismiss)
                            .padding(10)
                    }
                }
                .overlay(alignment: .topTrailing) {
                    if let remaining = remainingTimeLabel {
                        Text(remaining)
                            .font(.system(size: 11, weight: .bold).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .fill(Color(hex: 0x0B0B0B, alpha: 0.80))
                            )
                            .padding(10)
                    }
                }

            VStack(alignment: .leading, spacing: 8) {
                VStack(alignment: .leading, spacing: 1) {
                    if let code = episodeCodeLabel {
                        Text(code)
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(1)
                    }

                    Text(entry.meta.name)
                        .font(.system(size: 15, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)

                    if let epTitle = episodeTitleLabel {
                        Text(epTitle)
                            .font(.system(size: 12, weight: .regular))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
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
        .frame(width: 240, height: 135)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1.5)
        }
        .contentShape(Rectangle())
    }

    @ViewBuilder
    private var backdropImage: some View {
        if let url = artworkURL {
            AsyncImage(url: url, transaction: Transaction(animation: .easeInOut(duration: 0.2))) { phase in
                switch phase {
                case let .success(image):
                    image
                        .resizable()
                        .scaledToFill()
                case .empty, .failure:
                    backdropPlaceholder
                @unknown default:
                    backdropPlaceholder
                }
            }
        } else {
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

    private func dismissButton(action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Circle()
                .fill(LumenfinTheme.overlayBadge)
                .frame(width: 24, height: 24)
                .overlay {
                    Image(systemName: "xmark")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Dismiss from Continue Watching")
    }

    private func progressBar(progress: Double) -> some View {
        GeometryReader { proxy in
            ZStack(alignment: .leading) {
                Capsule(style: .continuous)
                    .fill(Color.white.opacity(0.24))

                Capsule(style: .continuous)
                    .fill(LumenfinTheme.fgPrimary)
                    .frame(width: max(0, proxy.size.width * progress))
            }
        }
        .frame(height: 3)
    }
}

public struct PosterRail: View {
    public let title: String
    public let items: [MediaMeta]
    public let cardWidth: CGFloat

    public init(title: String, items: [MediaMeta], cardWidth: CGFloat = 124) {
        self.title = title
        self.items = items
        self.cardWidth = cardWidth
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Text(title)
                    .font(.system(size: 18, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                Text("\(items.count)")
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
                LazyHStack(alignment: .top, spacing: 14) {
                    ForEach(items) { meta in
                        NavigationLink(value: meta) {
                            PosterCard(meta: meta, width: cardWidth)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 16)
            }
        }
    }
}
