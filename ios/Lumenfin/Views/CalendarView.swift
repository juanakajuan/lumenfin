import SwiftUI

public struct CalendarView: View {
    private struct EpisodeTarget: Hashable {
        let meta: MediaMeta
        let videoId: String
    }

    private struct CalendarPosterLayout: Sendable {
        let shown: Int
        let width: CGFloat
        let height: CGFloat
        let cornerRadius: CGFloat
    }

    private struct CalendarGridMetrics: Sendable {
        let cellWidth: CGFloat
        let cellHeight: CGFloat
        let cellPadding: CGFloat
        let cellGap: CGFloat
        let cellCornerRadius: CGFloat
        let posterGap: CGFloat
        let isSpacious: Bool
        let maxMultiPosters: Int
        let minPosterWidth: CGFloat
        let overflowBadgeWidth: CGFloat
        let maxPosterHeight: CGFloat
        let innerWidth: CGFloat

        init(gridWidth: CGFloat, isRegularWidth: Bool) {
            let resolvedGridWidth = gridWidth > 0 ? gridWidth : (isRegularWidth ? 720 : 340)
            let computedCellWidth = max(40, (resolvedGridWidth - 6 * 4) / 7)
            let spacious = isRegularWidth || computedCellWidth >= 76
            let height: CGFloat
            if spacious {
                height = min(132, max(108, (computedCellWidth * 1.15).rounded()))
            } else {
                height = max(92, min(104, (computedCellWidth * 1.85).rounded()))
            }
            let padding: CGFloat = spacious ? 6 : 4
            let gap: CGFloat = spacious ? 5 : 3
            let topRowHeight: CGFloat = spacious ? 22 : 16
            let dotsRowHeight: CGFloat = spacious ? 6 : 5
            let availablePosterHeight = max(24, height - 2 * padding - topRowHeight - dotsRowHeight - 2 * gap)

            self.cellWidth = computedCellWidth
            self.cellHeight = height
            self.cellPadding = padding
            self.cellGap = gap
            self.cellCornerRadius = spacious ? 11 : 9
            self.posterGap = spacious ? 4 : 2.5
            self.isSpacious = spacious
            self.maxMultiPosters = spacious ? 3 : 2
            self.minPosterWidth = spacious ? 22 : 14
            self.overflowBadgeWidth = spacious ? 24 : 16
            self.maxPosterHeight = min(84, availablePosterHeight)
            self.innerWidth = max(24, computedCellWidth - 2 * padding)
        }

        private func posterSize(availableWidthEach: CGFloat) -> (width: CGFloat, height: CGFloat, cornerRadius: CGFloat) {
            let maxH = floor(maxPosterHeight)
            let width = max(minPosterWidth, floor(min(maxH * (2.0 / 3.0), availableWidthEach)))
            let height = min(maxH, max(minPosterWidth * 1.5, (width * 1.5).rounded()))
            let radius: CGFloat = height >= 48 ? 5 : 3.5
            return (width, height, radius)
        }

        func multiPosterLayout(episodeCount: Int) -> CalendarPosterLayout {
            guard episodeCount > 0 else {
                return CalendarPosterLayout(
                    shown: 0,
                    width: minPosterWidth,
                    height: minPosterWidth * 1.5,
                    cornerRadius: 3.5
                )
            }
            if episodeCount <= maxMultiPosters {
                let count = CGFloat(episodeCount)
                let availEach = (innerWidth - (count - 1) * posterGap) / count
                if availEach >= minPosterWidth {
                    let dims = posterSize(availableWidthEach: availEach)
                    return CalendarPosterLayout(
                        shown: episodeCount,
                        width: dims.width,
                        height: dims.height,
                        cornerRadius: dims.cornerRadius
                    )
                }
            }
            let upper = min(episodeCount, maxMultiPosters)
            for shown in stride(from: upper, through: 1, by: -1) {
                let shownF = CGFloat(shown)
                let availEach = (innerWidth - overflowBadgeWidth - shownF * posterGap) / shownF
                if availEach >= minPosterWidth {
                    let dims = posterSize(availableWidthEach: availEach)
                    return CalendarPosterLayout(
                        shown: shown,
                        width: dims.width,
                        height: dims.height,
                        cornerRadius: dims.cornerRadius
                    )
                }
            }
            let clampedW = max(12, floor(innerWidth - overflowBadgeWidth - posterGap))
            let clampedH = min(floor(maxPosterHeight), (clampedW * 1.5).rounded())
            return CalendarPosterLayout(
                shown: 1,
                width: clampedW,
                height: max(18, clampedH),
                cornerRadius: 3.5
            )
        }
    }

    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass

    @State private var displayedYear: Int
    @State private var displayedMonth: Int
    @State private var selectedDay: Int
    @State private var gridWidth: CGFloat = 0

    private static let weekdayLabels = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    private static let monthNames = [
        "January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December"
    ]
    private static let shortMonthNames = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun",
        "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"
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

    private var hasCalendarSeries: Bool {
        !store.calendarSeries().isEmpty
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
        let currentToday = CalendarYMD.today()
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
                        if let error = store.calendarError {
                            calendarErrorBanner(error)
                        }

                        if !hasCalendarSeries {
                            emptyCalendarState
                                .padding(.top, 40)
                        } else {
                            calendarHeader

                            monthGridCard(episodesByDay: episodesByDay, today: currentToday)

                            selectedDaySection(episodes: selectedEpisodes, today: currentToday)

                            if !upcoming.isEmpty {
                                episodeListSection(
                                    title: L10n.tr(.calendarUpcoming).uppercased(),
                                    episodes: upcoming,
                                    today: currentToday
                                )
                            }

                            if !recent.isEmpty {
                                episodeListSection(
                                    title: L10n.tr(.calendarRecentlyAired).uppercased(),
                                    episodes: recent,
                                    today: currentToday
                                )
                            }

                            legendFooter
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
                    .padding(.bottom, 20)
                }
                .refreshable {
                    await store.refreshCalendar()
                }
            }
            .navigationTitle(L10n.tr(.navCalendar))
            .toolbar {
                if hasCalendarSeries {
                    ToolbarItemGroup(placement: .topBarTrailing) {
                        Button(L10n.tr(.calendarToday), action: jumpToToday)
                            .tint(LumenfinTheme.fgPrimary)
                        Button {
                            Task { await store.refreshCalendar() }
                        } label: {
                            if store.calendarLoading {
                                ProgressView().accessibilityLabel("Syncing…")
                            } else {
                                Label(L10n.tr(.calendarRefresh), systemImage: "arrow.clockwise")
                            }
                        }
                        .tint(LumenfinTheme.fgPrimary)
                        .disabled(store.calendarLoading)
                    }
                }
            }
            .navigationDestination(for: EpisodeTarget.self) { target in
                DetailView(meta: target.meta, initialEpisodeId: target.videoId)
            }
            .task {
                if hasCalendarSeries && store.calendarLastUpdated == nil && !store.calendarLoading {
                    await store.refreshCalendar()
                }
            }
        }
    }

    private var calendarHeader: some View {
        HStack {
            Button("Previous month", systemImage: "chevron.left") { stepMonth(by: -1) }
                .lumenfinIconButton(size: .small)
            Spacer()
            Text(monthTitle)
                .font(.headline)
                .foregroundStyle(LumenfinTheme.fgPrimary)
            Spacer()
            Button("Next month", systemImage: "chevron.right") { stepMonth(by: 1) }
                .lumenfinIconButton(size: .small)
        }
    }

    private func monthGridCard(episodesByDay: [Int: [CalendarEpisode]], today: CalendarYMD) -> some View {
        let metrics = CalendarGridMetrics(
            gridWidth: gridWidth,
            isRegularWidth: horizontalSizeClass == .regular
        )

        return VStack(spacing: 6) {
            HStack(spacing: 4) {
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
                    RoundedRectangle(cornerRadius: metrics.cellCornerRadius, style: .continuous)
                        .fill(LumenfinTheme.cellEmptyBg)
                        .frame(height: metrics.cellHeight)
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
                        today: today,
                        episodes: dayEpisodes,
                        isToday: isToday,
                        isSelected: isSelected,
                        metrics: metrics
                    )
                }

                ForEach(0..<trailingBlankCount, id: \.self) { index in
                    RoundedRectangle(cornerRadius: metrics.cellCornerRadius, style: .continuous)
                        .fill(LumenfinTheme.cellEmptyBg)
                        .frame(height: metrics.cellHeight)
                        .id("trail-\(index)")
                }
            }
            .onGeometryChange(for: CGFloat.self) { proxy in
                proxy.size.width
            } action: { newWidth in
                if abs(newWidth - gridWidth) > 0.5 {
                    gridWidth = newWidth
                }
            }
        }
        .padding(10)
        .groupedCard(cornerRadius: 16)
    }

    private func dayCell(
        day: Int,
        date: CalendarYMD,
        today: CalendarYMD,
        episodes: [CalendarEpisode],
        isToday: Bool,
        isSelected: Bool,
        metrics: CalendarGridMetrics
    ) -> some View {
        let episodeWord = episodes.count == 1 ? "episode" : "episodes"

        return Button {
            withAnimation(.snappy(duration: 0.18)) {
                selectedDay = day
            }
        } label: {
            if episodes.count == 1, let episode = episodes.first {
                singleEpisodeCell(
                    day: day,
                    today: today,
                    episode: episode,
                    isToday: isToday,
                    isSelected: isSelected,
                    metrics: metrics
                )
            } else if !episodes.isEmpty {
                multiEpisodeCell(
                    day: day,
                    date: date,
                    today: today,
                    episodes: episodes,
                    isToday: isToday,
                    isSelected: isSelected,
                    metrics: metrics
                )
            } else {
                emptyDayCell(
                    day: day,
                    isToday: isToday,
                    isSelected: isSelected,
                    metrics: metrics
                )
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(monthTitle) \(day), \(episodes.count) \(episodeWord)")
    }

    private func singleEpisodeCell(
        day: Int,
        today: CalendarYMD,
        episode: CalendarEpisode,
        isToday: Bool,
        isSelected: Bool,
        metrics: CalendarGridMetrics
    ) -> some View {
        let isFuture = episode.released.isFuture(from: today)
        let shouldBlur = store.blurUnwatched && !episode.watched
        let artworkURLs = MediaMeta.deduplicatedArtworkURLs([
            episode.thumbnail,
            episode.meta.poster,
            episode.meta.background
        ])

        let dotColor: Color
        let pillFg: Color
        let pillBg: Color
        if episode.watched {
            dotColor = LumenfinTheme.action
            pillFg = LumenfinTheme.action
            pillBg = Color(hex: 0x0B1610, alpha: 0.82)
        } else if isFuture {
            dotColor = LumenfinTheme.notice
            pillFg = LumenfinTheme.notice
            pillBg = Color(hex: 0x1F1908, alpha: 0.82)
        } else {
            dotColor = LumenfinTheme.accent
            pillFg = LumenfinTheme.accent
            pillBg = Color(hex: 0x141024, alpha: 0.82)
        }

        let tilePadding: CGFloat = metrics.isSpacious ? 6 : 3.5

        return LumenfinTheme.cardBg
            .frame(maxWidth: .infinity)
            .frame(height: metrics.cellHeight)
            .overlay {
                CachedAsyncImage(
                    urls: artworkURLs,
                    maxPixelSize: metrics.isSpacious ? 360 : 240,
                    blur: shouldBlur
                ) { image in
                    image
                        .resizable()
                        .scaledToFill()
                } placeholder: {
                    LumenfinTheme.cardBg
                }
            }
            .overlay(alignment: .top) {
                LinearGradient(
                    colors: [Color.black.opacity(0.68), Color.black.opacity(0.0)],
                    startPoint: .top,
                    endPoint: .bottom
                )
                .frame(height: metrics.isSpacious ? 42 : 34)
            }
            .overlay {
                LinearGradient(
                    stops: [
                        .init(color: Color.black.opacity(0.0), location: 0.30),
                        .init(color: Color.black.opacity(0.50), location: 0.68),
                        .init(color: Color.black.opacity(0.88), location: 1.0)
                    ],
                    startPoint: .top,
                    endPoint: .bottom
                )
            }
            .overlay {
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: metrics.isSpacious ? 4 : 2) {
                        singleDayPill(day: day, isToday: isToday, isSpacious: metrics.isSpacious)
                            .fixedSize()

                        Spacer(minLength: 1)

                        ViewThatFits(in: .horizontal) {
                            singleEpisodeCodePill(
                                text: fullEpisodeCode(for: episode),
                                fg: pillFg,
                                bg: pillBg,
                                isSpacious: metrics.isSpacious
                            )
                            .fixedSize()

                            singleEpisodeCodePill(
                                text: compactEpisodeCode(for: episode),
                                fg: pillFg,
                                bg: pillBg,
                                isSpacious: metrics.isSpacious
                            )
                        }
                    }

                    Spacer(minLength: 0)

                    HStack(spacing: metrics.isSpacious ? 5 : 3) {
                        Circle()
                            .fill(dotColor)
                            .frame(
                                width: metrics.isSpacious ? 6 : 4.5,
                                height: metrics.isSpacious ? 6 : 4.5
                            )

                        Text(episode.meta.name)
                            .font(.system(size: metrics.isSpacious ? 11 : 9, weight: .bold))
                            .foregroundStyle(Color.white)
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(tilePadding)
            }
            .clipShape(RoundedRectangle(cornerRadius: metrics.cellCornerRadius, style: .continuous))
            .overlay {
                RoundedRectangle(cornerRadius: metrics.cellCornerRadius, style: .continuous)
                    .strokeBorder(
                        isSelected
                            ? LumenfinTheme.borderActive
                            : (isToday ? LumenfinTheme.accent : LumenfinTheme.borderSubtle),
                        lineWidth: isSelected ? 2 : (isToday ? 1.5 : 0.5)
                    )
            }
    }

    private func multiEpisodeCell(
        day: Int,
        date: CalendarYMD,
        today: CalendarYMD,
        episodes: [CalendarEpisode],
        isToday: Bool,
        isSelected: Bool,
        metrics: CalendarGridMetrics
    ) -> some View {
        let allWatched = episodes.allSatisfy(\.watched)
        let isFuture = date.isFuture(from: today)
        let pillBg: Color = allWatched
            ? LumenfinTheme.actionSoft
            : (isFuture ? LumenfinTheme.warningSoft : LumenfinTheme.accentSoft)
        let pillFg: Color = allWatched
            ? LumenfinTheme.action
            : (isFuture ? upcomingIndicatorColor : LumenfinTheme.accent)
        let posterLayout = metrics.multiPosterLayout(episodeCount: episodes.count)
        let shownEpisodes = Array(episodes.prefix(posterLayout.shown))
        let overflowCount = max(0, episodes.count - posterLayout.shown)

        return VStack(alignment: .leading, spacing: metrics.cellGap) {
            HStack(spacing: 2) {
                standardDayBadge(
                    day: day,
                    isToday: isToday,
                    isSelected: isSelected,
                    isSpacious: metrics.isSpacious
                )
                .fixedSize()

                Spacer(minLength: 0)

                Text("\(episodes.count)")
                    .font(.system(size: metrics.isSpacious ? 10 : 8.5, weight: .bold).monospacedDigit())
                    .foregroundStyle(pillFg)
                    .lineLimit(1)
                    .padding(.horizontal, metrics.isSpacious ? 5 : 3.5)
                    .padding(.vertical, 1.5)
                    .background(
                        Capsule(style: .continuous)
                            .fill(pillBg)
                    )
            }

            Spacer(minLength: 0)

            HStack(spacing: metrics.posterGap) {
                ForEach(shownEpisodes) { ep in
                    miniPoster(
                        for: ep.meta,
                        width: posterLayout.width,
                        height: posterLayout.height,
                        cornerRadius: posterLayout.cornerRadius,
                        isSpacious: metrics.isSpacious
                    )
                }

                if overflowCount > 0 {
                    Text("+\(overflowCount)")
                        .font(.system(size: metrics.isSpacious ? 10 : 8, weight: .bold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.accent)
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                        .padding(.horizontal, metrics.isSpacious ? 4.5 : 2.5)
                        .padding(.vertical, metrics.isSpacious ? 3 : 2)
                        .background(
                            RoundedRectangle(cornerRadius: 4, style: .continuous)
                                .fill(LumenfinTheme.accentSoft)
                        )
                }
            }
            .frame(maxWidth: .infinity, alignment: .center)

            Spacer(minLength: 0)

            HStack(spacing: metrics.isSpacious ? 4 : 2.5) {
                ForEach(Array(episodes.prefix(4).enumerated()), id: \.offset) { _, ep in
                    Circle()
                        .fill(statusDotColor(for: ep, today: today))
                        .frame(
                            width: metrics.isSpacious ? 5.5 : 4.5,
                            height: metrics.isSpacious ? 5.5 : 4.5
                        )
                }
            }
            .frame(maxWidth: .infinity, alignment: .center)
        }
        .padding(metrics.cellPadding)
        .frame(maxWidth: .infinity)
        .frame(height: metrics.cellHeight)
        .background(
            RoundedRectangle(cornerRadius: metrics.cellCornerRadius, style: .continuous)
                .fill(isSelected ? LumenfinTheme.accentSoft : LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: metrics.cellCornerRadius, style: .continuous)
                        .strokeBorder(
                            isSelected
                                ? LumenfinTheme.borderActive
                                : (isToday ? LumenfinTheme.accent : Color.clear),
                            lineWidth: isSelected ? 1.75 : 1.5
                        )
                )
        )
        .clipped()
    }

    private func emptyDayCell(
        day: Int,
        isToday: Bool,
        isSelected: Bool,
        metrics: CalendarGridMetrics
    ) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            standardDayBadge(
                day: day,
                isToday: isToday,
                isSelected: isSelected,
                isSpacious: metrics.isSpacious
            )
            Spacer(minLength: 0)
        }
        .padding(metrics.cellPadding)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .frame(height: metrics.cellHeight)
        .background(
            RoundedRectangle(cornerRadius: metrics.cellCornerRadius, style: .continuous)
                .fill(isSelected ? LumenfinTheme.accentSoft : LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: metrics.cellCornerRadius, style: .continuous)
                        .strokeBorder(
                            isSelected
                                ? LumenfinTheme.borderActive
                                : (isToday ? LumenfinTheme.accent : Color.clear),
                            lineWidth: isSelected ? 1.75 : 1.5
                        )
                )
        )
    }

    private func singleDayPill(day: Int, isToday: Bool, isSpacious: Bool) -> some View {
        let diameter: CGFloat = isSpacious ? 22 : 16
        return Text("\(day)")
            .font(.system(size: isSpacious ? 11 : 9, weight: isToday ? .bold : .semibold).monospacedDigit())
            .foregroundStyle(Color.white)
            .lineLimit(1)
            .padding(.horizontal, isToday ? (isSpacious ? 4 : 2.5) : (isSpacious ? 5.5 : 3.5))
            .frame(minWidth: diameter, minHeight: diameter)
            .background(
                Capsule(style: .continuous)
                    .fill(isToday ? LumenfinTheme.accent : Color.black.opacity(0.55))
            )
    }

    private func singleEpisodeCodePill(
        text: String,
        fg: Color,
        bg: Color,
        isSpacious: Bool
    ) -> some View {
        Text(text)
            .font(.system(size: isSpacious ? 10 : 8, weight: .bold).monospacedDigit())
            .foregroundStyle(fg)
            .lineLimit(1)
            .minimumScaleFactor(0.75)
            .allowsTightening(true)
            .padding(.horizontal, isSpacious ? 5 : 3)
            .padding(.vertical, isSpacious ? 2 : 1.5)
            .background(
                Capsule(style: .continuous)
                    .fill(bg)
            )
    }

    @ViewBuilder
    private func standardDayBadge(day: Int, isToday: Bool, isSelected: Bool, isSpacious: Bool) -> some View {
        if isToday {
            let diameter: CGFloat = isSpacious ? 22 : 16
            Text("\(day)")
                .font(.system(size: isSpacious ? 11 : 9.5, weight: .bold).monospacedDigit())
                .foregroundStyle(Color.white)
                .lineLimit(1)
                .padding(.horizontal, isSpacious ? 4 : 2.5)
                .frame(minWidth: diameter, minHeight: diameter)
                .background(
                    Capsule(style: .continuous)
                        .fill(LumenfinTheme.accent)
                )
        } else {
            Text("\(day)")
                .font(.system(size: isSpacious ? 11.5 : 10.5, weight: isSelected ? .bold : .semibold).monospacedDigit())
                .foregroundStyle(isSelected ? LumenfinTheme.fgPrimary : LumenfinTheme.fgSecondary)
                .lineLimit(1)
                .frame(minHeight: isSpacious ? 22 : 16)
        }
    }

    private func fullEpisodeCode(for episode: CalendarEpisode) -> String {
        String(format: "S%02dE%02d", episode.season, episode.episode)
    }

    private func compactEpisodeCode(for episode: CalendarEpisode) -> String {
        if episode.episode > 0 {
            return String(format: "E%02d", episode.episode)
        }
        return fullEpisodeCode(for: episode)
    }

    private func miniPoster(
        for meta: MediaMeta,
        width: CGFloat,
        height: CGFloat,
        cornerRadius: CGFloat,
        isSpacious: Bool
    ) -> some View {
        LumenfinTheme.cardBg
            .frame(width: width, height: height)
            .overlay {
                CachedAsyncImage(urls: meta.posterArtworkURLs, maxPixelSize: isSpacious ? 160 : 96) { image in
                    image
                        .resizable()
                        .scaledToFill()
                } placeholder: {
                    Color.clear
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
    }

    private var upcomingIndicatorColor: Color {
        LumenfinTheme.isLight ? LumenfinTheme.warning : LumenfinTheme.notice
    }

    private func statusDotColor(for ep: CalendarEpisode, today: CalendarYMD) -> Color {
        if ep.watched {
            return LumenfinTheme.action
        }
        if ep.released.isFuture(from: today) {
            return upcomingIndicatorColor
        }
        return LumenfinTheme.accent
    }

    private func selectedDaySection(episodes: [CalendarEpisode], today: CalendarYMD) -> some View {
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
                .groupedCard(cornerRadius: 14)
            } else {
                LazyVStack(spacing: 10) {
                    ForEach(episodes) { ep in
                        episodeRowLink(ep, today: today)
                    }
                }
            }
        }
    }

    private func episodeListSection(title: String, episodes: [CalendarEpisode], today: CalendarYMD) -> some View {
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

            LazyVStack(spacing: 10) {
                ForEach(episodes) { ep in
                    episodeRowLink(ep, today: today)
                }
            }
        }
    }

    private func episodeRowLink(_ ep: CalendarEpisode, today: CalendarYMD) -> some View {
        NavigationLink(value: EpisodeTarget(meta: ep.meta, videoId: ep.videoId)) {
            CalendarEpisodeRow(
                episode: ep,
                today: today,
                blurUnwatched: store.blurUnwatched
            )
        }
        .buttonStyle(.plain)
    }

    private var legendFooter: some View {
        HStack(spacing: 16) {
            legendItem(color: LumenfinTheme.action, label: L10n.tr(.calendarWatched))
            legendItem(color: LumenfinTheme.accent, label: L10n.tr(.calendarUnwatched))
            legendItem(color: upcomingIndicatorColor, label: L10n.tr(.calendarUpcoming))
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .groupedCard(cornerRadius: 12)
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

            Button(L10n.tr(.downloadsRetry)) {
                Task {
                    await store.refreshCalendar()
                }
            }
            .lumenfinButton(.secondary, size: .small)
        }
        .padding(14)
        .groupedCard(cornerRadius: 14)
    }

    private var emptyCalendarState: some View {
        ContentUnavailableView {
            Label("No Followed or Active Series", systemImage: "calendar")
        } description: {
            Text("Follow TV series or start watching one in Continue Watching to populate your release calendar.")
        } actions: {
            VStack(spacing: 10) {
                Button {
                    router.openDiscover(kind: "series")
                } label: {
                    Text("Discover Series")
                        .frame(maxWidth: .infinity)
                }
                .lumenfinButton(.primary)

                Button {
                    router.openWatchlist(.following)
                } label: {
                    Text("Open Watchlist")
                        .frame(maxWidth: .infinity)
                }
                .lumenfinButton(.secondary)
            }
            .frame(maxWidth: 240)
            .padding(.top, 4)
        }
    }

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
        let monthName = (1...12).contains(ymd.month) ? Self.shortMonthNames[ymd.month - 1] : "\(ymd.month)"
        return "\(monthName) \(ymd.day)"
    }

    private static let utcGregorian: Calendar = {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = TimeZone(secondsFromGMT: 0) ?? .gmt
        return cal
    }()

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
                    .foregroundStyle(Color.white)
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
                            text: L10n.tr(.calendarWatched),
                            fg: LumenfinTheme.action,
                            bg: LumenfinTheme.actionSoft,
                            border: LumenfinTheme.actionBorder
                        )
                    } else if isUpcoming {
                        statusPill(
                            text: L10n.tr(.calendarUpcoming),
                            fg: LumenfinTheme.isLight ? LumenfinTheme.warning : LumenfinTheme.notice,
                            bg: LumenfinTheme.isLight ? LumenfinTheme.warningSoft : LumenfinTheme.notice.opacity(0.16),
                            border: LumenfinTheme.isLight ? LumenfinTheme.warningBorder : LumenfinTheme.notice.opacity(0.40)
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
        .groupedCard(cornerRadius: 14)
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
        CachedAsyncImage(urls: episode.artworkURLs, maxPixelSize: 320, blur: shouldBlur) { image in
            image
                .resizable()
                .scaledToFill()
        } placeholder: {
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
