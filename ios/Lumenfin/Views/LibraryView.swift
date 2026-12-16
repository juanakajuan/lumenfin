import SwiftUI

public struct LibraryView: View {
    private enum LibrarySegment: String, CaseIterable, Identifiable {
        case saved
        case history

        var id: String { rawValue }

        var title: String {
            switch self {
            case .saved: return "Saved"
            case .history: return "History"
            }
        }
    }

    @Environment(AppStore.self) private var store
    @State private var selectedSegment: LibrarySegment = .saved
    @State private var showClearConfirmation = false

    private let gridColumns: [GridItem] = [
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12)
    ]

    public init() {}

    public var body: some View {
        NavigationStack {
            ZStack {
                LumenfinTheme.pageBackground
                    .ignoresSafeArea()

                VStack(spacing: 0) {
                    libraryHeader

                    switch selectedSegment {
                    case .saved:
                        savedTabContent
                    case .history:
                        historyTabContent
                    }
                }
            }
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: MediaMeta.self) { meta in
                DetailView(meta: meta)
            }
            .confirmationDialog(
                "Clear Watch History?",
                isPresented: $showClearConfirmation,
                titleVisibility: .visible
            ) {
                Button("Clear All History", role: .destructive) {
                    store.clearHistory()
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This removes all Continue Watching items and playback progress from your library.")
            }
        }
    }

    private var libraryHeader: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .center) {
                Text("Library")
                    .font(.system(size: 28, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer(minLength: 0)

                if selectedSegment == .history && !store.history.isEmpty {
                    Button {
                        showClearConfirmation = true
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: "trash")
                                .font(.system(size: 11.5, weight: .semibold))
                            Text("Clear All")
                                .font(.system(size: 12.5, weight: .semibold))
                        }
                        .foregroundStyle(LumenfinTheme.danger)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 7)
                        .background(
                            Capsule(style: .continuous)
                                .fill(LumenfinTheme.dangerSoft)
                                .overlay(
                                    Capsule(style: .continuous)
                                        .strokeBorder(LumenfinTheme.danger.opacity(0.35), lineWidth: 1)
                                )
                        )
                    }
                    .buttonStyle(.plain)
                }
            }

            segmentedControl
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 12)
    }

    private var segmentedControl: some View {
        HStack(spacing: 6) {
            ForEach(LibrarySegment.allCases) { segment in
                let isSelected = selectedSegment == segment
                let count = segment == .saved ? store.library.count : store.history.count

                Button {
                    withAnimation(.snappy(duration: 0.22)) {
                        selectedSegment = segment
                    }
                } label: {
                    HStack(spacing: 6) {
                        Text(segment.title)
                            .font(.system(size: 13.5, weight: .semibold))
                            .foregroundStyle(isSelected ? LumenfinTheme.fgPrimary : LumenfinTheme.fgSecondary)

                        Text("\(count)")
                            .font(.system(size: 11, weight: .bold).monospacedDigit())
                            .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgTertiary)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(isSelected ? LumenfinTheme.accent : LumenfinTheme.surface)
                            )
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 9)
                    .background(
                        RoundedRectangle(cornerRadius: 11, style: .continuous)
                            .fill(isSelected ? LumenfinTheme.surfaceStrong : Color.clear)
                            .overlay(
                                RoundedRectangle(cornerRadius: 11, style: .continuous)
                                    .strokeBorder(
                                        isSelected ? LumenfinTheme.borderGlass : Color.clear,
                                        lineWidth: 1
                                    )
                            )
                    )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(4)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(LumenfinTheme.glassPanelGradient)
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    @ViewBuilder
    private var savedTabContent: some View {
        if store.library.isEmpty {
            ScrollView(.vertical, showsIndicators: false) {
                emptyLibraryCard(
                    icon: "bookmark.fill",
                    title: "No Saved Titles",
                    subtitle: "Tap + Library on any movie or series to keep it here for quick access."
                )
                .padding(.horizontal, 16)
                .padding(.top, 16)
                .padding(.bottom, 100)
            }
        } else {
            ScrollView(.vertical, showsIndicators: false) {
                LazyVGrid(columns: gridColumns, alignment: .leading, spacing: 18) {
                    ForEach(store.library) { meta in
                        NavigationLink(value: meta) {
                            PosterCard(meta: meta)
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Button(role: .destructive) {
                                store.toggleLibrary(meta)
                            } label: {
                                Label("Remove from Library", systemImage: "bookmark.slash")
                            }
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 8)
                .padding(.bottom, 100)
            }
        }
    }

    @ViewBuilder
    private var historyTabContent: some View {
        if store.history.isEmpty {
            ScrollView(.vertical, showsIndicators: false) {
                emptyLibraryCard(
                    icon: "clock.arrow.circlepath",
                    title: "No Watch History",
                    subtitle: "Movies and episodes you watch will appear here with your playback progress."
                )
                .padding(.horizontal, 16)
                .padding(.top, 16)
                .padding(.bottom, 100)
            }
        } else {
            List {
                ForEach(store.history) { entry in
                    ZStack {
                        NavigationLink(value: entry.meta) {
                            EmptyView()
                        }
                        .opacity(0)

                        HistoryEntryRow(entry: entry) {
                            store.removeHistoryEntry(entry)
                        }
                    }
                    .listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 6, trailing: 16))
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                        Button(role: .destructive) {
                            store.removeHistoryEntry(entry)
                        } label: {
                            Label("Remove", systemImage: "trash")
                        }
                    }
                }

                Color.clear
                    .frame(height: 92)
                    .listRowBackground(Color.clear)
                    .listRowSeparator(.hidden)
                    .listRowInsets(EdgeInsets())
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
        }
    }

    private func emptyLibraryCard(icon: String, title: String, subtitle: String) -> some View {
        VStack(spacing: 12) {
            ZStack {
                Circle()
                    .fill(LumenfinTheme.accentSoft)
                    .frame(width: 56, height: 56)
                    .overlay(
                        Circle()
                            .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                    )

                Image(systemName: icon)
                    .font(.system(size: 22, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)
            }

            Text(title)
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text(subtitle)
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 36)
        .lumenfinGlassCard(cornerRadius: 18)
    }
}

private struct HistoryEntryRow: View {
    let entry: WatchHistoryEntry
    let onRemove: () -> Void

    private var artworkURL: URL? {
        entry.meta.background ?? entry.meta.poster
    }

    private var clampedProgress: Double {
        min(max(entry.progress, 0), 1)
    }

    private var percentWatchedLabel: String {
        if entry.isCompleted {
            return "Watched"
        }
        let percent = Int((clampedProgress * 100).rounded())
        return "\(percent)% watched"
    }

    private var relativeTimeLabel: String {
        entry.updatedAt.formatted(.relative(presentation: .named))
    }

    var body: some View {
        HStack(spacing: 12) {
            Color.clear
                .frame(width: 108, height: 62)
                .overlay {
                    thumbnailImage
                }
                .overlay {
                    LumenfinTheme.cardBottomScrim.opacity(0.6)
                }
                .overlay {
                    Circle()
                        .fill(LumenfinTheme.overlayBadge)
                        .frame(width: 26, height: 26)
                        .overlay {
                            Image(systemName: "play.fill")
                                .font(.system(size: 10, weight: .bold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .offset(x: 1)
                        }
                }
                .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
                .overlay {
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                }

            VStack(alignment: .leading, spacing: 5) {
                Text(entry.meta.name)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                Text(entry.subtitleLabel)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .lineLimit(1)

                GeometryReader { proxy in
                    ZStack(alignment: .leading) {
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.progressTrack)

                        Capsule(style: .continuous)
                            .fill(entry.isCompleted ? LumenfinTheme.action : LumenfinTheme.accent)
                            .frame(width: max(0, proxy.size.width * clampedProgress))
                    }
                }
                .frame(height: 3.5)

                HStack(spacing: 5) {
                    Text(percentWatchedLabel)
                        .font(.system(size: 11, weight: .semibold).monospacedDigit())
                        .foregroundStyle(entry.isCompleted ? LumenfinTheme.action : LumenfinTheme.fgSecondary)

                    Text("·")
                        .font(.system(size: 11, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgMuted)

                    Text(relativeTimeLabel)
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: 4)

            Button {
                onRemove()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 11, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .frame(width: 28, height: 28)
                    .background(
                        Circle()
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                Circle()
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Remove \(entry.meta.name) from history")
        }
        .padding(11)
        .lumenfinGlassCard(cornerRadius: 14)
    }

    @ViewBuilder
    private var thumbnailImage: some View {
        if let url = artworkURL {
            AsyncImage(url: url, transaction: Transaction(animation: .easeInOut(duration: 0.2))) { phase in
                switch phase {
                case let .success(image):
                    image
                        .resizable()
                        .scaledToFill()
                case .empty, .failure:
                    thumbnailPlaceholder
                @unknown default:
                    thumbnailPlaceholder
                }
            }
        } else {
            thumbnailPlaceholder
        }
    }

    private var thumbnailPlaceholder: some View {
        ZStack {
            LumenfinTheme.cardBg
            Image(systemName: entry.meta.isSeries ? "tv" : "film")
                .font(.system(size: 18, weight: .light))
                .foregroundStyle(LumenfinTheme.fgMuted)
        }
    }
}
