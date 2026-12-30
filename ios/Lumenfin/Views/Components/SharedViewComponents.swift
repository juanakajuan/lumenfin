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
    }
}

struct StreamMetadata: View {
    let stream: StreamSource
    let status: LocalizedStringKey?
    var hideAddon = false

    var body: some View {
        let quality = stream.qualityBadges.filter { !stream.name.localizedCaseInsensitiveContains($0) }
        let showAddon = !hideAddon && !stream.addonName.isEmpty
            && stream.addonName.caseInsensitiveCompare(stream.name) != .orderedSame
        let showAttributes = status != nil || stream.external || !quality.isEmpty
        if showAttributes || showAddon {
            VStack(alignment: .leading, spacing: 4) {
                if showAttributes {
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 8) { attributes(quality) }
                            .fixedSize(horizontal: true, vertical: false)
                        VStack(alignment: .leading, spacing: 4) { attributes(quality) }
                    }
                }
                if showAddon {
                    Text(stream.addonName)
                }
            }
            .font(.caption)
            .foregroundStyle(LumenfinTheme.fgSecondary)
        }
    }

    @ViewBuilder
    private func attributes(_ quality: [String]) -> some View {
        if let status {
            Text(status).foregroundStyle(LumenfinTheme.accent)
        }
        if stream.external {
            Text("External").foregroundStyle(LumenfinTheme.warning)
        }
        ForEach(quality, id: \.self) { value in
            Text(value)
        }
    }
}

/// Keeps related controls on one row until larger text needs the full width.
struct AdaptiveControlRow<Content: View>: View {
    @Environment(\.dynamicTypeSize) private var size
    var spacing: CGFloat = 8
    @ViewBuilder let content: () -> Content

    var body: some View {
        let layout = size >= .xxLarge
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: spacing))
            : AnyLayout(HStackLayout(spacing: spacing))
        layout { content() }
    }
}
