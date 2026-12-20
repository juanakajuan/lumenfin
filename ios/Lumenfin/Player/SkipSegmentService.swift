import Foundation

// MARK: - Skip Segment Models

public enum SkipSegmentKind: String, Codable, Hashable, Sendable, CaseIterable {
    case recap
    case intro

    public var buttonTitle: String {
        switch self {
        case .recap: return "Skip Recap"
        case .intro: return "Skip Intro"
        }
    }

    public var shortLabel: String {
        switch self {
        case .recap: return "Recap"
        case .intro: return "Intro"
        }
    }
}

public enum SkipSegmentSource: Int, Codable, Hashable, Sendable, Comparable {
    case chapter = 0
    case introDB = 1
    case theIntroDB = 2
    case aniSkip = 3

    public static func < (lhs: SkipSegmentSource, rhs: SkipSegmentSource) -> Bool {
        lhs.rawValue < rhs.rawValue
    }
}

public struct SkipSegment: Identifiable, Hashable, Sendable {
    public let kind: SkipSegmentKind
    public let startTime: Double
    public let endTime: Double
    public let source: SkipSegmentSource

    public var id: String {
        "\(kind.rawValue)-\(Int((startTime * 10).rounded()))-\(Int((endTime * 10).rounded()))"
    }

    public var duration: Double {
        max(0, endTime - startTime)
    }

    public init(
        kind: SkipSegmentKind,
        startTime: Double,
        endTime: Double,
        source: SkipSegmentSource
    ) {
        self.kind = kind
        self.startTime = startTime
        self.endTime = endTime
        self.source = source
    }

    /// Returns `true` when playback `time` falls inside this segment and there is
    /// still enough time left before `endTime` for skipping to feel meaningful.
    public func contains(_ time: Double, edgeMargin: Double = 0.35) -> Bool {
        guard time.isFinite, startTime.isFinite, endTime.isFinite, endTime > startTime else {
            return false
        }
        let upperBound = max(startTime, endTime - edgeMargin)
        return time >= startTime && time < upperBound
    }
}

public struct MediaChapter: Hashable, Sendable {
    public let start: Double
    public let end: Double
    public let title: String

    public init(start: Double, end: Double, title: String) {
        self.start = start
        self.end = end
        self.title = title
    }
}

public struct SkipLookupQuery: Hashable, Sendable {
    public let imdbId: String?
    public let tmdbId: Int?
    public let kitsuId: Int?
    public let malId: Int?
    public let anilistId: Int?
    public let season: Int?
    public let episode: Int?
    public let isMovie: Bool

    public var hasRemoteLookupKey: Bool {
        if isMovie { return false }
        guard let episode, episode > 0 else { return false }
        if imdbId != nil, let season, season > 0 { return true }
        if tmdbId != nil, let season, season > 0 { return true }
        if malId != nil || kitsuId != nil || anilistId != nil { return true }
        return false
    }

    public var cacheKey: String {
        [
            imdbId.map { "imdb:\($0)" },
            tmdbId.map { "tmdb:\($0)" },
            kitsuId.map { "kitsu:\($0)" },
            malId.map { "mal:\($0)" },
            anilistId.map { "anilist:\($0)" },
            season.map { "s\($0)" },
            episode.map { "e\($0)" },
            isMovie ? "movie" : "tv",
        ]
        .compactMap { $0 }
        .joined(separator: "|")
    }

    public init(
        imdbId: String? = nil,
        tmdbId: Int? = nil,
        kitsuId: Int? = nil,
        malId: Int? = nil,
        anilistId: Int? = nil,
        season: Int? = nil,
        episode: Int? = nil,
        isMovie: Bool = false
    ) {
        self.imdbId = imdbId
        self.tmdbId = tmdbId
        self.kitsuId = kitsuId
        self.malId = malId
        self.anilistId = anilistId
        self.season = season
        self.episode = episode
        self.isMovie = isMovie
    }

