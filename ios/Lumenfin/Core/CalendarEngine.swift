import Foundation

public struct CalendarYMD: Hashable, Comparable, Codable, Sendable {
    public let year: Int
    public let month: Int
    public let day: Int

    public init(year: Int, month: Int, day: Int) {
        self.year = year
        self.month = month
        self.day = day
    }

    public static func < (lhs: CalendarYMD, rhs: CalendarYMD) -> Bool {
        if lhs.year != rhs.year { return lhs.year < rhs.year }
        if lhs.month != rhs.month { return lhs.month < rhs.month }
        return lhs.day < rhs.day
    }

    public var isoString: String {
        String(format: "%04d-%02d-%02d", year, month, day)
    }

    private static let utcGregorian: Calendar = {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(secondsFromGMT: 0) ?? .gmt
        return cal
    }()

    private static let monthAbbreviations = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun",
        "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"
    ]

    private static func isLeapYear(_ year: Int) -> Bool {
        (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
    }

    private static func daysInMonth(year: Int, month: Int) -> Int {
        switch month {
        case 1, 3, 5, 7, 8, 10, 12: return 31
        case 4, 6, 9, 11: return 30
        case 2: return isLeapYear(year) ? 29 : 28
        default: return 0
        }
    }

    // Howard Hinnant's exact civil-date <-> days-since-1970-01-01 algorithms (zero ICU allocations).
    private static func daysFromCivil(year: Int, month: Int, day: Int) -> Int {
        let y = year - (month <= 2 ? 1 : 0)
        let era = (y >= 0 ? y : y - 399) / 400
        let yoe = y - era * 400
        let mAdj = month + (month > 2 ? -3 : 9)
        let doy = (153 * mAdj + 2) / 5 + day - 1
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        return era * 146_097 + doe - 719_468
    }

    private static func civilFromDays(_ z: Int) -> CalendarYMD {
        let shifted = z + 719_468
        let era = (shifted >= 0 ? shifted : shifted - 146_096) / 146_097
        let doe = shifted - era * 146_097
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365
        let y = yoe + era * 400
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
        let mp = (5 * doy + 2) / 153
        let day = doy - (153 * mp + 2) / 5 + 1
        let month = mp + (mp < 10 ? 3 : -9)
        let year = y + (month <= 2 ? 1 : 0)
        return CalendarYMD(year: year, month: month, day: day)
    }

    public static func parse(_ raw: String) -> CalendarYMD? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let bytes = Array(trimmed.utf8)
        guard bytes.count >= 10 else { return nil }
        guard bytes[4] == 0x2D, bytes[7] == 0x2D else { return nil }

        if bytes.count > 10 {
            let next = bytes[10]
            let validSeparator = next == 0x54 || next == 0x74 || next == 0x20 || next == 0x5A || next == 0x7A
            guard validSeparator else { return nil }
        }

        func parseDigits(_ start: Int, _ length: Int) -> Int? {
            var value = 0
            for idx in start..<(start + length) {
                let b = bytes[idx]
                guard b >= 0x30 && b <= 0x39 else { return nil }
                value = value * 10 + Int(b - 0x30)
            }
            return value
        }

        guard let year = parseDigits(0, 4),
              let month = parseDigits(5, 2),
              let day = parseDigits(8, 2),
              (1...12).contains(month)
        else {
            return nil
        }

        let maxDay = daysInMonth(year: year, month: month)
        guard day >= 1 && day <= maxDay else {
            return nil
        }
        return CalendarYMD(year: year, month: month, day: day)
    }

    public static func today(calendar: Calendar = .current) -> CalendarYMD {
        let comps = calendar.dateComponents([.year, .month, .day], from: Date())
        return CalendarYMD(
            year: comps.year ?? 1970,
            month: comps.month ?? 1,
            day: comps.day ?? 1
        )
    }

    public func toUTCDate() -> Date? {
        var comps = DateComponents()
        comps.year = year
        comps.month = month
        comps.day = day
        comps.hour = 12
        return Self.utcGregorian.date(from: comps)
    }

    public func addingDays(_ days: Int) -> CalendarYMD {
        guard days != 0 else { return self }
        let ordinal = Self.daysFromCivil(year: year, month: month, day: day)
        return Self.civilFromDays(ordinal + days)
    }

    public func daysFrom(_ other: CalendarYMD) -> Int {
        Self.daysFromCivil(year: year, month: month, day: day)
            - Self.daysFromCivil(year: other.year, month: other.month, day: other.day)
    }

    public func isFuture(from today: CalendarYMD) -> Bool {
        self > today
    }

    public func formattedRelative(from today: CalendarYMD) -> String {
        let delta = daysFrom(today)
        switch delta {
        case 0:
            return "Today"
        case 1:
            return "Tomorrow"
        case -1:
            return "Yesterday"
        case 2...6:
            return "In \(delta) days"
        case -6...(-2):
            return "\(-delta) days ago"
        default:
            let monthName = (1...12).contains(month) ? Self.monthAbbreviations[month - 1] : "\(month)"
            if year == today.year {
                return "\(monthName) \(day)"
            }
            return "\(monthName) \(day), \(year)"
        }
    }
}

