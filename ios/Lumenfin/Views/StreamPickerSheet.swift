import SwiftUI

public struct StreamPickerSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    private let meta: MediaMeta
    private let episode: VideoEpisode?

    private enum StreamFilter: Hashable {
        case all
        case torbox
    }

    private enum LoadState {
        case loading
        case loaded([StreamSource])
        case failed(String)
    }

    @State private var loadState: LoadState = .loading
    @State private var filter: StreamFilter = .all
    @State private var reloadToken = UUID()

    public init(meta: MediaMeta, episode: VideoEpisode?) {
        self.meta = meta
        self.episode = episode
    }

    private var videoId: String {
        episode?.id ?? meta.primaryVideoId
    }

    private var subtitleLine: String? {
        if let episode {
            let code = episode.shortCode
            if !code.isEmpty && !episode.title.isEmpty {
                return "\(code) · \(episode.title)"
            }
            if !code.isEmpty {
                return code
            }
            if !episode.title.isEmpty {
                return episode.title
            }
        }
        return meta.year
    }

    private var allStreams: [StreamSource] {
        if case let .loaded(streams) = loadState {
            return streams
        }
        return []
    }

    private var torBoxStreams: [StreamSource] {
        allStreams.filter(\.isTorBox)
    }

    private var filteredStreams: [StreamSource] {
        switch filter {
        case .all:
            return allStreams
        case .torbox:
            return torBoxStreams
        }
    }

    private var hasStreamAddons: Bool {
        store.addons.contains { addon in
            addon.resources.contains { $0.name == "stream" }
        }
    }

    public var body: some View {
        VStack(spacing: 0) {
            headerView
                .padding(.horizontal, 20)
                .padding(.top, 20)
                .padding(.bottom, 14)

            if !torBoxStreams.isEmpty {
                filterBar
                    .padding(.horizontal, 20)
                    .padding(.bottom, 12)
            }

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

            contentView
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(LumenfinTheme.bgPrimary)
        .preferredColorScheme(.dark)
        .task(id: reloadToken) {
            await loadStreams()
        }
    }

    private var headerView: some View {
        HStack(alignment: .top, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text(meta.name)
                    .font(.headline.weight(.bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                HStack(spacing: 8) {
                    if let subtitleLine, !subtitleLine.isEmpty {
                        Text(subtitleLine)
                            .font(.subheadline)
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(1)
                    }

                    if case .loaded = loadState {
                        Text(streamCountText)
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .padding(.horizontal, 8)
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
                }
            }

            Spacer(minLength: 8)

            Button {
                dismiss()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 13, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .frame(width: 32, height: 32)
                    .background(
                        Circle()
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                Circle()
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Close")
        }
    }

    private var streamCountText: String {
        let count = filteredStreams.count
        return count == 1 ? "1 stream" : "\(count) streams"
    }

    private var filterBar: some View {
        HStack(spacing: 8) {
            filterPill(
                title: "All (\(allStreams.count))",
                isSelected: filter == .all,
                tint: LumenfinTheme.fgPrimary
            ) {
                filter = .all
            }

            filterPill(
                title: "TorBox (\(torBoxStreams.count))",
                isSelected: filter == .torbox,
                tint: LumenfinTheme.action
            ) {
                filter = .torbox
            }

            Spacer()
        }
    }

    private func filterPill(
        title: String,
        isSelected: Bool,
        tint: Color,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(isSelected ? tint : LumenfinTheme.fgSecondary)
                .padding(.horizontal, 12)
                .padding(.vertical, 7)
                .background(
                    Capsule()
                        .fill(isSelected ? tint.opacity(0.16) : LumenfinTheme.surface)
                        .overlay(
                            Capsule()
                                .strokeBorder(
                                    isSelected ? tint.opacity(0.55) : LumenfinTheme.borderSubtle,
                                    lineWidth: 1
                                )
                        )
                )
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder
    private var contentView: some View {
        switch loadState {
        case .loading:
            loadingView
        case .failed(let message):
            errorView(message: message)
        case .loaded:
            if filteredStreams.isEmpty {
                emptyView
            } else {
                streamListView
            }
        }
    }

    private var loadingView: some View {
        VStack(spacing: 14) {
            ProgressView()
                .controlSize(.regular)
                .tint(LumenfinTheme.fgPrimary)

            Text("Searching installed add-ons...")
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgSecondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(32)
    }

    private var emptyView: some View {
        VStack(spacing: 14) {
            Image(systemName: hasStreamAddons ? "film.stack" : "puzzlepiece.extension")
                .font(.system(size: 32, weight: .light))
                .foregroundStyle(LumenfinTheme.fgTertiary)

            Text(hasStreamAddons ? "No Streams Found" : "No Stream Add-ons")
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text(
                hasStreamAddons
                    ? "Installed add-ons returned no streams for this title."
                    : "No stream add-ons installed. Open the Add-ons tab to paste your AIOStreams / TorBox link or sign in to Stremio."
            )
            .font(.subheadline)
            .foregroundStyle(LumenfinTheme.fgSecondary)
            .multilineTextAlignment(.center)
            .fixedSize(horizontal: false, vertical: true)

            if hasStreamAddons {
                retryButton
                    .padding(.top, 4)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.horizontal, 28)
    }

    private func errorView(message: String) -> some View {
        VStack(spacing: 14) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 28))
                .foregroundStyle(LumenfinTheme.warning)

            Text("Failed to Load Streams")
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text(message)
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)

            retryButton
                .padding(.top, 4)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.horizontal, 28)
    }

    private var retryButton: some View {
        Button {
            reloadToken = UUID()
        } label: {
            Label("Retry", systemImage: "arrow.clockwise")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .padding(.horizontal, 18)
                .padding(.vertical, 10)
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

    private var streamListView: some View {
        ScrollView {
            LazyVStack(spacing: 10) {
                ForEach(filteredStreams) { stream in
                    streamRow(stream)
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 14)
        }
    }

    private func streamRow(_ stream: StreamSource) -> some View {
        Button {
            handleSelection(stream)
        } label: {
            HStack(alignment: .center, spacing: 12) {
                VStack(alignment: .leading, spacing: 6) {
                    badgeRow(for: stream)

                    if !stream.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text(stream.name.trimmingCharacters(in: .whitespacesAndNewlines))
                            .font(.subheadline.weight(.bold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                    }

                    let formattedDesc = formattedDescription(stream.description)
                    if !formattedDesc.isEmpty {
                        Text(formattedDesc)
                            .font(.caption)
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .lineLimit(3)
                            .multilineTextAlignment(.leading)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)

                Image(systemName: stream.external ? "arrow.up.right" : "play.fill")
                    .font(.system(size: stream.external ? 14 : 15, weight: .bold))
                    .foregroundStyle(stream.external ? LumenfinTheme.fgPrimary : LumenfinTheme.action)
                    .frame(width: 36, height: 36)
                    .background(
                        Circle()
                            .fill(stream.external ? LumenfinTheme.surface : LumenfinTheme.actionSoft)
                            .overlay(
                                Circle()
                                    .strokeBorder(
                                        stream.external ? LumenfinTheme.borderMedium : LumenfinTheme.actionBorder,
                                        lineWidth: 1
                                    )
                            )
                    )
            }
            .padding(14)
            .lumenfinGlassCard(cornerRadius: 14)
        }
        .buttonStyle(.plain)
    }

    private func badgeRow(for stream: StreamSource) -> some View {
        HStack(spacing: 6) {
            ForEach(stream.qualityBadges, id: \.self) { badge in
                qualityBadge(badge)
            }

            if !stream.addonName.isEmpty {
                Text(stream.addonName)
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .lineLimit(1)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 3)
                    .background(
                        Capsule()
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                Capsule()
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )
            }

            Spacer(minLength: 0)
        }
    }

    private func qualityBadge(_ badge: String) -> some View {
        let style = badgeColors(for: badge)
        return Text(badge)
            .font(.caption2.weight(.bold))
            .foregroundStyle(style.fg)
            .fixedSize(horizontal: true, vertical: false)
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(
                Capsule()
                    .fill(style.bg)
                    .overlay(
                        Capsule()
                            .strokeBorder(style.border, lineWidth: 1)
                    )
            )
    }

    private func badgeColors(for badge: String) -> (fg: Color, bg: Color, border: Color) {
        switch badge {
        case "4K", "DV", "HDR10+", "HDR":
            return (LumenfinTheme.accent, LumenfinTheme.accentSoft, LumenfinTheme.accentBorder)
        case "TorBox":
            return (LumenfinTheme.action, LumenfinTheme.actionSoft, LumenfinTheme.actionBorder)
        default:
            return (LumenfinTheme.fgPrimary, LumenfinTheme.surface, LumenfinTheme.borderSubtle)
        }
    }

    private func formattedDescription(_ raw: String) -> String {
        raw
            .split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
            .joined(separator: "\n")
    }

    private func handleSelection(_ stream: StreamSource) {
        if stream.external {
            openURL(stream.url)
        } else {
            dismiss()
            store.startPlayback(meta: meta, episode: episode, stream: stream)
        }
    }

    private func loadStreams() async {
        loadState = .loading
        filter = .all
        do {
            let streams = try await store.fetchStreams(kind: meta.kind, videoId: videoId)
            loadState = .loaded(streams)
        } catch is CancellationError {
            return
        } catch {
            loadState = .failed(error.localizedDescription)
        }
    }
}
