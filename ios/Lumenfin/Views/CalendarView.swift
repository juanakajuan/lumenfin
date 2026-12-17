import SwiftUI

public struct CalendarView: View {
    private struct EpisodeTarget: Hashable {
        let meta: MediaMeta
        let videoId: String
    }

    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router

    @State private var displayedYear: Int
    @State private var displayedMonth: Int
    @State private var selectedDay: Int

    private static let weekdayLabels = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    private static let monthNames = [
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December"
    ]

    private let gridColumns: [GridItem] = Array(
        repeating: GridItem(.flexible(), spacing: 4),
        count: 7
    )

    public init() {
        let today = CalendarYMD.today()
        self._displayedYear = State(initialValue: today.year)
        self._displayedMonth = State(initialValue: today.month)
        self._selectedDay = State(initialValue: today.day)
    }

    private var today: CalendarYMD {
        CalendarYMD.today()
    }

    private var hasLibrarySeries: Bool {
        store.library.contains { $0.isSeries || $0.kind == "series" || $0.kind == "anime" }
    }

    private var totalDaysInMonth: Int {
        Self.daysInMonth(year: displayedYear, month: displayedMonth)
    }

    private var clampedSelectedDay: Int {
        min(max(selectedDay, 1), totalDaysInMonth)
    }

    private var selectedDate: CalendarYMD {
        CalendarYMD(year: displayedYear, month: displayedMonth, day: clampedSelectedDay)
    }

    private var leadingBlankCount: Int {
        Self.leadingMondayBlanks(year: displayedYear, month: displayedMonth)
    }

    private var trailingBlankCount: Int {
        let used = leadingBlankCount + totalDaysInMonth
        return (7 - (used % 7)) % 7
    }

    private var monthTitle: String {
        let name = (1...12).contains(displayedMonth) ? Self.monthNames[displayedMonth - 1] : "\(displayedMonth)"
        return "\(name) \(displayedYear)"
    }

    public var body: some View {
        let episodesByDay = store.monthCalendarEpisodes(year: displayedYear, month: displayedMonth)
        let selectedEpisodes = episodesByDay[clampedSelectedDay] ?? []
        let upcomingAndRecent = store.upcomingAndRecentCalendarEpisodes(windowDays: 14)
        let upcoming = upcomingAndRecent.upcoming.filter { $0.released != selectedDate }
        let recent = upcomingAndRecent.recent.filter { $0.released != selectedDate }

        NavigationStack {
            ZStack {
                LumenfinTheme.pageBackgroundGradient
                    .ignoresSafeArea()

                ScrollView(.vertical, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: 18) {
                        calendarHeader

                        if let error = store.calendarError {
                            calendarErrorBanner(error)
                        }

                        if !hasLibrarySeries {
                            emptyCalendarState
                        } else {
                            monthGridCard(episodesByDay: episodesByDay)

                            selectedDaySection(episodes: selectedEpisodes)

                            if !upcoming.isEmpty {
                                episodeListSection(
                                    title: "UPCOMING (NEXT 14 DAYS)",
                                    episodes: upcoming
                                )
                            }

                            if !recent.isEmpty {
                                episodeListSection(
                                    title: "RECENTLY AIRED",
                                    episodes: recent
                                )
                            }

                            legendFooter
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
                    .padding(.bottom, 108)
                }
                .refreshable {
                    await store.refreshCalendar()
                }
            }
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: EpisodeTarget.self) { target in
                DetailView(meta: target.meta, initialEpisodeId: target.videoId)
            }
            .task {
                if hasLibrarySeries && store.calendarLastUpdated == nil && !store.calendarLoading {
                    await store.refreshCalendar()
                }
            }
        }
    }

    // MARK: - Header

