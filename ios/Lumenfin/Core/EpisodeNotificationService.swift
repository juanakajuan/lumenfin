import Foundation
#if canImport(UserNotifications)
@preconcurrency import UserNotifications
#endif

public enum EpisodeNotificationEngine: Sendable {
    public static let maxUpcomingScheduledCount = 32
    public static let maxImmediateDeliveryCount = 10
    public static let identifierPrefix = "lumenfin.episode."
    public static let upcomingIdentifierPrefix = "lumenfin.episode.upcoming."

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

    public static func libraryKey(kind: String, id: String) -> String {
        "\(kind)::\(id)"
    }

    public static func collectNewEpisodeAlerts(
        library: [MediaMeta],
        history: [WatchHistoryEntry],
        subscribedKeys: Set<String>,
        alreadyNotifiedVideoIds: Set<String>,
        today: CalendarYMD,
        windowDays: Int = 7
    ) -> [CalendarEpisode] {
        guard !subscribedKeys.isEmpty else {
            return []
        }

        let clampedWindow = max(0, windowDays)
        let earliest = today.addingDays(-clampedWindow)
        let watched = watchedKeys(from: history)
        var seen = Set<PairKey>()
        var alerts: [CalendarEpisode] = []

        for meta in library {
            guard subscribedKeys.contains(libraryKey(kind: meta.kind, id: meta.id)) else {
                continue
            }
            for video in meta.videos {
                guard let releasedRaw = video.released,
                      let date = CalendarYMD.parse(releasedRaw),
                      date >= earliest,
                      date <= today
                else {
                    continue
                }
                if watched.contains(PairKey(first: meta.kind, second: video.id))
                    || alreadyNotifiedVideoIds.contains(video.id)
                {
                    continue
                }
                let dedupKey = PairKey(first: meta.id, second: video.id)
                guard seen.insert(dedupKey).inserted else {
                    continue
                }
                alerts.append(
                    CalendarEpisode(
                        meta: meta,
                        videoId: video.id,
                        season: video.season,
                        episode: video.episode,
                        title: video.title,
                        released: date,
                        watched: false,
                        thumbnail: video.thumbnail
                    )
                )
            }
        }

        alerts.sort(by: sortDescending)
        return alerts
    }

    public static func collectUpcomingEpisodeAlerts(
        library: [MediaMeta],
        history: [WatchHistoryEntry],
        subscribedKeys: Set<String>,
        today: CalendarYMD,
        windowDays: Int = 14
    ) -> [CalendarEpisode] {
        guard !subscribedKeys.isEmpty else {
            return []
        }

        let clampedWindow = max(0, windowDays)
        guard clampedWindow > 0 else {
            return []
        }

        let latest = today.addingDays(clampedWindow)
        let watched = watchedKeys(from: history)
        var seen = Set<PairKey>()
        var upcoming: [CalendarEpisode] = []

        for meta in library {
            guard subscribedKeys.contains(libraryKey(kind: meta.kind, id: meta.id)) else {
                continue
            }
            for video in meta.videos {
                guard let releasedRaw = video.released,
                      let date = CalendarYMD.parse(releasedRaw),
                      date > today,
                      date <= latest
                else {
                    continue
                }
                if watched.contains(PairKey(first: meta.kind, second: video.id)) {
                    continue
                }
                let dedupKey = PairKey(first: meta.id, second: video.id)
                guard seen.insert(dedupKey).inserted else {
                    continue
                }
                upcoming.append(
                    CalendarEpisode(
                        meta: meta,
                        videoId: video.id,
                        season: video.season,
                        episode: video.episode,
                        title: video.title,
                        released: date,
                        watched: false,
                        thumbnail: video.thumbnail
                    )
                )
            }
        }

        upcoming.sort(by: sortAscending)
        if upcoming.count > maxUpcomingScheduledCount {
            return Array(upcoming.prefix(maxUpcomingScheduledCount))
        }
        return upcoming
    }

    public static func notificationIdentifier(for episode: CalendarEpisode) -> String {
        "\(identifierPrefix)\(episode.meta.id).\(episode.videoId)"
    }

    public static func upcomingNotificationIdentifier(for episode: CalendarEpisode) -> String {
        "\(upcomingIdentifierPrefix)\(episode.meta.id).\(episode.videoId)"
    }

