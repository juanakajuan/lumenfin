import Foundation

public struct WatchPeriods: Codable, Hashable, Sendable {
    public static let maxSafeJSONInteger: Int64 = (Int64(1) << 53) - 1
    public static let zero = WatchPeriods(monthMs: 0, yearMs: 0)

    public var monthMs: Int64
    public var yearMs: Int64

    enum CodingKeys: String, CodingKey {
        case monthMs = "month_ms"
        case yearMs = "year_ms"
    }

    public init(monthMs: Int64 = 0, yearMs: Int64 = 0) {
        let clampedYear = min(max(0, yearMs), Self.maxSafeJSONInteger)
        let clampedMonth = min(max(0, monthMs), clampedYear)
        self.monthMs = clampedMonth
        self.yearMs = clampedYear
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let rawMonth = try container.decodeIfPresent(Int64.self, forKey: .monthMs) ?? 0
        let rawYear = try container.decodeIfPresent(Int64.self, forKey: .yearMs) ?? 0
        self.init(monthMs: rawMonth, yearMs: rawYear)
    }
}

public enum WatchSort: String, CaseIterable, Identifiable, Hashable, Sendable {
    case mostRewatched
    case mostTimeWatched

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .mostRewatched:
            return "Most Rewatched"
        case .mostTimeWatched:
            return "Most Time Watched"
        }
    }
}

public struct TitleStats: Hashable, Sendable {
    public var timeMs: Int64
    public var completions: Int
    public var rewatches: Int
    public var seriesRuns: Int?
    public var episodic: Bool

    public init(
        timeMs: Int64 = 0,
        completions: Int = 0,
        rewatches: Int = 0,
        seriesRuns: Int? = nil,
        episodic: Bool = false
    ) {
        self.timeMs = timeMs
        self.completions = completions
        self.rewatches = rewatches
        self.seriesRuns = seriesRuns
        self.episodic = episodic
    }
}

public struct WatchStatsBreakdownItem: Identifiable, Hashable, Sendable {
    public var id: String { label }
    public let label: String
    public let timeMs: Int64

    public init(label: String, timeMs: Int64) {
        self.label = label
        self.timeMs = timeMs
    }
}

public struct WatchStatsTitleItem: Identifiable, Hashable, Sendable {
    public var id: String { "\(meta.kind)::\(meta.id)" }
    public let meta: MediaMeta
    public let stats: TitleStats

    public init(meta: MediaMeta, stats: TitleStats) {
        self.meta = meta
        self.stats = stats
    }
}

public struct WatchStats: Hashable, Sendable {
    public var totalMs: Int64
    public var periods: WatchPeriods
    public var movies: Int
    public var episodes: Int
    public var titles: [WatchStatsTitleItem]
    public var kinds: [WatchStatsBreakdownItem]
    public var genres: [WatchStatsBreakdownItem]

    public init(
        totalMs: Int64 = 0,
        periods: WatchPeriods = .zero,
        movies: Int = 0,
        episodes: Int = 0,
        titles: [WatchStatsTitleItem] = [],
        kinds: [WatchStatsBreakdownItem] = [],
        genres: [WatchStatsBreakdownItem] = []
    ) {
        self.totalMs = totalMs
        self.periods = periods
        self.movies = movies
        self.episodes = episodes
        self.titles = titles
        self.kinds = kinds
        self.genres = genres
    }

    public static func milliseconds(seconds: Double) -> Int64 {
        guard seconds.isFinite, seconds > 0 else { return 0 }
        let ms = (seconds * 1000.0).rounded(.towardZero)
        guard ms.isFinite, ms > 0 else { return 0 }
        if ms >= Double(Int64.max) {
            return Int64.max
        }
        return Int64(ms)
    }

    public static func epochMilliseconds(_ date: Date) -> Int64 {
        let ms = (date.timeIntervalSince1970 * 1000.0).rounded()
        guard ms.isFinite, ms > 0 else { return 0 }
        if ms >= Double(Int64.max) {
            return Int64.max
        }
        return Int64(ms)
    }

    public static func saturatingAdd(_ lhs: Int64, _ rhs: Int64) -> Int64 {
        let (result, overflow) = lhs.addingReportingOverflow(rhs)
        if overflow {
            return rhs >= 0 ? Int64.max : Int64.min
        }
        return result
    }

    public static func saturatingMultiply(_ lhs: Int64, _ rhs: Int64) -> Int64 {
        let (result, overflow) = lhs.multipliedReportingOverflow(by: rhs)
        if overflow {
            return (lhs >= 0) == (rhs >= 0) ? Int64.max : Int64.min
        }
        return result
    }