public struct CalendarEpisode: Identifiable, Sendable, Equatable {
    public let id: String
    public let meta: MediaMeta
    public let videoId: String
    public let season: Int
    public let episode: Int
    public let title: String
    public let released: CalendarYMD
    public let watched: Bool
    public let thumbnail: URL?

    public init(
        meta: MediaMeta,
        videoId: String,
        season: Int,
        episode: Int,
        title: String,
        released: CalendarYMD,
        watched: Bool,
        thumbnail: URL? = nil
    ) {
        self.id = "\(meta.kind)::\(meta.id)::\(videoId)"
        self.meta = meta
        self.videoId = videoId
        self.season = season
        self.episode = episode
        self.title = title
        self.released = released
        self.watched = watched
        if let thumbnail {
            self.thumbnail = thumbnail
        } else {
            let episodeThumb = meta.videos.first(where: { $0.id == videoId })?.thumbnail
            self.thumbnail = episodeThumb ?? meta.background ?? meta.poster
        }
    }
}

public struct CalendarFetchReport: Sendable {
    public let updated: [(kind: String, id: String, videos: [VideoEpisode])]
    public let attempted: Int
    public let failed: Int

    public init(
        updated: [(kind: String, id: String, videos: [VideoEpisode])] = [],
        attempted: Int = 0,
        failed: Int = 0
    ) {
        self.updated = updated
        self.attempted = attempted
        self.failed = failed
    }
}

public enum CalendarEngine {
    public static let maxSeriesFetch = 40
    public static let maxConcurrentFetches = 4

    private struct PairKey: Hashable, Sendable {
        let first: String
        let second: String
    }

    private static func watchedKeys(from history: [WatchHistoryEntry]) -> Set<PairKey> {
        var keys = Set<PairKey>()
        for entry in history where entry.watched {
            keys.insert(PairKey(first: entry.meta.kind, second: entry.videoId))
        }
        return keys
    }

    private static func sortAscending(_ a: CalendarEpisode, _ b: CalendarEpisode) -> Bool {
        if a.released != b.released { return a.released < b.released }
        let nameOrder = a.meta.name.localizedCaseInsensitiveCompare(b.meta.name)
        if nameOrder != .orderedSame { return nameOrder == .orderedAscending }
        if a.season != b.season { return a.season < b.season }
        if a.episode != b.episode { return a.episode < b.episode }
        return a.videoId < b.videoId
    }

    private static func sortDescending(_ a: CalendarEpisode, _ b: CalendarEpisode) -> Bool {
        if a.released != b.released { return a.released > b.released }
        let nameOrder = a.meta.name.localizedCaseInsensitiveCompare(b.meta.name)
        if nameOrder != .orderedSame { return nameOrder == .orderedAscending }
        if a.season != b.season { return a.season > b.season }
        if a.episode != b.episode { return a.episode > b.episode }
        return a.videoId < b.videoId
    }

    public static func collectMonthEpisodes(
        library: [MediaMeta],
        history: [WatchHistoryEntry],
        year: Int,
        month: Int
    ) -> [Int: [CalendarEpisode]] {
        let watched = watchedKeys(from: history)
        var seen = Set<PairKey>()
        var byDay: [Int: [CalendarEpisode]] = [:]

        for meta in library {
            for video in meta.videos {
                guard let releasedRaw = video.released,
                      let date = CalendarYMD.parse(releasedRaw),
                      date.year == year,
                      date.month == month
                else {
                    continue
                }
                let dedupKey = PairKey(first: meta.id, second: video.id)
                guard seen.insert(dedupKey).inserted else {
                    continue
                }
                let ep = CalendarEpisode(
                    meta: meta,
                    videoId: video.id,
                    season: video.season,
                    episode: video.episode,
                    title: video.title,
                    released: date,
                    watched: watched.contains(PairKey(first: meta.kind, second: video.id)),
                    thumbnail: video.thumbnail ?? meta.background ?? meta.poster
                )
                byDay[date.day, default: []].append(ep)
            }
        }

        for day in byDay.keys {
            byDay[day]?.sort(by: sortAscending)
        }

        return byDay
    }

