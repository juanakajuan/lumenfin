import Foundation
import XCTest

final class EpisodeNotificationTests: XCTestCase {
    private func makeVideo(
        id: String,
        season: Int,
        episode: Int,
        title: String,
        released: String?
    ) -> VideoEpisode {
        VideoEpisode(
            id: id,
            title: title,
            season: season,
            episode: episode,
            released: released
        )
    }

    private func makeSeries(
        id: String,
        name: String,
        kind: String = "series",
        videos: [VideoEpisode]
    ) -> MediaMeta {
        MediaMeta(
            id: id,
            kind: kind,
            name: name,
            videos: videos
        )
    }

    private func makeHistoryEntry(
        meta: MediaMeta,
        videoId: String,
        watched: Bool
    ) -> WatchHistoryEntry {
        WatchHistoryEntry(
            meta: meta,
            videoId: videoId,
            positionSeconds: watched ? 2400 : 300,
            durationSeconds: 2400,
            watched: watched,
            timesWatched: watched ? 1 : 0,
            updatedAt: Date()
        )
    }

    func testLibraryKeyFormatMatchesAppStoreConvention() {
        XCTAssertEqual(
            EpisodeNotificationEngine.libraryKey(kind: "series", id: "tt0903747"),
            "series::tt0903747"
        )
        XCTAssertEqual(
            EpisodeNotificationEngine.libraryKey(kind: "anime", id: "kitsu:7442"),
            "anime::kitsu:7442"
        )
    }

    func testCollectNewEpisodeAlertsFiltersSubscribedWatchedNotifiedAndWindow() {
        let today = CalendarYMD(year: 2026, month: 6, day: 15)
        let subscribedShow = makeSeries(
            id: "tt555",
            name: "Subscribed Show",
            videos: [
                makeVideo(id: "tt555:1:1", season: 1, episode: 1, title: "Too Old", released: "2026-06-07"),
                makeVideo(id: "tt555:1:2", season: 1, episode: 2, title: "Window Lower Bound", released: "2026-06-08"),
                makeVideo(id: "tt555:1:3", season: 1, episode: 3, title: "Watched", released: "2026-06-12"),
                makeVideo(id: "tt555:1:4", season: 1, episode: 4, title: "Already Notified", released: "2026-06-13"),
                makeVideo(id: "tt555:1:5", season: 1, episode: 5, title: "In Progress Unwatched", released: "2026-06-14T18:30:00.000Z"),
                makeVideo(id: "tt555:1:6", season: 1, episode: 6, title: "Airs Today", released: "2026-06-15"),
                makeVideo(id: "tt555:1:7", season: 1, episode: 7, title: "Future", released: "2026-06-16"),
                makeVideo(id: "tt555:1:8", season: 1, episode: 8, title: "Invalid Date", released: "not-a-date"),
                makeVideo(id: "tt555:1:9", season: 1, episode: 9, title: "Missing Date", released: nil),
            ]
        )
        let unsubscribedShow = makeSeries(
            id: "tt666",
            name: "Other Show",
            videos: [
                makeVideo(id: "tt666:1:1", season: 1, episode: 1, title: "Ignored", released: "2026-06-14"),
            ]
        )
        let movieKindCollision = MediaMeta(
            id: "tt555:1:6",
            kind: "movie",
            name: "Movie Collision"
        )
        let history = [
            makeHistoryEntry(meta: subscribedShow, videoId: "tt555:1:3", watched: true),
            makeHistoryEntry(meta: subscribedShow, videoId: "tt555:1:5", watched: false),
            makeHistoryEntry(meta: movieKindCollision, videoId: "tt555:1:6", watched: true),
        ]
        let subscribedKeys: Set<String> = [
            EpisodeNotificationEngine.libraryKey(kind: "series", id: "tt555"),
        ]
        let alreadyNotified: Set<String> = ["tt555:1:4"]

        let alerts = EpisodeNotificationEngine.collectNewEpisodeAlerts(
            library: [subscribedShow, unsubscribedShow],
            history: history,
            subscribedKeys: subscribedKeys,
            alreadyNotifiedVideoIds: alreadyNotified,
            today: today,
            windowDays: 7
        )

        XCTAssertEqual(alerts.map(\.videoId), ["tt555:1:6", "tt555:1:5", "tt555:1:2"])
        XCTAssertTrue(alerts.allSatisfy { !$0.watched })
    }