    private var calendarHeader: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 8) {
                Text("Calendar")
                    .font(.system(size: 28, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer(minLength: 8)

                Button {
                    jumpToToday()
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: "calendar")
                            .font(.system(size: 11.5, weight: .semibold))
                        Text("Today")
                            .font(.system(size: 12.5, weight: .semibold))
                    }
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 7)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )
                }
                .buttonStyle(.plain)

                Button {
                    Task {
                        await store.refreshCalendar()
                    }
                } label: {
                    HStack(spacing: 6) {
                        if store.calendarLoading {
                            ProgressView()
                                .controlSize(.mini)
                                .tint(LumenfinTheme.fgTertiary)
                        } else {
                            Image(systemName: "arrow.clockwise")
                                .font(.system(size: 11.5, weight: .semibold))
                        }
                        Text(store.calendarLoading ? "Syncing…" : "Refresh")
                            .font(.system(size: 12.5, weight: .semibold))
                    }
                    .foregroundStyle(store.calendarLoading ? LumenfinTheme.fgTertiary : LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 7)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.surface)
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )
                    )
                }
                .buttonStyle(.plain)
                .disabled(store.calendarLoading)
            }

            HStack(spacing: 12) {
                monthNavButton(systemImage: "chevron.left", label: "Previous month") {
                    stepMonth(by: -1)
                }

                Spacer(minLength: 0)

                Text(monthTitle)
                    .font(.system(size: 18, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .monospacedDigit()

                Spacer(minLength: 0)

                monthNavButton(systemImage: "chevron.right", label: "Next month") {
                    stepMonth(by: 1)
                }
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 6)
            .lumenfinGlassCard(cornerRadius: 14)
        }
    }

    private func monthNavButton(
        systemImage: String,
        label: String,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Circle()
                .fill(LumenfinTheme.surface)
                .frame(width: 34, height: 34)
                .overlay(
                    Circle()
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
                .overlay {
                    Image(systemName: systemImage)
                        .font(.system(size: 12, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }

    // MARK: - Monthly Grid

    private func monthGridCard(episodesByDay: [Int: [CalendarEpisode]]) -> some View {
        VStack(spacing: 6) {
            LazyVGrid(columns: gridColumns, spacing: 4) {
                ForEach(Self.weekdayLabels, id: \.self) { label in
                    Text(label)
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 4)
                }
            }

            LazyVGrid(columns: gridColumns, spacing: 4) {
                ForEach(0..<leadingBlankCount, id: \.self) { index in
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .fill(LumenfinTheme.cellEmptyBg)
                        .frame(height: 74)
                        .id("lead-\(index)")
                }

                ForEach(1...totalDaysInMonth, id: \.self) { day in
                    let dayEpisodes = episodesByDay[day] ?? []
                    let cellDate = CalendarYMD(year: displayedYear, month: displayedMonth, day: day)
                    let isToday = cellDate == today
                    let isSelected = day == clampedSelectedDay

                    dayCell(
                        day: day,
                        date: cellDate,
                        episodes: dayEpisodes,
                        isToday: isToday,
                        isSelected: isSelected
                    )
                }

                ForEach(0..<trailingBlankCount, id: \.self) { index in
                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                        .fill(LumenfinTheme.cellEmptyBg)
                        .frame(height: 74)
                        .id("trail-\(index)")
                }
            }
        }
        .padding(10)
        .lumenfinGlassCard(cornerRadius: 16)
    }

    private func dayCell(
        day: Int,
        date: CalendarYMD,
        episodes: [CalendarEpisode],
        isToday: Bool,
        isSelected: Bool
    ) -> some View {
        let allWatched = !episodes.isEmpty && episodes.allSatisfy(\.watched)
        let isFuture = date.isFuture(from: today)
        let pillBg: Color = allWatched
            ? LumenfinTheme.actionSoft
            : (isFuture ? LumenfinTheme.notice.opacity(0.18) : LumenfinTheme.accentSoft)
        let pillFg: Color = allWatched
            ? LumenfinTheme.action
            : (isFuture ? LumenfinTheme.notice : LumenfinTheme.accent)

        return Button {
            withAnimation(.snappy(duration: 0.18)) {
                selectedDay = day
            }
        } label: {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 2) {
                    Text("\(day)")
                        .font(.system(size: 11, weight: isToday || isSelected ? .bold : .semibold).monospacedDigit())
                        .foregroundStyle(isToday ? LumenfinTheme.accent : (isSelected ? LumenfinTheme.fgPrimary : LumenfinTheme.fgSecondary))

                    Spacer(minLength: 0)

                    if !episodes.isEmpty {
                        Text("\(episodes.count)")
                            .font(.system(size: 9, weight: .bold).monospacedDigit())
                            .foregroundStyle(pillFg)
                            .padding(.horizontal, 4)
                            .padding(.vertical, 1)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(pillBg)
                            )
                    }
                }

                Spacer(minLength: 0)

                if let first = episodes.first {
                    miniPoster(for: first.meta)
                        .frame(width: 22, height: 30)
                        .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
                        .frame(maxWidth: .infinity, alignment: .center)
                }

                if !episodes.isEmpty {
                    HStack(spacing: 3) {
                        ForEach(Array(episodes.prefix(4).enumerated()), id: \.offset) { _, ep in
                            Circle()
                                .fill(statusDotColor(for: ep))
                                .frame(width: 4.5, height: 4.5)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .center)
                }
            }
            .padding(5)
            .frame(maxWidth: .infinity)
            .frame(height: 74)
            .background(
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .fill(isSelected ? LumenfinTheme.accentSoft : LumenfinTheme.surface)
                    .overlay(
                        RoundedRectangle(cornerRadius: 9, style: .continuous)
                            .strokeBorder(
                                isToday
                                    ? LumenfinTheme.accent
                                    : (isSelected ? LumenfinTheme.accentBorder : Color.clear),
                                lineWidth: isToday ? 1.5 : 1
                            )
                    )
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(monthTitle) \(day), \(episodes.count) episodes")
    }

    @ViewBuilder
    private func miniPoster(for meta: MediaMeta) -> some View {
        if let url = meta.poster {
            AsyncImage(url: url) { phase in
                switch phase {
                case let .success(image):
                    image
                        .resizable()
                        .scaledToFill()
                case .empty, .failure:
                    LumenfinTheme.cardBg
                @unknown default:
                    LumenfinTheme.cardBg
                }
            }
        } else {
            LumenfinTheme.cardBg
        }
    }

    private func statusDotColor(for ep: CalendarEpisode) -> Color {
        if ep.watched {
            return LumenfinTheme.action
        }
        if ep.released.isFuture(from: today) {
            return LumenfinTheme.notice
        }
        return LumenfinTheme.accent
    }

    // MARK: - Episode Lists

    private func selectedDaySection(episodes: [CalendarEpisode]) -> some View {
        let heading = "\(selectedDate.formattedRelative(from: today)) · \(formattedShortDate(selectedDate))"

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text(heading.uppercased())
                    .font(.system(size: 11.5, weight: .bold))
                    .tracking(0.8)
                    .foregroundStyle(LumenfinTheme.fgTertiary)

                Spacer(minLength: 0)

                Text("\(episodes.count) \(episodes.count == 1 ? "episode" : "episodes")")
                    .font(.system(size: 11.5, weight: .semibold).monospacedDigit())
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }

            if episodes.isEmpty {
                HStack(spacing: 10) {
                    Image(systemName: "calendar.badge.clock")
                        .font(.system(size: 16, weight: .medium))
                        .foregroundStyle(LumenfinTheme.fgTertiary)

                    Text("No episodes scheduled for this day.")
                        .font(.system(size: 13.5))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14)
                .lumenfinGlassCard(cornerRadius: 14)
            } else {
                VStack(spacing: 10) {
                    ForEach(episodes) { ep in
                        episodeRowLink(ep)
                    }
                }
            }
        }
    }

    private func episodeListSection(title: String, episodes: [CalendarEpisode]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Text(title)
                    .font(.system(size: 11.5, weight: .bold))
                    .tracking(0.8)
                    .foregroundStyle(LumenfinTheme.fgTertiary)

                Spacer(minLength: 0)

                Text("\(episodes.count)")
                    .font(.system(size: 11.5, weight: .semibold).monospacedDigit())
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }

            VStack(spacing: 10) {
                ForEach(episodes) { ep in
                    episodeRowLink(ep)
                }
            }
        }
    }

    private func episodeRowLink(_ ep: CalendarEpisode) -> some View {
        NavigationLink(value: EpisodeTarget(meta: ep.meta, videoId: ep.videoId)) {
            CalendarEpisodeRow(
                episode: ep,
                today: today,
                blurUnwatched: store.blurUnwatched
            )
        }
        .buttonStyle(.plain)
    }

    // MARK: - Legend, Error & Empty States

    private var legendFooter: some View {
        HStack(spacing: 16) {
            legendItem(color: LumenfinTheme.action, label: "Watched")
            legendItem(color: LumenfinTheme.accent, label: "Unwatched")
            legendItem(color: LumenfinTheme.notice, label: "Upcoming")
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .lumenfinGlassCard(cornerRadius: 12)
    }

    private func legendItem(color: Color, label: String) -> some View {
        HStack(spacing: 6) {
            Circle()
                .fill(color)
                .frame(width: 7, height: 7)
            Text(label)
                .font(.system(size: 11.5, weight: .medium))
                .foregroundStyle(LumenfinTheme.fgSecondary)
        }
    }

    private func calendarErrorBanner(_ message: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(LumenfinTheme.warning)

            Text(message)
                .font(.system(size: 12.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .lineLimit(2)

            Spacer(minLength: 8)

            Button {
                Task {
                    await store.refreshCalendar()
                }
            } label: {
                Text("Retry")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.surfaceHover)
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderMedium, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.plain)
        }
        .padding(14)
        .lumenfinGlassCard(cornerRadius: 14)
    }

    private var emptyCalendarState: some View {
        VStack(spacing: 14) {
            ZStack {
                Circle()
                    .fill(LumenfinTheme.accentSoft)
                    .frame(width: 56, height: 56)
                    .overlay(
                        Circle()
                            .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                    )

                Image(systemName: "calendar")
                    .font(.system(size: 22, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)
            }

            Text("No Series in Library")
                .font(.system(size: 18, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("Add series to your library to track upcoming and recently aired episodes on your calendar.")
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)

            Button {
                router.openDiscover(kind: "series")
            } label: {
                Text("Discover Series")
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(Color.white)
                    .padding(.horizontal, 24)
                    .padding(.vertical, 11)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.accent)
                    )
            }
            .buttonStyle(.plain)
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 36)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    // MARK: - Date Helpers

    private func stepMonth(by delta: Int) {
        var nextMonth = displayedMonth + delta
        var nextYear = displayedYear
        while nextMonth < 1 {
            nextMonth += 12
            nextYear -= 1
        }
        while nextMonth > 12 {
            nextMonth -= 12
            nextYear += 1
        }
        displayedYear = nextYear
        displayedMonth = nextMonth
        let maxDay = Self.daysInMonth(year: nextYear, month: nextMonth)
        selectedDay = min(selectedDay, maxDay)
    }

    private func jumpToToday() {
        let now = CalendarYMD.today()
        displayedYear = now.year
        displayedMonth = now.month
        selectedDay = now.day
    }

    private func formattedShortDate(_ ymd: CalendarYMD) -> String {
        let shortMonths = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        let monthName = (1...12).contains(ymd.month) ? shortMonths[ymd.month - 1] : "\(ymd.month)"
        return "\(monthName) \(ymd.day)"
    }

    private static var utcGregorian: Calendar {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(secondsFromGMT: 0) ?? .gmt
        return cal
    }

    private static func daysInMonth(year: Int, month: Int) -> Int {
        var comps = DateComponents()
        comps.year = year
        comps.month = month
        comps.day = 1
        comps.hour = 12
        guard let date = utcGregorian.date(from: comps),
              let range = utcGregorian.range(of: .day, in: .month, for: date)
        else {
            return 30
        }
        return range.count
    }

    private static func leadingMondayBlanks(year: Int, month: Int) -> Int {
        var comps = DateComponents()
        comps.year = year
        comps.month = month
        comps.day = 1
        comps.hour = 12
        guard let date = utcGregorian.date(from: comps) else { return 0 }
        let weekday = utcGregorian.component(.weekday, from: date)
        return (weekday + 5) % 7
    }
}

private struct CalendarEpisodeRow: View {
    let episode: CalendarEpisode
    let today: CalendarYMD
    let blurUnwatched: Bool

    private var shouldBlur: Bool {
        blurUnwatched && !episode.watched
    }

    private var episodeLabel: String {
        let code = String(format: "S%02dE%02d", episode.season, episode.episode)
        let trimmedTitle = episode.title.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmedTitle.isEmpty {
            return code
        }
        return "\(code) · \(trimmedTitle)"
    }

    private var isUpcoming: Bool {
        episode.released.isFuture(from: today)
    }

    var body: some View {
        HStack(spacing: 12) {
            ZStack {
                Color.clear
                    .frame(width: 108, height: 64)
                    .overlay {
                        thumbnailImage
                            .blur(radius: shouldBlur ? 12 : 0)
                    }
                    .overlay {
                        LumenfinTheme.thumbScrim
                    }

                if shouldBlur {
                    VStack(spacing: 2) {
                        Image(systemName: "eye.slash.fill")
                            .font(.system(size: 11, weight: .semibold))
                        Text("Spoiler hidden")
                            .font(.system(size: 9.5, weight: .semibold))
                    }
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 4)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.overlayBadge)
                    )
                }
            }
            .frame(width: 108, height: 64)
            .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: 9, style: .continuous)
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
            }

            VStack(alignment: .leading, spacing: 4) {
                Text(episode.meta.name)
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .lineLimit(1)

                Text(episodeLabel)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .lineLimit(1)

                HStack(spacing: 8) {
                    Text(episode.released.formattedRelative(from: today))
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgTertiary)

                    if episode.watched {
                        statusPill(
                            text: "Watched",
                            fg: LumenfinTheme.action,
                            bg: LumenfinTheme.actionSoft,
                            border: LumenfinTheme.actionBorder
                        )
                    } else if isUpcoming {
                        statusPill(
                            text: "Upcoming",
                            fg: LumenfinTheme.notice,
                            bg: LumenfinTheme.notice.opacity(0.16),
                            border: LumenfinTheme.notice.opacity(0.40)
                        )
                    }
                }
            }

            Spacer(minLength: 4)

            Image(systemName: "chevron.right")
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgTertiary)
        }
        .padding(11)
        .lumenfinGlassCard(cornerRadius: 14)
        .contentShape(Rectangle())
    }

    private func statusPill(text: String, fg: Color, bg: Color, border: Color) -> some View {
        Text(text)
            .font(.system(size: 10, weight: .bold))
            .foregroundStyle(fg)
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(
                Capsule(style: .continuous)
                    .fill(bg)
                    .overlay(
                        Capsule(style: .continuous)
                            .strokeBorder(border, lineWidth: 0.75)
                    )
            )
    }

    @ViewBuilder
    private var thumbnailImage: some View {
        if let url = episode.thumbnail {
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
            Image(systemName: "tv")
                .font(.system(size: 18, weight: .light))
                .foregroundStyle(LumenfinTheme.fgMuted)
        }
    }
}