    public static func collectUpcomingAndRecent(
        library: [MediaMeta],
        history: [WatchHistoryEntry],
        today: CalendarYMD = .today(),
        windowDays: Int = 14
    ) -> (upcoming: [CalendarEpisode], recent: [CalendarEpisode]) {
        let clampedWindow = max(0, windowDays)
        let upcomingEnd = today.addingDays(clampedWindow)
        let recentStart = today.addingDays(-clampedWindow)

        let watched = watchedKeys(from: history)
        var seen = Set<PairKey>()
        var upcoming: [CalendarEpisode] = []
        var recent: [CalendarEpisode] = []

        for meta in library {
            for video in meta.videos {
                guard let releasedRaw = video.released,
                      let date = CalendarYMD.parse(releasedRaw)
                else {
                    continue
                }
                let inUpcoming = date >= today && date <= upcomingEnd
                let inRecent = date < today && date >= recentStart
                guard inUpcoming || inRecent else { continue }

                let dedupKey = PairKey(first: meta.id, second: video.id)
                guard seen.insert(dedupKey).inserted else { continue }

                let ep = CalendarEpisode(
                    meta: meta,
                    videoId: video.id,
                    season: video.season,
                    episode: video.episode,
                    title: video.title,
                    released: date,
                    watched: watched.contains(PairKey(first: meta.kind, second: video.id)),
                    thumbnail: video.thumbnail ?? meta.background ?? meta.poster
                )
                if inUpcoming {
                    upcoming.append(ep)
                } else {
                    recent.append(ep)
                }
            }
        }

        upcoming.sort(by: sortAscending)
        recent.sort(by: sortDescending)

        return (upcoming, recent)
    }

    public static func fetchLibrarySeriesMetas(
        library: [MediaMeta],
        addons: [Addon],
        client: StremioClient
    ) async -> CalendarFetchReport {
        var seen = Set<PairKey>()
        var targets: [(kind: String, id: String)] = []
        for meta in library {
            let isEpisodic = meta.kind == "series"
                || meta.kind == "anime"
                || (meta.kind != "movie" && !meta.videos.isEmpty)
            guard isEpisodic else { continue }
            let key = PairKey(first: meta.kind, second: meta.id)
            guard seen.insert(key).inserted else { continue }
            targets.append((kind: meta.kind, id: meta.id))
            if targets.count >= maxSeriesFetch {
                break
            }
        }

        let attempted = targets.count
        guard attempted > 0 else {
            return CalendarFetchReport()
        }
        guard !addons.isEmpty else {
            return CalendarFetchReport(updated: [], attempted: attempted, failed: attempted)
        }

        var updated: [(kind: String, id: String, videos: [VideoEpisode])] = []
        var failed = 0
        var nextIndex = 0

        await withTaskGroup(of: (kind: String, id: String, videos: [VideoEpisode])?.self) { group in
            let initialBatch = min(maxConcurrentFetches, targets.count)
            for _ in 0..<initialBatch {
                let target = targets[nextIndex]
                nextIndex += 1
                group.addTask {
                    await fetchSingleSeriesMeta(kind: target.kind, id: target.id, addons: addons, client: client)
                }
            }

            while let result = await group.next() {
                if let entry = result {
                    updated.append(entry)
                } else {
                    failed += 1
                }

                guard !Task.isCancelled else { break }

                if nextIndex < targets.count {
                    let target = targets[nextIndex]
                    nextIndex += 1
                    group.addTask {
                        await fetchSingleSeriesMeta(kind: target.kind, id: target.id, addons: addons, client: client)
                    }
                }
            }
        }

        return CalendarFetchReport(updated: updated, attempted: attempted, failed: failed)
    }

    private static func fetchSingleSeriesMeta(
        kind: String,
        id: String,
        addons: [Addon],
        client: StremioClient
    ) async -> (kind: String, id: String, videos: [VideoEpisode])? {
        for addon in addons where addon.supports(resource: "meta", kind: kind, id: id) {
            guard !Task.isCancelled else { return nil }
            if let fetched = try? await client.fetchMeta(addon: addon, kind: kind, id: id),
               fetched.kind == kind,
               fetched.id == id
            {
                return (kind: fetched.kind, id: fetched.id, videos: fetched.videos)
            }
        }
        return nil
    }
}