    /// Parses Stremio-style media & episode identifiers such as:
    /// - `tt0903747` + `tt0903747:2:1`
    /// - `tmdb:1396` + `tmdb:1396:2:1`
    /// - `kitsu:7442` + `kitsu:7442:1`
    /// - `mal:16498` + `mal:16498:1`
    /// - `anilist:16498` + `anilist:16498:1`
    public static func parse(
        metaId: String,
        metaKind: String,
        videoId: String?,
        season: Int?,
        episode: Int?
    ) -> SkipLookupQuery {
        var resolvedImdb: String?
        var resolvedTmdb: Int?
        var resolvedKitsu: Int?
        var resolvedMal: Int?
        var resolvedAnilist: Int?
        var resolvedSeason = season.flatMap { $0 > 0 ? $0 : nil }
        var resolvedEpisode = episode.flatMap { $0 > 0 ? $0 : nil }

        let candidates = [videoId, metaId].compactMap { raw -> String? in
            let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return trimmed.isEmpty ? nil : trimmed
        }

        for candidate in candidates {
            let parts = candidate.split(separator: ":").map(String.init)
            guard let first = parts.first else { continue }
            let lowerFirst = first.lowercased()

            if Self.isValidImdbId(lowerFirst) {
                if resolvedImdb == nil {
                    resolvedImdb = lowerFirst
                }
                if parts.count >= 3 {
                    if resolvedSeason == nil, let s = Int(parts[1]), s > 0 { resolvedSeason = s }
                    if resolvedEpisode == nil, let e = Int(parts[2]), e > 0 { resolvedEpisode = e }
                } else if parts.count == 2 {
                    if resolvedEpisode == nil, let e = Int(parts[1]), e > 0 { resolvedEpisode = e }
                }
            } else if lowerFirst == "tmdb", parts.count >= 2, let id = Int(parts[1]), id > 0 {
                if resolvedTmdb == nil { resolvedTmdb = id }
                if parts.count >= 4 {
                    if resolvedSeason == nil, let s = Int(parts[2]), s > 0 { resolvedSeason = s }
                    if resolvedEpisode == nil, let e = Int(parts[3]), e > 0 { resolvedEpisode = e }
                } else if parts.count == 3 {
                    if resolvedEpisode == nil, let e = Int(parts[2]), e > 0 { resolvedEpisode = e }
                }
            } else if lowerFirst == "kitsu", parts.count >= 2, let id = Int(parts[1]), id > 0 {
                if resolvedKitsu == nil { resolvedKitsu = id }
                if parts.count >= 3, resolvedEpisode == nil, let e = Int(parts[2]), e > 0 {
                    resolvedEpisode = e
                }
            } else if (lowerFirst == "mal" || lowerFirst == "myanimelist"),
                      parts.count >= 2,
                      let id = Int(parts[1]),
                      id > 0 {
                if resolvedMal == nil { resolvedMal = id }
                if parts.count >= 3, resolvedEpisode == nil, let e = Int(parts[2]), e > 0 {
                    resolvedEpisode = e
                }
            } else if lowerFirst == "anilist", parts.count >= 2, let id = Int(parts[1]), id > 0 {
                if resolvedAnilist == nil { resolvedAnilist = id }
                if parts.count >= 3, resolvedEpisode == nil, let e = Int(parts[2]), e > 0 {
                    resolvedEpisode = e
                }
            }
        }

        let isMovie = metaKind.lowercased() == "movie" && resolvedSeason == nil && resolvedEpisode == nil

        return SkipLookupQuery(
            imdbId: resolvedImdb,
            tmdbId: resolvedTmdb,
            kitsuId: resolvedKitsu,
            malId: resolvedMal,
            anilistId: resolvedAnilist,
            season: resolvedSeason,
            episode: resolvedEpisode,
            isMovie: isMovie
        )
    }

    public static func isValidImdbId(_ raw: String) -> Bool {
        guard raw.hasPrefix("tt") else { return false }
        let digits = raw.dropFirst(2)
        return digits.count >= 5 && digits.count <= 10 && digits.allSatisfy(\.isASCII) && digits.allSatisfy(\.isNumber)
    }
}