    public static func runtimeMs(raw: String) -> Int64? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        let hours: Int64
        let rest: String
        if let hIndex = trimmed.firstIndex(of: "h") {
            let hourPart = trimmed[..<hIndex].trimmingCharacters(in: .whitespacesAndNewlines)
            guard let parsedHours = Int64(hourPart), parsedHours >= 0 else { return nil }
            hours = parsedHours
            rest = trimmed[trimmed.index(after: hIndex)...].trimmingCharacters(in: .whitespacesAndNewlines)
        } else {
            hours = 0
            rest = trimmed
        }

        let minutes: Int64
        if rest.isEmpty {
            minutes = 0
        } else {
            let stripped: Substring
            if rest.hasSuffix("min") {
                stripped = rest.dropLast(3)
            } else if rest.hasSuffix("m") {
                stripped = rest.dropLast(1)
            } else {
                stripped = Substring(rest)
            }
            let minutePart = stripped.trimmingCharacters(in: .whitespacesAndNewlines)
            guard let parsedMinutes = Int64(minutePart), parsedMinutes >= 0 else { return nil }
            minutes = parsedMinutes
        }

        let (hourMinutes, overflow1) = hours.multipliedReportingOverflow(by: 60)
        guard !overflow1 else { return nil }
        let (totalMinutes, overflow2) = hourMinutes.addingReportingOverflow(minutes)
        guard !overflow2 else { return nil }
        let (totalMs, overflow3) = totalMinutes.multipliedReportingOverflow(by: 60_000)
        guard !overflow3 else { return nil }
        return totalMs
    }

    public static func releasedEpisodes(in episodes: [VideoEpisode], on today: CalendarYMD) -> [VideoEpisode] {
        let regular = episodes.filter { $0.season > 0 }
        let candidates = regular.isEmpty ? episodes : regular
        return candidates.filter { episode in
            guard let raw = episode.released, let date = CalendarYMD.parse(raw) else {
                return true
            }
            return date <= today
        }
    }

    private struct VideoEntryKey: Hashable {
        let kind: String
        let videoId: String
    }

    private struct TitleGroupKey: Hashable {
        let kind: String
        let id: String
    }

    private static func titleId(for entry: WatchHistoryEntry) -> String {
        entry.meta.id.isEmpty ? entry.videoId : entry.meta.id
    }

    private static func latestEntries(from history: [WatchHistoryEntry]) -> [WatchHistoryEntry] {
        var latest: [VideoEntryKey: WatchHistoryEntry] = [:]
        latest.reserveCapacity(history.count)
        for entry in history {
            let key = VideoEntryKey(kind: entry.meta.kind, videoId: entry.videoId)
            if let existing = latest[key] {
                if epochMilliseconds(entry.updatedAt) > epochMilliseconds(existing.updatedAt) {
                    latest[key] = entry
                }
            } else {
                latest[key] = entry
            }
        }
        return latest.values.filter { $0.completions > 0 || $0.positionSeconds > 0 }
    }

    public static func titleStats(
        meta: MediaMeta,
        entries: [WatchHistoryEntry],
        today: CalendarYMD
    ) -> TitleStats {
        let episodic = meta.kind == "series" || meta.kind == "anime" || !meta.videos.isEmpty
        var stats = TitleStats(episodic: episodic)

        for entry in entries {
            let count = entry.completions
            stats.completions += count
            stats.rewatches += max(0, count - 1)
            stats.timeMs = saturatingAdd(stats.timeMs, entry.totalMs(resolvedMeta: meta))
        }

        if episodic && !meta.videos.isEmpty {
            var countsByVideoId: [String: Int] = [:]
            var countsBySeasonEpisode: [String: Int] = [:]
            for entry in entries {
                let c = entry.completions
                countsByVideoId[entry.videoId] = max(countsByVideoId[entry.videoId] ?? 0, c)
                let parsed = WatchHistoryEntry.parseSeasonEpisode(from: entry.videoId, metaId: meta.id)
                let s = entry.season ?? parsed?.season
                let e = entry.episode ?? parsed?.episode
                if let s, let e, s > 0 || e > 0 {
                    let seKey = "\(s)::\(e)"
                    countsBySeasonEpisode[seKey] = max(countsBySeasonEpisode[seKey] ?? 0, c)
                }
            }

            let released = releasedEpisodes(in: meta.videos, on: today)
            if !released.isEmpty {
                stats.seriesRuns = released.map { ep in
                    if let direct = countsByVideoId[ep.id] {
                        return direct
                    }
                    if ep.season > 0 || ep.episode > 0,
                       let bySE = countsBySeasonEpisode["\(ep.season)::\(ep.episode)"]
                    {
                        return bySE
                    }
                    return 0
                }.min()
            }
        }

        return stats
    }

    public static func titleStats(
        for meta: MediaMeta,
        history: [WatchHistoryEntry],
        today: CalendarYMD = .today()
    ) -> TitleStats? {
        let matching = latestEntries(
            from: history.filter { $0.meta.kind == meta.kind && titleId(for: $0) == meta.id }
        )
        guard !matching.isEmpty else { return nil }
        return titleStats(meta: meta, entries: matching, today: today)
    }

    private static func metaRichnessRank(_ meta: MediaMeta) -> (Int, Int, Int, Int) {
        (
            meta.videos.count,
            meta.genres.isEmpty ? 0 : 1,
            meta.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? 0 : 1,
            meta.poster != nil ? 1 : 0
        )
    }

    private static func isRicher(_ lhs: MediaMeta, than rhs: MediaMeta) -> Bool {
        metaRichnessRank(lhs) > metaRichnessRank(rhs)
    }

    public static func build(
        history: [WatchHistoryEntry],
        savedMetas: [String: MediaMeta] = [:],
        cachedVideos: [String: [VideoEpisode]] = [:],
        now: Date = Date(),
        calendar: Calendar = .current,
        sort: WatchSort = .mostRewatched
    ) -> WatchStats {
        let comps = calendar.dateComponents([.year, .month, .day], from: now)
        let today = CalendarYMD(
            year: comps.year ?? 1970,
            month: comps.month ?? 1,
            day: comps.day ?? 1
        )

        var groups: [TitleGroupKey: [WatchHistoryEntry]] = [:]
        var monthMsTotal: Int64 = 0
        var yearMsTotal: Int64 = 0

        let latest = latestEntries(from: history)
        for entry in latest {
            let groupKey = TitleGroupKey(kind: entry.meta.kind, id: titleId(for: entry))
            groups[groupKey, default: []].append(entry)
        }

        var totalMs: Int64 = 0
        var moviesCount = 0
        var episodesCount = 0
        var kindBuckets: [(String, Int64)] = [
            ("Movies", 0),
            ("Series", 0),
            ("Anime", 0),
            ("Other", 0),
        ]
        var genreTotals: [String: (label: String, timeMs: Int64)] = [:]
        var titles: [WatchStatsTitleItem] = []
        titles.reserveCapacity(groups.count)

        for (groupKey, entries) in groups {
            let savedKey = WatchlistConstants.savedMetaKey(kind: groupKey.kind, id: groupKey.id)
            var candidates = entries.map(\.meta)
            if let saved = savedMetas[savedKey] {
                candidates.append(saved)
            }

            var bestMeta = candidates[0]
            for candidate in candidates.dropFirst() where isRicher(candidate, than: bestMeta) {
                bestMeta = candidate
            }

            for candidate in candidates where candidate != bestMeta {
                bestMeta = bestMeta.mergedPreservingRicher(with: candidate)
            }

            if let cached = cachedVideos[savedKey], cached.count > bestMeta.videos.count {
                bestMeta = MediaMeta(
                    id: bestMeta.id,
                    kind: bestMeta.kind,
                    name: bestMeta.name,
                    poster: bestMeta.poster,
                    background: bestMeta.background,
                    logo: bestMeta.logo,
                    description: bestMeta.description,
                    year: bestMeta.year,
                    rating: bestMeta.rating,
                    genres: bestMeta.genres,
                    videos: cached,
                    defaultVideo: bestMeta.defaultVideo,
                    runtime: bestMeta.runtime,
                    cast: bestMeta.cast,
                    castMembers: bestMeta.castMembers,
                    directors: bestMeta.directors,
                    posterShape: bestMeta.posterShape,
                    writers: bestMeta.writers,
                    awards: bestMeta.awards,
                    trailer: bestMeta.trailer,
                    trailers: bestMeta.trailers,
                    status: bestMeta.status,
                    released: bestMeta.released,
                    certification: bestMeta.certification,
                    country: bestMeta.country,
                    originalLanguage: bestMeta.originalLanguage
                )
            }

            for entry in entries {
                let periods = entry.periodsAt(now: now, calendar: calendar, resolvedMeta: bestMeta)
                monthMsTotal = saturatingAdd(monthMsTotal, periods.monthMs)
                yearMsTotal = saturatingAdd(yearMsTotal, periods.yearMs)
            }

            let stats = titleStats(meta: bestMeta, entries: entries, today: today)
            if stats.episodic {
                episodesCount += stats.completions
            } else if groupKey.kind == "movie" {
                moviesCount += stats.completions
            }

            let kindIndex: Int
            switch groupKey.kind {
            case "movie": kindIndex = 0
            case "series": kindIndex = 1
            case "anime": kindIndex = 2
            default: kindIndex = 3
            }
            kindBuckets[kindIndex].1 = saturatingAdd(kindBuckets[kindIndex].1, stats.timeMs)
            totalMs = saturatingAdd(totalMs, stats.timeMs)

            var seenGenres = Set<String>()
            for rawGenre in bestMeta.genres {
                let genre = rawGenre.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !genre.isEmpty else { continue }
                let lower = genre.lowercased()
                if seenGenres.insert(lower).inserted {
                    if let existing = genreTotals[lower] {
                        let preferredLabel = min(existing.label, genre)
                        genreTotals[lower] = (preferredLabel, saturatingAdd(existing.timeMs, stats.timeMs))
                    } else {
                        genreTotals[lower] = (genre, stats.timeMs)
                    }
                }
            }

            titles.append(WatchStatsTitleItem(meta: bestMeta, stats: stats))
        }

        let kinds = kindBuckets
            .filter { $0.0 != "Other" || $0.1 > 0 }
            .map { WatchStatsBreakdownItem(label: $0.0, timeMs: $0.1) }

        let genres = genreTotals.values
            .filter { $0.timeMs > 0 }
            .sorted { lhs, rhs in
                if lhs.timeMs != rhs.timeMs {
                    return lhs.timeMs > rhs.timeMs
                }
                return lhs.label < rhs.label
            }
            .prefix(5)
            .map { WatchStatsBreakdownItem(label: $0.label, timeMs: $0.timeMs) }

        titles.sort { lhs, rhs in
            let leftRank: (Int64, Int64)
            let rightRank: (Int64, Int64)
            switch sort {
            case .mostRewatched:
                leftRank = (Int64(lhs.stats.rewatches), lhs.stats.timeMs)
                rightRank = (Int64(rhs.stats.rewatches), rhs.stats.timeMs)
            case .mostTimeWatched:
                leftRank = (lhs.stats.timeMs, Int64(lhs.stats.rewatches))
                rightRank = (rhs.stats.timeMs, Int64(rhs.stats.rewatches))
            }
            if leftRank != rightRank {
                return leftRank > rightRank
            }
            if lhs.meta.name != rhs.meta.name {
                return lhs.meta.name < rhs.meta.name
            }
            if lhs.meta.kind != rhs.meta.kind {
                return lhs.meta.kind < rhs.meta.kind
            }
            return lhs.meta.id < rhs.meta.id
        }

        return WatchStats(
            totalMs: totalMs,
            periods: WatchPeriods(monthMs: monthMsTotal, yearMs: yearMsTotal),
            movies: moviesCount,
            episodes: episodesCount,
            titles: titles,
            kinds: kinds,
            genres: genres
        )
    }
}

