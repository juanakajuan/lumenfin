import SwiftUI

public struct WatchStatsView: View {
    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router

    @State private var sort: WatchSort = .mostRewatched
    @State private var displayLimit: Int = 40

    private let metricColumns: [GridItem] = [
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12)
    ]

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
            LumenfinTheme.pageBackgroundGradient
                .ignoresSafeArea()

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: 20) {
                    profileHeader

                    if stats.titles.isEmpty {
                        emptyState
                    } else {
                        metricsGrid(stats: stats)
                        breakdownCard(
                            heading: "Time by type",
                            items: stats.kinds,
                            maxMs: stats.totalMs,
                            emptyCaption: nil
                        )
                        breakdownCard(
                            heading: "Top genres",
                            items: stats.genres,
                            maxMs: stats.totalMs,
                            emptyCaption: "Genre data will appear as title details become available."
                        )

                        Text("Estimates include rewatches and current progress. For older history, only the latest play counts toward month and year totals.")
                            .font(.caption)
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .fixedSize(horizontal: false, vertical: true)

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
            Image(systemName: "chart.bar.xaxis")
                .font(.system(size: 40, weight: .regular))
                .foregroundStyle(LumenfinTheme.fgSecondary)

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
        .groupedCard(cornerRadius: 16)
    }

    private func metricsGrid(stats: WatchStats) -> some View {
        VStack(spacing: 12) {
            metricCard(
                label: "All time",
                value: WatchStatsFormatter.watchTime(ms: stats.totalMs),
                emphasized: true
            )

            LazyVGrid(columns: metricColumns, spacing: 12) {
                metricCard(
                    label: "This month",
                    value: WatchStatsFormatter.watchTime(ms: stats.periods.monthMs),
                    emphasized: false
                )
                metricCard(
                    label: "This year",
                    value: WatchStatsFormatter.watchTime(ms: stats.periods.yearMs),
                    emphasized: false
                )
                metricCard(
                    label: "Movies completed",
                    value: "\(stats.movies)",
                    emphasized: false
                )
                metricCard(
                    label: "Episodes watched",
                    value: "\(stats.episodes)",
                    emphasized: false
                )
            }
        }
    }

    private func metricCard(label: String, value: String, emphasized: Bool) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .lineLimit(1)

            Text(value)
                .font(.system(size: emphasized ? 28 : 24, weight: .bold).monospacedDigit())
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(16)
        .groupedCard(cornerRadius: 16)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(label), \(value)")
    }

    private func breakdownCard(
        heading: String,
        items: [WatchStatsBreakdownItem],
        maxMs: Int64,
        emptyCaption: String?
    ) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(heading)
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            if items.isEmpty {
                if let emptyCaption {
                    Text(emptyCaption)
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            } else {
                let denominator = Double(max(maxMs, 1))
                VStack(spacing: 10) {
                    ForEach(items) { item in
                        let ratio = min(max(Double(item.timeMs) / denominator, 0), 1)
                        HStack(spacing: 12) {
                            Text(item.label)
                                .font(.caption.weight(.medium))
                                .foregroundStyle(LumenfinTheme.fgSecondary)
                                .lineLimit(1)
                                .frame(width: 88, alignment: .leading)

                            GeometryReader { geo in
                                ZStack(alignment: .leading) {
                                    Capsule(style: .continuous)
                                        .fill(LumenfinTheme.surfaceStrong)
                                        .frame(height: 6)

                                    if ratio > 0 {
                                        Capsule(style: .continuous)
                                            .fill(LumenfinTheme.fgPrimary)
                                            .frame(width: max(4, geo.size.width * ratio), height: 6)
                                    }
                                }
                                .frame(maxHeight: .infinity, alignment: .center)
                            }
                            .frame(height: 14)

                            Text(WatchStatsFormatter.watchTime(ms: item.timeMs))
                                .font(.caption.weight(.semibold).monospacedDigit())
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .frame(width: 64, alignment: .trailing)
                                .lineLimit(1)
                        }
                        .accessibilityElement(children: .combine)
                        .accessibilityLabel("\(item.label), \(WatchStatsFormatter.watchTime(ms: item.timeMs))")
                    }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(16)
        .groupedCard(cornerRadius: 16)
    }

    private func historySection(stats: WatchStats) -> some View {
        let visibleItems = Array(stats.titles.prefix(displayLimit))

        return VStack(alignment: .leading, spacing: 12) {
            Text("Watch history")
                .font(.title3.weight(.bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            HStack(spacing: 8) {
                ForEach(WatchSort.allCases) { option in
                    let isSelected = sort == option
                    Button {
                        sort = option
                    } label: {
                        Text(option.label)
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 7)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(isSelected ? LumenfinTheme.accent : LumenfinTheme.surface)
                                    .overlay(
                                        Capsule(style: .continuous)
                                            .strokeBorder(
                                                isSelected ? LumenfinTheme.accent : LumenfinTheme.borderSubtle,
                                                lineWidth: 1
                                            )
                                    )
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(isSelected ? .isSelected : [])
                }
            }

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
        let subtitle = "\(MediaKindFormatter.label(for: item.meta.kind))  ·  \(WatchStatsFormatter.historySummary(item.stats))"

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
        .padding(12)
        .groupedCard(cornerRadius: 14)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(rank). \(displayName), \(subtitle), \(timeLabel)")
    }
}