// MARK: - Pure Parsing, Classification & Merging

public enum SkipSegmentResolver {
    public static let minSegmentDuration: Double = 2.0
    public static let maxSegmentDuration: Double = 420.0

    /// Extracts `.recap` and `.intro` segments from embedded container chapters (MKV/MP4).
    public static func segments(
        from chapters: [MediaChapter],
        duration: Double
    ) -> [SkipSegment] {
        guard !chapters.isEmpty else { return [] }

        let sorted = chapters
            .filter { $0.start.isFinite && $0.start >= 0 }
            .sorted { $0.start < $1.start }

        var results: [SkipSegment] = []

        for (index, chapter) in sorted.enumerated() {
            let inferredEnd: Double
            if chapter.end.isFinite && chapter.end > chapter.start {
                inferredEnd = chapter.end
            } else if index + 1 < sorted.count {
                inferredEnd = sorted[index + 1].start
            } else if duration.isFinite && duration > chapter.start {
                inferredEnd = duration
            } else {
                continue
            }

            guard let kind = classifyChapterTitle(chapter.title, startTime: chapter.start) else {
                continue
            }

            guard let validated = sanitize(
                SkipSegment(kind: kind, startTime: chapter.start, endTime: inferredEnd, source: .chapter),
                duration: duration,
                enforcePositionHeuristics: true
            ) else {
                continue
            }

            if !results.contains(where: { $0.kind == validated.kind }) {
                results.append(validated)
            }
        }

        return results.sorted { $0.startTime < $1.startTime }
    }

    public static func classifyChapterTitle(_ rawTitle: String, startTime: Double) -> SkipSegmentKind? {
        let normalized = normalizeChapterTitle(rawTitle)
        guard !normalized.isEmpty else { return nil }

        // Reject ending/outro/preview/scene titles so they are never misclassified.
        let blockedSubstrings = [
            "outro",
            "ending",
            "end credits",
            "closing",
            "post credits",
            "after credits",
            "next episode",
            "preview",
            "teaser",
            "trailer",
            "epilogue",
            "opening scene",
            "opening act",
            "intro scene",
            "no recap",
            "no intro",
        ]
        if blockedSubstrings.contains(where: { normalized.contains($0) }) {
            return nil
        }

        let recapExact: Set<String> = [
            "recap",
            "episode recap",
            "season recap",
            "series recap",
            "previously",
            "previously on",
            "last time",
            "the story so far",
            "story so far",
        ]
        if recapExact.contains(normalized)
            || normalized.hasPrefix("previously on ")
            || normalized.hasPrefix("last time on ")
            || normalized.hasPrefix("recap ")
            || normalized.hasSuffix(" recap") {
            return .recap
        }
        if normalized == "summary" && startTime < 180 {
            return .recap
        }

        let introExact: Set<String> = [
            "intro",
            "introduction",
            "opening",
            "opening theme",
            "opening credits",
            "opening sequence",
            "opening title",
            "opening titles",
            "op",
            "op1",
            "op2",
            "op 1",
            "op 2",
            "op theme",
            "title sequence",
            "main title",
            "main titles",
            "theme song",
            "theme",
            "title card",
        ]
        if introExact.contains(normalized)
            || normalized.hasPrefix("intro ")
            || normalized.hasPrefix("opening theme")
            || normalized.hasPrefix("opening credits")
            || normalized.hasPrefix("opening sequence")
            || normalized.hasPrefix("opening title")
            || normalized.hasPrefix("op ")
            || normalized.hasSuffix(" intro")
            || normalized.hasSuffix(" opening") {
            return .intro
        }

        return nil
    }

