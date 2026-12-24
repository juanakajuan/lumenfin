import Foundation
#if canImport(UserNotifications)
@preconcurrency import UserNotifications
#endif

public enum EpisodeNotificationEngine: Sendable {
    public static let maxUpcomingScheduledCount = 32
    public static let maxImmediateDeliveryCount = 10
    public static let identifierPrefix = "lumenfin.episode."
    public static let upcomingIdentifierPrefix = "lumenfin.episode.upcoming."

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
        let watched = CalendarEngine.watchedKeys(from: history)
        var seen = Set<CalendarEngine.PairKey>()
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
                if watched.contains(CalendarEngine.PairKey(first: meta.kind, second: video.id))
                    || alreadyNotifiedVideoIds.contains(video.id)
                {
                    continue
                }
                let dedupKey = CalendarEngine.PairKey(first: meta.id, second: video.id)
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

        alerts.sort(by: CalendarEngine.sortDescending)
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
        let watched = CalendarEngine.watchedKeys(from: history)
        var seen = Set<CalendarEngine.PairKey>()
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
                if watched.contains(CalendarEngine.PairKey(first: meta.kind, second: video.id)) {
                    continue
                }
                let dedupKey = CalendarEngine.PairKey(first: meta.id, second: video.id)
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

        upcoming.sort(by: CalendarEngine.sortAscending)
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

    public func requestAuthorizationIfNeeded() async -> Bool {
        await LocalNotificationCenter.requestAuthorizationIfNeeded()
    }

    public func deliverNewAlerts(_ alerts: [CalendarEpisode]) async -> [String] {
        guard !alerts.isEmpty, await LocalNotificationCenter.isAuthorized() else {
            return []
        }

        var deliveredVideoIds: [String] = []
        for episode in alerts.prefix(EpisodeNotificationEngine.maxImmediateDeliveryCount) {
            let identifier = EpisodeNotificationEngine.notificationIdentifier(for: episode)
            if await LocalNotificationCenter.add(Self.notification(for: episode, identifier: identifier)) {
                deliveredVideoIds.append(episode.videoId)
            }
        }
        return deliveredVideoIds
    }

    public func syncUpcomingNotifications(for upcoming: [CalendarEpisode]) async {
        await LocalNotificationCenter.removePending(withPrefix: EpisodeNotificationEngine.upcomingIdentifierPrefix)
        guard !upcoming.isEmpty, await LocalNotificationCenter.isAuthorized() else {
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

            let identifier = EpisodeNotificationEngine.upcomingNotificationIdentifier(for: episode)
            _ = await LocalNotificationCenter.add(
                Self.notification(for: episode, identifier: identifier),
                trigger: UNCalendarNotificationTrigger(dateMatching: dateComponents, repeats: false)
            )
        }
    }

    public func removeAllPendingEpisodeNotifications() async {
        await LocalNotificationCenter.removePending(withPrefix: EpisodeNotificationEngine.identifierPrefix)
    }

    private static func notification(for episode: CalendarEpisode, identifier: String) -> MediaNotification {
        let text = EpisodeNotificationEngine.notificationContent(for: episode)
        return MediaNotification(
            identifier: identifier,
            title: text.title,
            body: text.body,
            meta: episode.meta,
            videoId: episode.videoId
        )
    }
}
#endif
