import SwiftUI

public struct WatchStatsView: View {
    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router

    @State private var sort: WatchSort = .mostRewatched
    @State private var displayLimit: Int = 40

    public init() {}

    private var hydrationKey: String {
        let pending = store.watchStatsEntriesNeedingMetadataHydration
        guard !pending.isEmpty else { return "" }
        let addonSignature = store.addons.map(\.id).joined(separator: ",")
        return "\(store.activeProfileId.rawValue)::\(addonSignature)::\(pending.joined(separator: "|"))"
    }

    public var body: some View {
        let stats = store.watchStats(sort: sort)

        ZStack {
            LumenfinTheme.bgPrimary
                .ignoresSafeArea()

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 20) {
                    profileHeader

                    if stats.titles.isEmpty {
                        emptyState
                    } else {
                        watchSummary(stats)
                        breakdown(heading: "Time by type", items: stats.kinds, total: stats.totalMs)
                        breakdown(heading: "Top genres", items: stats.genres, total: stats.totalMs)
                        historySection(stats: stats)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 12)
                .padding(.bottom, 36)
            }
        }
        .navigationTitle("Watch Stats")
        .navigationBarTitleDisplayMode(.large)
        .onAppear {
            if store.isSyncSignedIn {
                Task {
                    await store.syncNow(backgroundPoll: true, pushLocal: false)
                }
            }
        }
        .task(id: hydrationKey) {
            guard !hydrationKey.isEmpty else { return }
            await store.hydrateWatchStatsMetadataIfNeeded()
        }
    }

    private var profileHeader: some View {
        let active = store.activeProfile
        return HStack(spacing: 10) {
            Circle()
                .fill(active.avatarColor.swiftUIColor)
                .frame(width: 26, height: 26)
                .overlay {
                    Text(active.initials)
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(Color.white)
                }

            Text(active.name)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .lineLimit(1)

            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("Profile: \(active.name)")
    }

    private var emptyState: some View {
        VStack(spacing: 14) {
            Text("No watch history yet")
                .font(.title3.weight(.bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("Start a movie or episode to see your stats here.")
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)

            Button {
                router.openTab(.discover)
            } label: {
                Label("Open Discover", systemImage: "safari")
            }
            .lumenfinButton(.secondary)
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 48)
        .padding(.horizontal, 20)
    }

    private func watchSummary(_ stats: WatchStats) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("All time")
                .font(.headline)
            Text(WatchStatsFormatter.watchTime(ms: stats.totalMs))
                .font(.largeTitle.bold().monospacedDigit())
            LabeledContent("This month", value: WatchStatsFormatter.watchTime(ms: stats.periods.monthMs))
            LabeledContent("This year", value: WatchStatsFormatter.watchTime(ms: stats.periods.yearMs))
            LabeledContent("Movies completed", value: stats.movies.formatted())
            LabeledContent("Episodes watched", value: stats.episodes.formatted())
            Text("Estimates include rewatches and partial plays. For older history, monthly and yearly totals count only the latest play.")
                .font(.caption)
                .foregroundStyle(LumenfinTheme.fgSecondary)
        }
        .foregroundStyle(LumenfinTheme.fgPrimary, LumenfinTheme.fgSecondary)
    }

    @ViewBuilder
    private func breakdown(heading: String, items: [WatchStatsBreakdownItem], total: Int64) -> some View {
        if !items.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                Text(heading)
                    .font(.headline)
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                ForEach(items) { item in
                    VStack(spacing: 5) {
                        LabeledContent(item.label, value: WatchStatsFormatter.watchTime(ms: item.timeMs))
                            .font(.subheadline)
                            .foregroundStyle(LumenfinTheme.fgPrimary, LumenfinTheme.fgSecondary)
                        GeometryReader { geo in
                            let ratio = min(max(Double(item.timeMs) / Double(max(total, 1)), 0), 1)
                            Rectangle()
                                .fill(LumenfinTheme.fgPrimary)
                                .frame(width: geo.size.width * ratio)
                        }
                        .frame(height: 5)
                        .background(LumenfinTheme.surfaceStrong)
                        .accessibilityHidden(true)
                    }
                }
            }
        }
    }

    private func historySection(stats: WatchStats) -> some View {
        let visibleItems = Array(stats.titles.prefix(displayLimit))

        return VStack(alignment: .leading, spacing: 12) {
            Text("Watch history")
                .font(.title3.weight(.bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Picker("Sort history", selection: $sort) {
                ForEach(WatchSort.allCases) { option in
                    Text(option.label).tag(option)
                }
            }
            .pickerStyle(.segmented)

            LazyVStack(spacing: 8) {
                ForEach(Array(visibleItems.enumerated()), id: \.element.id) { index, item in
                    NavigationLink(value: item.meta) {
                        historyRow(rank: index + 1, item: item)
                    }
                    .buttonStyle(.plain)
                }
            }

            if stats.titles.count > displayLimit {
                Button {
                    displayLimit += 40
                } label: {
                    Text("Show more")
                        .frame(maxWidth: .infinity)
                }
                .lumenfinButton(.secondary)
            }
        }
    }

    private func historyRow(rank: Int, item: WatchStatsTitleItem) -> some View {
        let displayName = item.meta.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? item.meta.id
            : item.meta.name
        let timeLabel = item.stats.timeMs > 0
            ? WatchStatsFormatter.watchTime(ms: item.stats.timeMs)
            : "—"
        let subtitle = WatchStatsFormatter.historySummary(item.stats)

        return HStack(spacing: 12) {
            Text("\(rank)")
                .font(.caption.weight(.semibold).monospacedDigit())
                .foregroundStyle(LumenfinTheme.fgTertiary)
                .frame(width: 24, alignment: .center)

            CachedAsyncImage(urls: item.meta.posterArtworkURLs, maxPixelSize: 180) { image in
                image
                    .resizable()
                    .scaledToFill()
            } placeholder: {
                ZStack {
                    LumenfinTheme.surfaceStrong
                    Image(systemName: "play.fill")
                        .font(.system(size: 13))
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
            }
            .frame(width: 38, height: 54)
            .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))

            VStack(alignment: .leading, spacing: 4) {
                Text(displayName)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                Text(subtitle)
                    .font(.caption)
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            Text(timeLabel)
                .font(.subheadline.weight(.semibold).monospacedDigit())
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(1)

            Image(systemName: "chevron.right")
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgTertiary)
        }
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(rank). \(displayName), \(subtitle), \(timeLabel)")
    }
}