    private static func normalizeChapterTitle(_ raw: String) -> String {
        var s = raw
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .replacingOccurrences(of: "_", with: " ")
            .replacingOccurrences(of: "-", with: " ")
            .replacingOccurrences(of: ":", with: " ")
            .replacingOccurrences(of: "/", with: " ")

        // Strip surrounding brackets or parentheses like "[OP]" or "(Intro)"
        let trimChars = CharacterSet(charactersIn: "[](){}•·.")
        s = s.trimmingCharacters(in: trimChars).trimmingCharacters(in: .whitespacesAndNewlines)

        // Strip leading chapter numbering like "01. ", "2 ", "chapter 1 ", "ch 02 "
        var tokens = s.split(whereSeparator: \.isWhitespace).map(String.init)
        if tokens.count >= 2 {
            let first = tokens[0].trimmingCharacters(in: CharacterSet(charactersIn: "."))
            if first == "chapter" || first == "ch" || first == "part" {
                tokens.removeFirst()
                if tokens.count >= 2, tokens[0].trimmingCharacters(in: CharacterSet(charactersIn: ".")).allSatisfy(\.isNumber) {
                    tokens.removeFirst()
                }
            } else if first.allSatisfy(\.isNumber) {
                tokens.removeFirst()
            }
        }

        return tokens.joined(separator: " ")
    }

    /// Merges embedded chapter segments and remote database segments.
    /// Higher-priority sources win per segment kind (`.chapter` > `.introDB` > `.theIntroDB` > `.aniSkip`).
    public static func merge(
        chapterSegments: [SkipSegment],
        remoteSegments: [SkipSegment],
        duration: Double
    ) -> [SkipSegment] {
        var bestByKind: [SkipSegmentKind: SkipSegment] = [:]

        for candidate in chapterSegments + remoteSegments {
            guard let clean = sanitize(
                candidate,
                duration: duration,
                enforcePositionHeuristics: candidate.source == .chapter
            ) else {
                continue
            }

            if let existing = bestByKind[clean.kind] {
                if clean.source < existing.source {
                    bestByKind[clean.kind] = clean
                }
            } else {
                bestByKind[clean.kind] = clean
            }
        }

        return bestByKind.values.sorted { lhs, rhs in
            if lhs.startTime != rhs.startTime {
                return lhs.startTime < rhs.startTime
            }
            return lhs.kind == .recap && rhs.kind != .recap
        }
    }

    public static func activeSegment(
        in segments: [SkipSegment],
        at time: Double,
        edgeMargin: Double = 0.35
    ) -> SkipSegment? {
        segments.first { $0.contains(time, edgeMargin: edgeMargin) }
    }

    public static func sanitize(
        _ segment: SkipSegment,
        duration: Double,
        enforcePositionHeuristics: Bool
    ) -> SkipSegment? {
        guard segment.startTime.isFinite, segment.endTime.isFinite else { return nil }
        let start = max(0, segment.startTime)
        var end = segment.endTime
        if duration.isFinite && duration > 0 {
            end = min(end, duration)
        }

        let length = end - start
        guard length >= minSegmentDuration, length <= maxSegmentDuration else {
            return nil
        }

        if enforcePositionHeuristics && duration.isFinite && duration > 60 {
            if length > duration * 0.45 {
                return nil
            }
            if start > max(duration * 0.65, 900) {
                return nil
            }
        }

        return SkipSegment(
            kind: segment.kind,
            startTime: start,
            endTime: end,
            source: segment.source
        )
    }

    // MARK: - API Response Decoders

    /// Parses `https://api.introdb.app/segments` JSON payloads.
    public static func parseIntroDB(data: Data) -> [SkipSegment] {
        struct IntroDBSpan: Decodable {
            let startSec: Double?
            let endSec: Double?
            let startMs: Double?
            let endMs: Double?

            enum CodingKeys: String, CodingKey {
                case startSec = "start_sec"
                case endSec = "end_sec"
                case startMs = "start_ms"
                case endMs = "end_ms"
            }

            var resolvedBounds: (Double, Double)? {
                let start = startSec ?? startMs.map { $0 / 1000.0 }
                let end = endSec ?? endMs.map { $0 / 1000.0 }
                guard let start, let end, start.isFinite, end.isFinite, end > start else {
                    return nil
                }
                return (max(0, start), end)
            }
        }

        struct IntroDBResponse: Decodable {
            let intro: IntroDBSpan?
            let recap: IntroDBSpan?
        }

        guard let decoded = try? JSONDecoder().decode(IntroDBResponse.self, from: data) else {
            return []
        }

        var segments: [SkipSegment] = []
        if let (start, end) = decoded.recap?.resolvedBounds {
            segments.append(SkipSegment(kind: .recap, startTime: start, endTime: end, source: .introDB))
        }
        if let (start, end) = decoded.intro?.resolvedBounds {
            segments.append(SkipSegment(kind: .intro, startTime: start, endTime: end, source: .introDB))
        }
        return segments
    }