public extension WatchHistoryEntry {
    func runtimeMs(resolvedMeta: MediaMeta? = nil) -> Int64 {
        if durationSeconds > 0 {
            return WatchStats.milliseconds(seconds: durationSeconds)
        }
        let runtimeString: String?
        if isSeriesEpisode {
            let fromResolved = resolvedMeta?.videos.first(where: { $0.id == videoId })?.runtime
            let fromMeta = meta.videos.first(where: { $0.id == videoId })?.runtime
            runtimeString = fromResolved ?? fromMeta ?? episodeRuntime
        } else {
            runtimeString = resolvedMeta?.runtime ?? meta.runtime
        }
        if let runtimeString, let parsed = WatchStats.runtimeMs(raw: runtimeString) {
            return parsed
        }
        if watched {
            return WatchStats.milliseconds(seconds: positionSeconds)
        }
        return 0
    }

    var partialMs: Int64 {
        if watched {
            return 0
        }
        if durationSeconds > 0 {
            return WatchStats.milliseconds(seconds: min(positionSeconds, durationSeconds))
        }
        return WatchStats.milliseconds(seconds: positionSeconds)
    }

    func totalMs(resolvedMeta: MediaMeta? = nil) -> Int64 {
        let completedMs = WatchStats.saturatingMultiply(runtimeMs(resolvedMeta: resolvedMeta), Int64(completions))
        return WatchStats.saturatingAdd(completedMs, partialMs)
    }