    func testCollectNewEpisodeAlertsHandlesEmptySubscriptionsAndZeroOrNegativeWindow() {
        let today = CalendarYMD(year: 2026, month: 6, day: 15)
        let show = makeSeries(
            id: "tt700",
            name: "Window Show",
            videos: [
                makeVideo(id: "tt700:1:1", season: 1, episode: 1, title: "Yesterday", released: "2026-06-14"),
                makeVideo(id: "tt700:1:2", season: 1, episode: 2, title: "Today", released: "2026-06-15"),
            ]
        )
        let subscribedKeys: Set<String> = [
            EpisodeNotificationEngine.libraryKey(kind: "series", id: "tt700"),
        ]

        let emptySub = EpisodeNotificationEngine.collectNewEpisodeAlerts(
            library: [show],
            history: [],
            subscribedKeys: [],
            alreadyNotifiedVideoIds: [],
            today: today,
            windowDays: 7
        )
        XCTAssertTrue(emptySub.isEmpty)

        let negativeWindow = EpisodeNotificationEngine.collectNewEpisodeAlerts(
            library: [show],
            history: [],
            subscribedKeys: subscribedKeys,
            alreadyNotifiedVideoIds: [],
            today: today,
            windowDays: -3
        )
        XCTAssertEqual(negativeWindow.map(\.videoId), ["tt700:1:2"])
    }

    func testCollectNewEpisodeAlertsDeduplicatesAndSortsDescending() {
        let today = CalendarYMD(year: 2026, month: 6, day: 15)
        let showSeverance = makeSeries(
            id: "tt101",
            name: "Severance",
            videos: [
                makeVideo(id: "tt101:1:1", season: 1, episode: 1, title: "S1E1", released: "2026-06-14"),
                makeVideo(id: "tt101:1:2", season: 1, episode: 2, title: "S1E2", released: "2026-06-14"),
                makeVideo(id: "tt101:1:2", season: 1, episode: 2, title: "S1E2 Duplicate", released: "2026-06-14"),
                makeVideo(id: "tt101:2:1", season: 2, episode: 1, title: "S2E1", released: "2026-06-14"),
                makeVideo(id: "tt101:2:2", season: 2, episode: 2, title: "Newest", released: "2026-06-15"),
            ]
        )
        let showAndor = makeSeries(
            id: "tt102",
            name: "andor",
            videos: [
                makeVideo(id: "tt102:1:1", season: 1, episode: 1, title: "Andor Ep", released: "2026-06-14"),
            ]
        )
        let subscribedKeys: Set<String> = [
            EpisodeNotificationEngine.libraryKey(kind: "series", id: "tt101"),
            EpisodeNotificationEngine.libraryKey(kind: "series", id: "tt102"),
        ]

        let alerts = EpisodeNotificationEngine.collectNewEpisodeAlerts(
            library: [showSeverance, showSeverance, showAndor],
            history: [],
            subscribedKeys: subscribedKeys,
            alreadyNotifiedVideoIds: [],
            today: today,
            windowDays: 7
        )

        XCTAssertEqual(
            alerts.map(\.videoId),
            ["tt101:2:2", "tt102:1:1", "tt101:2:1", "tt101:1:2", "tt101:1:1"]
        )
    }

    func testCollectUpcomingEpisodeAlertsFiltersFutureWindowWatchedAndSubscribed() {
        let today = CalendarYMD(year: 2026, month: 6, day: 15)
        let show = makeSeries(
            id: "tt800",
            name: "Upcoming Show",
            videos: [
                makeVideo(id: "tt800:1:1", season: 1, episode: 1, title: "Past", released: "2026-06-14"),
                makeVideo(id: "tt800:1:2", season: 1, episode: 2, title: "Today Excluded", released: "2026-06-15"),
                makeVideo(id: "tt800:1:3", season: 1, episode: 3, title: "Tomorrow", released: "2026-06-16"),
                makeVideo(id: "tt800:1:4", season: 1, episode: 4, title: "Watched Future", released: "2026-06-20"),
                makeVideo(id: "tt800:1:5", season: 1, episode: 5, title: "Window Upper Bound", released: "2026-06-29"),
                makeVideo(id: "tt800:1:5", season: 1, episode: 5, title: "Window Upper Bound Dup", released: "2026-06-29"),
                makeVideo(id: "tt800:1:6", season: 1, episode: 6, title: "Beyond Window", released: "2026-06-30"),
            ]
        )
        let unsubscribed = makeSeries(
            id: "tt801",
            name: "Unsubscribed Future",
            videos: [
                makeVideo(id: "tt801:1:1", season: 1, episode: 1, title: "Ignored", released: "2026-06-18"),
            ]
        )
        let history = [
            makeHistoryEntry(meta: show, videoId: "tt800:1:4", watched: true),
        ]
        let subscribedKeys: Set<String> = [
            EpisodeNotificationEngine.libraryKey(kind: "series", id: "tt800"),
        ]

        let upcoming = EpisodeNotificationEngine.collectUpcomingEpisodeAlerts(
            library: [show, unsubscribed],
            history: history,
            subscribedKeys: subscribedKeys,
            today: today,
            windowDays: 14
        )

        XCTAssertEqual(upcoming.map(\.videoId), ["tt800:1:3", "tt800:1:5"])

        let zeroWindow = EpisodeNotificationEngine.collectUpcomingEpisodeAlerts(
            library: [show],
            history: [],
            subscribedKeys: subscribedKeys,
            today: today,
            windowDays: 0
        )
        XCTAssertTrue(zeroWindow.isEmpty)
    }