    /// Parses `https://api.theintrodb.org/v2/media` JSON payloads.
    public static func parseTheIntroDB(data: Data) -> [SkipSegment] {
        struct Span: Decodable {
            let startMs: Double?
            let endMs: Double?

            enum CodingKeys: String, CodingKey {
                case startMs = "start_ms"
                case endMs = "end_ms"
            }

            var resolvedBounds: (Double, Double)? {
                guard let endMs, endMs.isFinite else { return nil }
                let start = max(0, (startMs ?? 0) / 1000.0)
                let end = endMs / 1000.0
                guard start.isFinite, end.isFinite, end > start else { return nil }
                return (start, end)
            }
        }

        struct Response: Decodable {
            let intro: [Span]?
            let recap: [Span]?
        }

        guard let decoded = try? JSONDecoder().decode(Response.self, from: data) else {
            return []
        }

        var segments: [SkipSegment] = []
        if let firstRecap = decoded.recap?.compactMap(\.resolvedBounds).first {
            segments.append(SkipSegment(kind: .recap, startTime: firstRecap.0, endTime: firstRecap.1, source: .theIntroDB))
        }
        if let firstIntro = decoded.intro?.compactMap(\.resolvedBounds).first {
            segments.append(SkipSegment(kind: .intro, startTime: firstIntro.0, endTime: firstIntro.1, source: .theIntroDB))
        }
        return segments
    }

    /// Parses `https://api.aniskip.com/v2/skip-times/{malId}/{episode}` JSON payloads.
    public static func parseAniSkip(data: Data) -> [SkipSegment] {
        struct Interval: Decodable {
            let startTime: Double
            let endTime: Double
        }

        struct Item: Decodable {
            let interval: Interval
            let skipType: String
        }

        struct Response: Decodable {
            let found: Bool?
            let results: [Item]?
        }

        guard let decoded = try? JSONDecoder().decode(Response.self, from: data),
              decoded.found != false,
              let results = decoded.results else {
            return []
        }

        var segments: [SkipSegment] = []
        for item in results {
            let start = max(0, item.interval.startTime)
            let end = item.interval.endTime
            guard start.isFinite, end.isFinite, end > start else { continue }

            switch item.skipType.lowercased() {
            case "recap":
                if !segments.contains(where: { $0.kind == .recap }) {
                    segments.append(SkipSegment(kind: .recap, startTime: start, endTime: end, source: .aniSkip))
                }
            case "op", "mixed-op":
                if !segments.contains(where: { $0.kind == .intro }) {
                    segments.append(SkipSegment(kind: .intro, startTime: start, endTime: end, source: .aniSkip))
                }
            default:
                continue
            }
        }
        return segments
    }
}

// MARK: - Multi-Source Remote Skip Segment Service