    func periodsAt(
        now: Date,
        calendar: Calendar = .current,
        resolvedMeta: MediaMeta? = nil
    ) -> WatchPeriods {
        let updatedMs = WatchStats.epochMilliseconds(updatedAt)
        let nowMs = WatchStats.epochMilliseconds(now)
        guard updatedMs > 0, updatedMs <= nowMs else {
            return .zero
        }
        let entryComps = calendar.dateComponents([.year, .month], from: updatedAt)
        let nowComps = calendar.dateComponents([.year, .month], from: now)
        guard let entryYear = entryComps.year,
              let nowYear = nowComps.year,
              entryYear == nowYear
        else {
            return .zero
        }

        let latest = watched ? runtimeMs(resolvedMeta: resolvedMeta) : partialMs
        let total = totalMs(resolvedMeta: resolvedMeta)
        let yearMs = min(watchPeriods?.yearMs ?? latest, total)
        let monthMs: Int64
        if entryComps.month == nowComps.month {
            monthMs = min(watchPeriods?.monthMs ?? latest, yearMs)
        } else {
            monthMs = 0
        }
        return WatchPeriods(monthMs: monthMs, yearMs: yearMs)
    }

    func updatedWatchPeriods(
        previous: WatchHistoryEntry?,
        calendar: Calendar = .current,
        resolvedMeta: MediaMeta? = nil
    ) -> WatchPeriods? {
        guard let old = previous else {
            return nil
        }
        let prior = old.periodsAt(now: updatedAt, calendar: calendar, resolvedMeta: resolvedMeta)
        let completedDelta = max(0, completions - old.completions)
        let progress = WatchStats.saturatingAdd(
            WatchStats.saturatingMultiply(runtimeMs(resolvedMeta: resolvedMeta), Int64(completedDelta)),
            partialMs
        )
        let previousPosition = old.partialMs
        let ceiling = min(totalMs(resolvedMeta: resolvedMeta), WatchPeriods.maxSafeJSONInteger)

        func advance(_ value: Int64) -> Int64 {
            let added = WatchStats.saturatingAdd(value, progress)
            let subtracted = max(0, added - previousPosition)
            return min(subtracted, ceiling)
        }

        return WatchPeriods(
            monthMs: advance(prior.monthMs),
            yearMs: advance(prior.yearMs)
        )
    }
}

