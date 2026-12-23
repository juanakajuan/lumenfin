import SwiftUI

public struct StreamPickerTarget: Identifiable, Hashable, Sendable {
    public let id = UUID()
    public let meta: MediaMeta
    public let episode: VideoEpisode?

    public init(meta: MediaMeta, episode: VideoEpisode? = nil) {
        self.meta = meta
        self.episode = episode
    }
}

public struct DetailRouteTarget: Hashable, Sendable {
    public let meta: MediaMeta
    public let initialEpisodeId: String?

    public init(meta: MediaMeta, initialEpisodeId: String? = nil) {
        self.meta = meta
        self.initialEpisodeId = initialEpisodeId
    }
}

public enum MediaKindFormatter: Sendable {
    public static func label(for kind: String) -> String {
        switch kind.lowercased() {
        case "all": return "All"
        case "tv": return "TV"
        case "movie": return "Movie"
        case "series": return "Series"
        case "anime": return "Anime"
        case "channel": return "Channel"
        default: return kind.capitalized
        }
    }
}

public struct LumenfinBanner: View {
    public let text: String
    public let isError: Bool

    public init(text: String, isError: Bool) {
        self.text = text
        self.isError = isError
    }

    public var body: some View {
        HStack(spacing: 8) {
            Image(systemName: isError ? "exclamationmark.circle.fill" : "checkmark.circle.fill")
                .foregroundStyle(isError ? LumenfinTheme.danger : LumenfinTheme.action)
            Text(text)
                .font(.caption)
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(isError ? LumenfinTheme.dangerSoft : LumenfinTheme.actionSoft)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(
                    isError ? LumenfinTheme.dangerBorder : LumenfinTheme.actionBorder,
                    lineWidth: 1
                )
        )
    }
}