public actor SkipSegmentService {
    public static let shared = SkipSegmentService()

    private static let introDBBase = "https://api.introdb.app"
    private static let theIntroDBBase = "https://api.theintrodb.org"
    private static let aniSkipBase = "https://api.aniskip.com"
    private static let armBase = "https://arm.haglund.dev"

    private let session: URLSession
    private var cache: [String: [SkipSegment]] = [:]

    public init(session: URLSession? = nil) {
        if let session {
            self.session = session
        } else {
            let config = URLSessionConfiguration.default
            config.timeoutIntervalForRequest = 6
            config.timeoutIntervalForResource = 10
            config.httpAdditionalHeaders = [
                "User-Agent": "Lumenfin-iOS/1.0",
                "Accept": "application/json",
            ]
            self.session = URLSession(configuration: config)
        }
    }

    public func fetchSegments(
        for query: SkipLookupQuery,
        episodeLength: Double = 0
    ) async -> [SkipSegment] {
        guard query.hasRemoteLookupKey else { return [] }

        let key = query.cacheKey
        if let cached = cache[key] {
            return cached
        }

        var collected: [SkipSegment] = []

        if let imdbId = query.imdbId,
           let season = query.season, season > 0,
           let episode = query.episode, episode > 0 {
            async let introDB = fetchIntroDB(imdbId: imdbId, season: season, episode: episode)
            async let theIntroDB = fetchTheIntroDB(imdbId: imdbId, tmdbId: query.tmdbId, season: season, episode: episode)
            let (idbResults, tidbResults) = await (introDB, theIntroDB)
            collected.append(contentsOf: idbResults)
            collected.append(contentsOf: tidbResults)

            // Fallback to AniSkip via ARM ID mapping if neither IntroDB nor TheIntroDB had an intro.
            if !collected.contains(where: { $0.kind == .intro }) {
                if let malId = await resolveMalIdFromImdb(imdbId: imdbId, season: season) {
                    let aniResults = await fetchAniSkip(
                        malId: malId,
                        episode: episode,
                        episodeLength: episodeLength
                    )
                    collected.append(contentsOf: aniResults)
                }
            }
        } else if let tmdbId = query.tmdbId,
                  let season = query.season, season > 0,
                  let episode = query.episode, episode > 0 {
            let tidbResults = await fetchTheIntroDB(
                imdbId: nil,
                tmdbId: tmdbId,
                season: season,
                episode: episode
            )
            collected.append(contentsOf: tidbResults)
        } else if let malId = query.malId,
                  let episode = query.episode, episode > 0 {
            let aniResults = await fetchAniSkip(
                malId: malId,
                episode: episode,
                episodeLength: episodeLength
            )
            collected.append(contentsOf: aniResults)
        } else if let episode = query.episode, episode > 0,
                  let (source, sourceId) = animeSourcePair(for: query) {
            if let mapping = await resolveArmSingle(source: source, id: sourceId) {
                async let aniTask: [SkipSegment] = {
                    guard let malId = mapping.myanimelist else { return [] }
                    return await self.fetchAniSkip(
                        malId: malId,
                        episode: episode,
                        episodeLength: episodeLength
                    )
                }()
                async let introDBTask: [SkipSegment] = {
                    guard let imdb = mapping.imdb, SkipLookupQuery.isValidImdbId(imdb) else { return [] }
                    let resolvedSeason = mapping.thetvdbSeason ?? mapping.themoviedbSeason ?? 1
                    guard resolvedSeason > 0 else { return [] }
                    return await self.fetchIntroDB(imdbId: imdb, season: resolvedSeason, episode: episode)
                }()
                let (aniResults, idbResults) = await (aniTask, introDBTask)
                collected.append(contentsOf: idbResults)
                collected.append(contentsOf: aniResults)
            }
        }

        let merged = SkipSegmentResolver.merge(
            chapterSegments: [],
            remoteSegments: collected,
            duration: episodeLength
        )

        if !Task.isCancelled {
            cache[key] = merged
        }
        return merged
    }

    private func animeSourcePair(for query: SkipLookupQuery) -> (String, Int)? {
        if let kitsuId = query.kitsuId { return ("kitsu", kitsuId) }
        if let anilistId = query.anilistId { return ("anilist", anilistId) }
        return nil
    }

    // MARK: - Provider Requests

    private func fetchIntroDB(imdbId: String, season: Int, episode: Int) async -> [SkipSegment] {
        var components = URLComponents(string: "\(Self.introDBBase)/segments")
        components?.queryItems = [
            URLQueryItem(name: "imdb_id", value: imdbId),
            URLQueryItem(name: "season", value: String(season)),
            URLQueryItem(name: "episode", value: String(episode)),
        ]
        guard let url = components?.url, let data = await fetchData(from: url) else {
            return []
        }
        return SkipSegmentResolver.parseIntroDB(data: data)
    }

    private func fetchTheIntroDB(
        imdbId: String?,
        tmdbId: Int?,
        season: Int,
        episode: Int
    ) async -> [SkipSegment] {
        var components = URLComponents(string: "\(Self.theIntroDBBase)/v2/media")
        var items: [URLQueryItem] = []
        if let imdbId {
            items.append(URLQueryItem(name: "imdb_id", value: imdbId))
        } else if let tmdbId {
            items.append(URLQueryItem(name: "tmdb_id", value: String(tmdbId)))
        } else {
            return []
        }
        items.append(URLQueryItem(name: "season", value: String(season)))
        items.append(URLQueryItem(name: "episode", value: String(episode)))
        components?.queryItems = items

        guard let url = components?.url, let data = await fetchData(from: url) else {
            return []
        }
        return SkipSegmentResolver.parseTheIntroDB(data: data)
    }

    private func fetchAniSkip(
        malId: Int,
        episode: Int,
        episodeLength: Double
    ) async -> [SkipSegment] {
        let len = episodeLength.isFinite && episodeLength > 1 ? Int(episodeLength.rounded()) : 0
        var components = URLComponents(string: "\(Self.aniSkipBase)/v2/skip-times/\(malId)/\(episode)")
        components?.queryItems = [
            URLQueryItem(name: "types", value: "op"),
            URLQueryItem(name: "types", value: "mixed-op"),
            URLQueryItem(name: "types", value: "recap"),
            URLQueryItem(name: "episodeLength", value: String(len)),
        ]
        guard let url = components?.url, let data = await fetchData(from: url) else {
            return []
        }
        return SkipSegmentResolver.parseAniSkip(data: data)
    }

    private struct ArmEntry: Decodable {
        let imdb: String?
        let myanimelist: Int?
        let media: String?
        let thetvdbSeason: Int?
        let themoviedbSeason: Int?

        enum CodingKeys: String, CodingKey {
            case imdb
            case myanimelist
            case media
            case thetvdbSeason = "thetvdb-season"
            case themoviedbSeason = "themoviedb-season"
        }
    }

    private func resolveArmSingle(source: String, id: Int) async -> ArmEntry? {
        var components = URLComponents(string: "\(Self.armBase)/api/v2/ids")
        components?.queryItems = [
            URLQueryItem(name: "source", value: source),
            URLQueryItem(name: "id", value: String(id)),
        ]
        guard let url = components?.url, let data = await fetchData(from: url) else {
            return nil
        }
        return try? JSONDecoder().decode(ArmEntry.self, from: data)
    }

    private func resolveMalIdFromImdb(imdbId: String, season: Int) async -> Int? {
        var components = URLComponents(string: "\(Self.armBase)/api/v2/imdb")
        components?.queryItems = [URLQueryItem(name: "id", value: imdbId)]
        guard let url = components?.url, let data = await fetchData(from: url) else {
            return nil
        }
        guard let entries = try? JSONDecoder().decode([ArmEntry].self, from: data) else {
            return nil
        }
        let tvEntries = entries.filter { ($0.media ?? "").uppercased() == "TV" && $0.myanimelist != nil }
        if let exact = tvEntries.first(where: { $0.thetvdbSeason == season || $0.themoviedbSeason == season }) {
            return exact.myanimelist
        }
        if season == 1 {
            return tvEntries.first?.myanimelist
        }
        return nil
    }

    private func fetchData(from url: URL) async -> Data? {
        do {
            let (data, response) = try await session.data(from: url)
            guard let http = response as? HTTPURLResponse,
                  (200..<300).contains(http.statusCode),
                  !data.isEmpty else {
                return nil
            }
            return data
        } catch {
            return nil
        }
    }
}
