import SwiftUI

public struct PosterCard: View {
    public let meta: MediaMeta
    public let width: CGFloat?

    public init(meta: MediaMeta, width: CGFloat? = nil) {
        self.meta = meta
        self.width = width
    }

    private var trimmedRating: String? {
        guard let raw = meta.rating?.trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty
        else {
            return nil
        }
        return raw
    }

    private var captionText: String {
        let kindLabel = meta.isSeries ? "Series" : meta.kind.capitalized
        if let year = meta.year?.trimmingCharacters(in: .whitespacesAndNewlines), !year.isEmpty {
            return "\(year) · \(kindLabel)"
        }
        return kindLabel
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            Color.clear
                .aspectRatio(2.0 / 3.0, contentMode: .fit)
                .overlay {
                    posterImage
                }
                .overlay(alignment: .topTrailing) {
                    if let rating = trimmedRating {
                        ratingBadge(rating)
                            .padding(6)
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                }

            VStack(alignment: .leading, spacing: 2) {
                Text(meta.name)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(2)
                    .multilineTextAlignment(.leading)

                Text(captionText)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .lineLimit(1)
            }
        }
        .frame(width: width, alignment: .topLeading)
        .frame(maxWidth: width == nil ? .infinity : nil, alignment: .topLeading)
        .contentShape(Rectangle())
    }

    @ViewBuilder
    private var posterImage: some View {
        if let url = meta.poster {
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

    private func ratingBadge(_ rating: String) -> some View {
        HStack(spacing: 3) {
            Image(systemName: "star.fill")
                .font(.system(size: 9, weight: .bold))
                .foregroundStyle(LumenfinTheme.imdbGold)

            Text(rating)
                .font(.system(size: 10, weight: .semibold).monospacedDigit())
                .foregroundStyle(LumenfinTheme.fgPrimary)
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 3)
        .background(
            Capsule(style: .continuous)
                .fill(LumenfinTheme.overlayBadge)
                .overlay(
                    Capsule(style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
                )
        )
    }
}

public struct ContinueWatchingCard: View {
    public let entry: WatchHistoryEntry

    public init(entry: WatchHistoryEntry) {
        self.entry = entry
    }

    private var artworkURL: URL? {
        entry.meta.background ?? entry.meta.poster
    }

    private var clampedProgress: Double {
        min(max(entry.progress, 0), 1)
    }

    public var body: some View {
        ZStack(alignment: .bottomLeading) {
            Color.clear
                .frame(width: 220, height: 124)
                .overlay {
                    backdropImage
                }
                .overlay {
                    LumenfinTheme.cardBottomScrim
                }
                .overlay(alignment: .topTrailing) {
                    playBadge
                        .padding(10)
                }

            VStack(alignment: .leading, spacing: 6) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(entry.meta.name)
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)

                    Text(entry.subtitleLabel)
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .lineLimit(1)
                }

                progressBar
            }
            .padding(.horizontal, 10)
            .padding(.bottom, 10)
        }
        .frame(width: 220, height: 124)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay {
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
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

    private var playBadge: some View {
        Circle()
            .fill(LumenfinTheme.overlayBadge)
            .frame(width: 30, height: 30)
            .overlay {
                Circle()
                    .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
            }
            .overlay {
                Image(systemName: "play.fill")
                    .font(.system(size: 11, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .offset(x: 1)
            }
    }

    private var progressBar: some View {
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