public enum WatchStatsFormatter: Sendable {
    public static func watchTime(ms: Int64) -> String {
        let clamped = max(0, ms)
        let minutes = clamped / 60_000
        if minutes == 0 && clamped > 0 {
            return "<1m"
        }
        if minutes < 60 {
            return "\(minutes)m"
        }
        let hours = minutes / 60
        let remainingMinutes = minutes % 60
        if remainingMinutes == 0 {
            return "\(hours)h"
        }
        return "\(hours)h \(remainingMinutes)m"
    }

    public static func count(_ n: Int, noun: String) -> String {
        if n == 1 {
            return "1 \(noun)"
        }
        switch noun {
        case "rewatch":
            return "\(n) rewatches"
        case "episode rewatch":
            return "\(n) episode rewatches"
        default:
            return "\(n) \(noun)s"
        }
    }

    public static func historySummary(_ stats: TitleStats) -> String {
        var parts: [String] = []
        if stats.completions == 0 {
            parts.append("In progress")
        } else if stats.episodic {
            parts.append(count(stats.completions, noun: "episode play"))
            if stats.rewatches > 0 {
                parts.append(count(stats.rewatches, noun: "episode rewatch"))
            }
        } else {
            parts.append("Watched \(stats.completions)×")
            if stats.rewatches > 0 {
                parts.append(count(stats.rewatches, noun: "rewatch"))
            }
        }
        return parts.joined(separator: "  ·  ")
    }

    public static func detailSummary(_ stats: TitleStats) -> String {
        var parts = [historySummary(stats)]
        if let runs = stats.seriesRuns, runs > 0 {
            parts.append(count(runs, noun: "full run"))
        }
        if stats.timeMs > 0 {
            parts.append("\(watchTime(ms: stats.timeMs)) watched")
        }
        return parts.joined(separator: "  ·  ")
    }
}