    func testCollectUpcomingEpisodeAlertsSortsAscendingAndCapsAtThirtyTwo() {
        let today = CalendarYMD(year: 2026, month: 6, day: 1)
        var videos: [VideoEpisode] = []
        for index in (1...40).reversed() {
            let ymd = today.addingDays((index % 14) + 1)
            let releaseDate = String(format: "%04d-%02d-%02d", ymd.year, ymd.month, ymd.day)
            videos.append(
                makeVideo(
                    id: String(format: "tt900:1:%02d", index),
                    season: 1,
                    episode: index,
                    title: "Episode \(index)",
                    released: releaseDate
                )
            )
        }
        let showA = makeSeries(id: "tt900", name: "Zephyr", videos: videos)
        let showB = makeSeries(
            id: "tt901",
            name: "alpha",
            videos: [
                makeVideo(id: "tt901:1:1", season: 1, episode: 1, title: "First", released: "2026-06-02"),
            ]
        )
        let subscribedKeys: Set<String> = [
            EpisodeNotificationEngine.libraryKey(kind: "series", id: "tt900"),
            EpisodeNotificationEngine.libraryKey(kind: "series", id: "tt901"),
        ]

        let upcoming = EpisodeNotificationEngine.collectUpcomingEpisodeAlerts(
            library: [showA, showB],
            history: [],
            subscribedKeys: subscribedKeys,
            today: today,
            windowDays: 14
        )

        XCTAssertEqual(upcoming.count, EpisodeNotificationEngine.maxUpcomingScheduledCount)
        XCTAssertEqual(upcoming.count, 32)
        XCTAssertEqual(upcoming.first?.videoId, "tt901:1:1")
        for idx in 1..<upcoming.count {
            XCTAssertLessThanOrEqual(upcoming[idx - 1].released, upcoming[idx].released)
        }
    }

    func testNotificationIdentifiersAndContentFormatting() {
        let show = makeSeries(id: "tt0944947", name: "Severance", videos: [])
        let standardEpisode = CalendarEpisode(
            meta: show,
            videoId: "tt0944947:1:4",
            season: 1,
            episode: 4,
            title: "The You You Are",
            released: CalendarYMD(year: 2026, month: 6, day: 15),
            watched: false
        )

        XCTAssertEqual(
            EpisodeNotificationEngine.notificationIdentifier(for: standardEpisode),
            "lumenfin.episode.tt0944947.tt0944947:1:4"
        )
        XCTAssertEqual(
            EpisodeNotificationEngine.upcomingNotificationIdentifier(for: standardEpisode),
            "lumenfin.episode.upcoming.tt0944947.tt0944947:1:4"
        )
        XCTAssertTrue(
            EpisodeNotificationEngine.upcomingNotificationIdentifier(for: standardEpisode)
                .hasPrefix(EpisodeNotificationEngine.identifierPrefix)
        )

        let standardContent = EpisodeNotificationEngine.notificationContent(for: standardEpisode)
        XCTAssertEqual(standardContent.title, "Severance · S01E04")
        XCTAssertEqual(standardContent.body, "The You You Are")

        let emptyTitleEpisode = CalendarEpisode(
            meta: show,
            videoId: "tt0944947:2:12",
            season: 2,
            episode: 12,
            title: "   \n  ",
            released: CalendarYMD(year: 2026, month: 6, day: 16),
            watched: false
        )
        let emptyTitleContent = EpisodeNotificationEngine.notificationContent(for: emptyTitleEpisode)
        XCTAssertEqual(emptyTitleContent.title, "Severance · S02E12")
        XCTAssertEqual(emptyTitleContent.body, "New episode available")

        let unnumberedEpisode = CalendarEpisode(
            meta: show,
            videoId: "tt0944947:special",
            season: 0,
            episode: 0,
            title: "  Bonus Feature  ",
            released: CalendarYMD(year: 2026, month: 6, day: 17),
            watched: false
        )
        let unnumberedContent = EpisodeNotificationEngine.notificationContent(for: unnumberedEpisode)
        XCTAssertEqual(unnumberedContent.title, "Severance")
        XCTAssertEqual(unnumberedContent.body, "Bonus Feature")
    }
}