    public static func notificationContent(for episode: CalendarEpisode) -> (title: String, body: String) {
        let title: String
        if episode.season > 0 || episode.episode > 0 {
            let code = String(format: "S%02dE%02d", episode.season, episode.episode)
            title = "\(episode.meta.name) · \(code)"
        } else {
            title = episode.meta.name
        }

        let trimmedTitle = episode.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let body = trimmedTitle.isEmpty ? "New episode available" : trimmedTitle
        return (title: title, body: body)
    }
}

#if canImport(UserNotifications)
public final class EpisodeNotificationScheduler: Sendable {
    public static let shared = EpisodeNotificationScheduler()

    public init() {}

    private static var canUseNotificationCenter: Bool {
        Bundle.main.bundleURL.pathExtension == "app"
    }

    public func requestAuthorizationIfNeeded() async -> Bool {
        guard Self.canUseNotificationCenter else { return false }
        let center = UNUserNotificationCenter.current()
        let settings = await center.notificationSettings()
        switch settings.authorizationStatus {
        case .authorized, .provisional:
            return true
        case .notDetermined:
            return (try? await center.requestAuthorization(options: [.alert, .sound, .badge])) ?? false
        default:
            return false
        }
    }

    public func deliverNewAlerts(_ alerts: [CalendarEpisode]) async -> [String] {
        guard Self.canUseNotificationCenter, !alerts.isEmpty else {
            return []
        }

        let center = UNUserNotificationCenter.current()
        let status = await center.notificationSettings().authorizationStatus
        guard status == .authorized || status == .provisional else {
            return []
        }

        var deliveredVideoIds: [String] = []
        for episode in alerts.prefix(EpisodeNotificationEngine.maxImmediateDeliveryCount) {
            let text = EpisodeNotificationEngine.notificationContent(for: episode)
            let content = UNMutableNotificationContent()
            content.title = text.title
            content.body = text.body
            content.sound = .default
            content.userInfo = [
                "metaId": episode.meta.id,
                "metaKind": episode.meta.kind,
                "videoId": episode.videoId,
            ]

            let identifier = EpisodeNotificationEngine.notificationIdentifier(for: episode)
            let request = UNNotificationRequest(identifier: identifier, content: content, trigger: nil)
            do {
                try await center.add(request)
                deliveredVideoIds.append(episode.videoId)
            } catch {
                continue
            }
        }
        return deliveredVideoIds
    }

    public func syncUpcomingNotifications(for upcoming: [CalendarEpisode]) async {
        guard Self.canUseNotificationCenter else { return }
        let center = UNUserNotificationCenter.current()
        let pending = await center.pendingNotificationRequests()
        let staleIdentifiers = pending
            .map(\.identifier)
            .filter { $0.hasPrefix(EpisodeNotificationEngine.upcomingIdentifierPrefix) }
        if !staleIdentifiers.isEmpty {
            center.removePendingNotificationRequests(withIdentifiers: staleIdentifiers)
        }

        guard !upcoming.isEmpty else {
            return
        }

        let status = await center.notificationSettings().authorizationStatus
        guard status == .authorized || status == .provisional else {
            return
        }

        for episode in upcoming.prefix(EpisodeNotificationEngine.maxUpcomingScheduledCount) {
            var dateComponents = DateComponents()
            dateComponents.calendar = Calendar.current
            dateComponents.timeZone = TimeZone.current
            dateComponents.year = episode.released.year
            dateComponents.month = episode.released.month
            dateComponents.day = episode.released.day
            dateComponents.hour = 9
            dateComponents.minute = 0

            let trigger = UNCalendarNotificationTrigger(dateMatching: dateComponents, repeats: false)
            let text = EpisodeNotificationEngine.notificationContent(for: episode)
            let content = UNMutableNotificationContent()
            content.title = text.title
            content.body = text.body
            content.sound = .default
            content.userInfo = [
                "metaId": episode.meta.id,
                "metaKind": episode.meta.kind,
                "videoId": episode.videoId,
            ]

            let identifier = EpisodeNotificationEngine.upcomingNotificationIdentifier(for: episode)
            let request = UNNotificationRequest(identifier: identifier, content: content, trigger: trigger)
            try? await center.add(request)
        }
    }

    public func removeAllPendingEpisodeNotifications() async {
        guard Self.canUseNotificationCenter else { return }
        let center = UNUserNotificationCenter.current()
        let pending = await center.pendingNotificationRequests()
        let identifiers = pending
            .map(\.identifier)
            .filter { $0.hasPrefix(EpisodeNotificationEngine.identifierPrefix) }
        if !identifiers.isEmpty {
            center.removePendingNotificationRequests(withIdentifiers: identifiers)
        }
    }
}
#endif
