import Foundation

public struct EpisodeKey: Hashable, Codable, Sendable {
    public let season: Int
    public let episode: Int

    public init(season: Int, episode: Int) {
        self.season = season
        self.episode = episode
    }
}

public struct DetailsEnrichment: Equatable, Sendable {
    public var seasonPosters: [Int: URL]
    public var cast: [CastMember]
    public var episodeRatings: [EpisodeKey: String]
    public var episodeRuntimes: [EpisodeKey: String]
    public var status: String?
    public var certification: String?
    public var country: String?
    public var language: String?

    public static let empty = DetailsEnrichment()

    public var isEmpty: Bool {
        seasonPosters.isEmpty
            && cast.isEmpty
            && episodeRatings.isEmpty
            && episodeRuntimes.isEmpty
            && status == nil
            && certification == nil
            && country == nil
            && language == nil
    }

    public init(
        seasonPosters: [Int: URL] = [:],
        cast: [CastMember] = [],
        episodeRatings: [EpisodeKey: String] = [:],
        episodeRuntimes: [EpisodeKey: String] = [:],
        status: String? = nil,
        certification: String? = nil,
        country: String? = nil,
        language: String? = nil
    ) {
        self.seasonPosters = seasonPosters
        self.cast = cast
        self.episodeRatings = episodeRatings
        self.episodeRuntimes = episodeRuntimes
        self.status = status
        self.certification = certification
        self.country = country
        self.language = language
    }

    public mutating func merge(_ incoming: DetailsEnrichment) {
        for (season, poster) in incoming.seasonPosters where seasonPosters[season] == nil {
            seasonPosters[season] = poster
        }
        for member in incoming.cast {
            let trimmedName = member.name.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmedName.isEmpty else { continue }
            if let existingIndex = cast.firstIndex(where: {
                $0.name.caseInsensitiveCompare(trimmedName) == .orderedSame
            }) {
                let existing = cast[existingIndex]
                cast[existingIndex] = CastMember(
                    name: existing.name,
                    character: Self.nonEmptyText(existing.character) ?? Self.nonEmptyText(member.character),
                    photo: existing.photo ?? member.photo
                )
            } else {
                cast.append(
                    CastMember(
                        name: trimmedName,
                        character: Self.nonEmptyText(member.character),
                        photo: member.photo
                    )
                )
            }
        }
        for (key, rating) in incoming.episodeRatings where episodeRatings[key] == nil {
            episodeRatings[key] = rating
        }
        for (key, runtime) in incoming.episodeRuntimes where episodeRuntimes[key] == nil {
            episodeRuntimes[key] = runtime
        }
        if status == nil {
            status = incoming.status
        }
        if certification == nil {
            certification = incoming.certification
        }
        if country == nil {
            country = incoming.country
        }
        if language == nil {
            language = incoming.language
        }
    }

    public func resolvedCertification(for meta: MediaMeta) -> String? {
        Self.nonEmptyText(meta.certification) ?? Self.nonEmptyText(certification)
    }

    public func merged(with incoming: DetailsEnrichment) -> DetailsEnrichment {
        var copy = self
        copy.merge(incoming)
        return copy
    }

    public func mergedCast(for meta: MediaMeta) -> [CastMember] {
        var result: [CastMember] = []
        var indexByKey: [String: Int] = [:]

        func upsert(_ member: CastMember) {
            let trimmedName = member.name.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmedName.isEmpty else { return }
            let key = trimmedName.lowercased()
            if let existingIndex = indexByKey[key] {
                let existing = result[existingIndex]
                result[existingIndex] = CastMember(
                    name: existing.name,
                    character: Self.nonEmptyText(existing.character) ?? Self.nonEmptyText(member.character),
                    photo: existing.photo ?? member.photo
                )
            } else {
                indexByKey[key] = result.count
                result.append(
                    CastMember(
                        name: trimmedName,
                        character: Self.nonEmptyText(member.character),
                        photo: member.photo
                    )
                )
            }
        }

        for member in meta.resolvedCastMembers {
            upsert(member)
        }
        for member in cast {
            upsert(member)
        }
        return result
    }

    private static func nonEmptyText(_ raw: String?) -> String? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty
        else {
            return nil
        }
        return trimmed
    }
}

public struct CertificationQuery: Equatable, Sendable {
    public let title: String
    public let isSeries: Bool
    public let imdbId: String?
    public let releaseYear: Int?

    public init(
        title: String,
        isSeries: Bool,
        imdbId: String? = nil,
        releaseYear: Int? = nil
    ) {
        self.title = title
        self.isSeries = isSeries
        self.imdbId = imdbId
        self.releaseYear = releaseYear
    }

    public static func from(meta: MediaMeta) -> CertificationQuery? {
        let trimmedTitle = meta.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedTitle.isEmpty else {
            return nil
        }
        return CertificationQuery(
            title: trimmedTitle,
            isSeries: meta.kind == "series" || !meta.videos.isEmpty,
            imdbId: DetailsEnrichmentService.resolveImdbId(for: meta),
            releaseYear: DetailsEnrichmentService.parseReleaseYear(meta.year)
        )
    }
}

public enum CertificationMatch: Equatable, Sendable {
    case matched(String?)
    case noMatch
}

public actor DetailsEnrichmentService {
    public static let shared = DetailsEnrichmentService()

    public static let defaultImdbSuggestionBaseURL = URL(string: "https://v3.sg.media-imdb.com/suggestion")!
    public static let defaultTVMazeBaseURL = URL(string: "https://api.tvmaze.com")!
    public static let defaultJustWatchGraphQLURL = URL(string: "https://apis.justwatch.com/graphql")!
    public static let maxCastPhotoLookups = 16
    public static let maxCastPhotoConcurrency = 4
    public static let maxCastPhotoCacheEntries = 1024
    public static let maxCertificationCacheEntries = 512

    private static let maxShowCacheEntries = 256
    private static let castPhotoResponseLimit = 1024 * 1024
    private static let certificationResponseLimit = 512 * 1024
    private static let tvmazeLookupResponseLimit = 2 * 1024 * 1024
    private static let tvmazeShowResponseLimit = 8 * 1024 * 1024

    private static let justWatchCertificationQuery = """
    query GetCertification($country: Country!, $language: Language!, $first: Int!, $filter: TitleFilter) {
      popularTitles(country: $country, first: $first, filter: $filter) {
        edges {
          node {
            objectType
            content(country: $country, language: $language) {
              title
              originalReleaseYear
              ageCertification
              externalIds {
                imdbId
              }
            }
          }
        }
      }
    }
    """

    private enum CachedPhoto: Sendable {
        case found(URL)
        case missing
    }

    private enum CachedShow: Sendable {
        case found(DetailsEnrichment)
        case missing
    }

    private enum CachedCertification: Sendable {
        case found(String)
        case missing
    }

    private enum CertificationFetchOutcome: Sendable {
        case resolved(String?)
        case failed
    }

    private struct PendingCastLookup: Sendable {
        let slotIndex: Int
        let name: String
        let cacheKey: String
    }

    private let session: URLSession
    private let imdbSuggestionBaseURL: URL
    private let tvmazeBaseURL: URL
    private let justWatchGraphQLURL: URL
    private var tvmazeCache: [String: CachedShow] = [:]
    private var castPhotoCache: [String: CachedPhoto] = [:]
    private var certificationCache: [String: CachedCertification] = [:]
    private var enrichmentCache: [String: DetailsEnrichment] = [:]

    public init(
        session: URLSession? = nil,
        imdbSuggestionBaseURL: URL = DetailsEnrichmentService.defaultImdbSuggestionBaseURL,
        tvmazeBaseURL: URL = DetailsEnrichmentService.defaultTVMazeBaseURL,
        justWatchGraphQLURL: URL = DetailsEnrichmentService.defaultJustWatchGraphQLURL
    ) {
        self.session = session ?? Self.makeDefaultSession()
        self.imdbSuggestionBaseURL = imdbSuggestionBaseURL
        self.tvmazeBaseURL = tvmazeBaseURL
        self.justWatchGraphQLURL = justWatchGraphQLURL
    }

    public func clearCache() {
        tvmazeCache.removeAll()
        castPhotoCache.removeAll()
        certificationCache.removeAll()
        enrichmentCache.removeAll()
    }

    public static func resolveImdbId(for meta: MediaMeta) -> String? {
        if let fromId = normalizeImdbCandidate(meta.id) {
            return fromId
        }
        if let defaultVideo = meta.defaultVideo,
           let fromDefaultVideo = normalizeImdbCandidate(defaultVideo)
        {
            return fromDefaultVideo
        }
        return nil
    }

    public static func parseReleaseYear(_ raw: String?) -> Int? {
        guard let raw else { return nil }
        var current = ""
        for scalar in raw.unicodeScalars {
            if scalar.value >= 48 && scalar.value <= 57 {
                current.unicodeScalars.append(scalar)
            } else {
                if current.count == 4, let year = Int(current), (1880...2100).contains(year) {
                    return year
                }
                current.removeAll(keepingCapacity: true)
            }
        }
        if current.count == 4, let year = Int(current), (1880...2100).contains(year) {
            return year
        }
        return nil
    }

    public static func matchJustWatchCertification(
        from data: Data,
        query: CertificationQuery
    ) -> CertificationMatch {
        guard let payload = try? JSONValue.parse(from: data) else {
            return .noMatch
        }
        return matchJustWatchCertification(payload: payload, query: query)
    }

    public static func parseJustWatchCertification(
        from data: Data,
        query: CertificationQuery
    ) -> String? {
        switch matchJustWatchCertification(from: data, query: query) {
        case .matched(let cert):
            return cert
        case .noMatch:
            return nil
        }
    }

    private static func matchJustWatchCertification(
        payload: JSONValue,
        query: CertificationQuery
    ) -> CertificationMatch {
        guard let edges = payload["data"]?["popularTitles"]?["edges"]?.arrayValue else {
            return .noMatch
        }
        let expectedType = query.isSeries ? "SHOW" : "MOVIE"
        let targetImdb = query.imdbId.flatMap(normalizeImdbCandidate)

        struct Candidate {
            let ageCert: String?
            let imdbId: String?
            let title: String?
            let year: Int?
        }

        var candidates: [Candidate] = []
        candidates.reserveCapacity(edges.count)
        for edge in edges {
            guard let node = edge["node"],
                  node["objectType"]?.nonEmptyString == expectedType
            else {
                continue
            }
            let content = node["content"]
            candidates.append(
                Candidate(
                    ageCert: content?["ageCertification"]?.nonEmptyString,
                    imdbId: content?["externalIds"]?["imdbId"]?.nonEmptyString.flatMap(normalizeImdbCandidate),
                    title: content?["title"]?.nonEmptyString,
                    year: extractNonNegativeInt(from: content?["originalReleaseYear"])
                )
            )
        }

        if let targetId = targetImdb,
           let exact = candidates.first(where: { $0.imdbId == targetId })
        {
            return .matched(exact.ageCert)
        }

        let targetTitle = normalizePersonName(query.title)
        guard !targetTitle.isEmpty else {
            return .noMatch
        }

        for candidate in candidates {
            if targetImdb != nil && candidate.imdbId != nil {
                continue
            }
            guard let nodeTitle = candidate.title,
                  normalizePersonName(nodeTitle) == targetTitle
            else {
                continue
            }
            if let expectedYear = query.releaseYear {
                guard let candidateYear = candidate.year,
                      abs(candidateYear - expectedYear) <= 1
                else {
                    continue
                }
            }
            return .matched(candidate.ageCert)
        }

        return .noMatch
    }

    public static func normalizePersonName(_ raw: String) -> String {
        let precomposed = raw.precomposedStringWithCanonicalMapping
        var out = ""
        out.reserveCapacity(precomposed.utf8.count)
        var pendingSpace = false

        for scalar in precomposed.unicodeScalars {
            if scalar == "'" || scalar == "\u{2019}" || scalar == "`" {
                continue
            }
            if scalar.properties.generalCategory == .nonspacingMark {
                continue
            }
            if scalar.properties.isAlphabetic || scalar.properties.numericType != nil {
                if pendingSpace && !out.isEmpty {
                    out.append(" ")
                }
                pendingSpace = false
                for lowerScalar in String(scalar).lowercased().unicodeScalars {
                    if lowerScalar.properties.generalCategory == .nonspacingMark {
                        continue
                    }
                    if let folded = foldLatinScalar(lowerScalar) {
                        out.append(folded)
                    } else {
                        out.unicodeScalars.append(lowerScalar)
                    }
                }
            } else {
                pendingSpace = true
            }
        }
        return out
    }

    public static func parseImdbPersonPhoto(from data: Data, actorName: String) -> URL? {
        let target = normalizePersonName(actorName)
        guard !target.isEmpty,
              let payload = try? JSONValue.parse(from: data),
              let entries = payload["d"]?.arrayValue
        else {
            return nil
        }

        for entry in entries {
            guard let id = entry["id"]?.nonEmptyString,
                  id.hasPrefix("nm"),
                  let label = entry["l"]?.nonEmptyString,
                  normalizePersonName(label) == target
            else {
                continue
            }
            if let rawURL = entry["i"]?["imageUrl"]?.nonEmptyString,
               let photo = resizedImdbPhotoURL(rawURL)
            {
                return photo
            }
        }
        return nil
    }

    public static func parseTVMazePersonPhoto(from data: Data, actorName: String) -> URL? {
        let target = normalizePersonName(actorName)
        guard !target.isEmpty,
              let payload = try? JSONValue.parse(from: data),
              let entries = payload.arrayValue
        else {
            return nil
        }

        for entry in entries {
            guard let name = entry["person"]?["name"]?.nonEmptyString,
                  normalizePersonName(name) == target
            else {
                continue
            }
            if let photo = extractImageURL(from: entry["person"]?["image"]) {
                return photo
            }
        }
        return nil
    }

    public static func parseTVMazeShow(from data: Data) -> DetailsEnrichment {
        guard let show = try? JSONValue.parse(from: data) else {
            return .empty
        }

        let status = show["status"]?.nonEmptyString
        let country = show["network"]?["country"]?["name"]?.nonEmptyString
            ?? show["webChannel"]?["country"]?["name"]?.nonEmptyString
            ?? show["network"]?["country"]?["code"]?.nonEmptyString
            ?? show["webChannel"]?["country"]?["code"]?.nonEmptyString
        let language = show["language"]?.nonEmptyString

        var seasonPosters: [Int: URL] = [:]
        if let seasons = show["_embedded"]?["seasons"]?.arrayValue {
            for season in seasons {
                if let number = extractNonNegativeInt(from: season["number"]),
                   let poster = extractImageURL(from: season["image"]),
                   seasonPosters[number] == nil
                {
                    seasonPosters[number] = poster
                }
            }
        }

        var cast: [CastMember] = []
        if let castItems = show["_embedded"]?["cast"]?.arrayValue {
            for entry in castItems {
                guard let name = entry["person"]?["name"]?.nonEmptyString else {
                    continue
                }
                if cast.contains(where: { $0.name.caseInsensitiveCompare(name) == .orderedSame }) {
                    continue
                }
                let character = entry["character"]?["name"]?.nonEmptyString
                let photo = extractImageURL(from: entry["person"]?["image"])
                cast.append(CastMember(name: name, character: character, photo: photo))
            }
        }

        var episodeRatings: [EpisodeKey: String] = [:]
        var episodeRuntimes: [EpisodeKey: String] = [:]
        if let episodes = show["_embedded"]?["episodes"]?.arrayValue {
            for episode in episodes {
                guard let season = extractNonNegativeInt(from: episode["season"]),
                      let number = extractNonNegativeInt(from: episode["number"])
                else {
                    continue
                }
                let key = EpisodeKey(season: season, episode: number)
                if let runtimeMinutes = extractNonNegativeInt(from: episode["runtime"]),
                   let formattedRuntime = formatRuntimeMinutes(runtimeMinutes)
                {
                    episodeRuntimes[key] = formattedRuntime
                }
                if let average = extractDouble(from: episode["rating"]?["average"]),
                   average.isFinite,
                   average > 0
                {
                    episodeRatings[key] = String(
                        format: "%.1f",
                        locale: Locale(identifier: "en_US_POSIX"),
                        average
                    )
                }
            }
        }

        return DetailsEnrichment(
            seasonPosters: seasonPosters,
            cast: cast,
            episodeRatings: episodeRatings,
            episodeRuntimes: episodeRuntimes,
            status: status,
            country: country,
            language: language
        )
    }

    public static func missingCastPhotoNames(
        meta: MediaMeta,
        enrichment: DetailsEnrichment?,
        alreadyRequested: Set<String> = []
    ) -> [String] {
        var ordered: [(name: String, hasPhoto: Bool)] = []

        func record(name: String, hasPhoto: Bool) {
            let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { return }
            if let idx = ordered.firstIndex(where: {
                $0.name.caseInsensitiveCompare(trimmed) == .orderedSame
            }) {
                ordered[idx].hasPhoto = ordered[idx].hasPhoto || hasPhoto
            } else {
                ordered.append((trimmed, hasPhoto))
            }
        }

        for member in meta.resolvedCastMembers {
            record(name: member.name, hasPhoto: member.photo != nil)
        }
        if let enrichment {
            for member in enrichment.cast {
                record(name: member.name, hasPhoto: member.photo != nil)
            }
        }
        for name in meta.cast {
            record(name: name, hasPhoto: false)
        }

        let normalizedRequested = Set(
            alreadyRequested.map { $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
        )

        var result: [String] = []
        for entry in ordered.prefix(maxCastPhotoLookups) {
            if !entry.hasPhoto && !normalizedRequested.contains(entry.name.lowercased()) {
                result.append(entry.name)
            }
        }
        return result
    }

    public func fetchTVMazeEnrichment(imdbId: String) async -> DetailsEnrichment? {
        guard let normalized = Self.normalizeImdbCandidate(imdbId) else {
            return nil
        }
        if let cached = tvmazeCache[normalized] {
            switch cached {
            case .found(let enrichment):
                return enrichment
            case .missing:
                return nil
            }
        }

        let lookupURL = Self.tvmazeLookupURL(baseURL: tvmazeBaseURL, imdbId: normalized)
        guard let lookupURL,
              let lookupData = await Self.fetchData(
                  session: session,
                  url: lookupURL,
                  maxBytes: Self.tvmazeLookupResponseLimit
              ),
              let lookupJSON = try? JSONValue.parse(from: lookupData),
              let showId = Self.extractNonNegativeInt(from: lookupJSON["id"]),
              showId > 0,
              let showURL = Self.tvmazeShowURL(baseURL: tvmazeBaseURL, showId: showId),
              let showData = await Self.fetchData(
                  session: session,
                  url: showURL,
                  maxBytes: Self.tvmazeShowResponseLimit
              )
        else {
            if !Task.isCancelled {
                cacheTVMazeResult(.missing, for: normalized)
            }
            return nil
        }

        let parsed = Self.parseTVMazeShow(from: showData)
        if !Task.isCancelled {
            cacheTVMazeResult(.found(parsed), for: normalized)
        }
        return parsed
    }

    public func fetchCastPhotos(names: [String]) async -> [CastMember] {
        var targets: [String] = []
        targets.reserveCapacity(min(names.count, Self.maxCastPhotoLookups))
        var seenNames: Set<String> = []
        for rawName in names {
            let trimmed = rawName.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { continue }
            if seenNames.insert(trimmed.lowercased()).inserted {
                targets.append(trimmed)
                if targets.count >= Self.maxCastPhotoLookups {
                    break
                }
            }
        }
        guard !targets.isEmpty else {
            return []
        }

        var photos: [URL?] = Array(repeating: nil, count: targets.count)
        var uncached: [PendingCastLookup] = []

        for (index, name) in targets.enumerated() {
            let key = Self.normalizePersonName(name)
            guard !key.isEmpty else { continue }
            if let cached = castPhotoCache[key] {
                switch cached {
                case .found(let url):
                    photos[index] = url
                case .missing:
                    photos[index] = nil
                }
            } else {
                uncached.append(PendingCastLookup(slotIndex: index, name: name, cacheKey: key))
            }
        }

        if !uncached.isEmpty {
            let session = self.session
            let imdbBaseURL = self.imdbSuggestionBaseURL
            let tvmazeBaseURL = self.tvmazeBaseURL
            let pending = uncached
            let concurrencyLimit = min(Self.maxCastPhotoConcurrency, pending.count)

            let fetchedResults: [(Int, String, URL?, Bool)] = await withTaskGroup(
                of: (Int, String, URL?, Bool).self
            ) { group in
                var nextIndex = 0
                while nextIndex < concurrencyLimit {
                    let item = pending[nextIndex]
                    nextIndex += 1
                    group.addTask {
                        if Task.isCancelled {
                            return (item.slotIndex, item.cacheKey, nil, true)
                        }
                        let photo = await Self.lookupSingleCastPhoto(
                            session: session,
                            imdbBaseURL: imdbBaseURL,
                            tvmazeBaseURL: tvmazeBaseURL,
                            actorName: item.name
                        )
                        return (item.slotIndex, item.cacheKey, photo, Task.isCancelled)
                    }
                }

                var collected: [(Int, String, URL?, Bool)] = []
                collected.reserveCapacity(pending.count)
                for await result in group {
                    collected.append(result)
                    if nextIndex < pending.count {
                        let item = pending[nextIndex]
                        nextIndex += 1
                        group.addTask {
                            if Task.isCancelled {
                                return (item.slotIndex, item.cacheKey, nil, true)
                            }
                            let photo = await Self.lookupSingleCastPhoto(
                                session: session,
                                imdbBaseURL: imdbBaseURL,
                                tvmazeBaseURL: tvmazeBaseURL,
                                actorName: item.name
                            )
                            return (item.slotIndex, item.cacheKey, photo, Task.isCancelled)
                        }
                    }
                }
                return collected
            }

            var cacheUpdates: [(String, CachedPhoto)] = []
            cacheUpdates.reserveCapacity(fetchedResults.count)
            for (slotIndex, cacheKey, photoURL, wasCancelled) in fetchedResults {
                if let photoURL {
                    photos[slotIndex] = photoURL
                    cacheUpdates.append((cacheKey, .found(photoURL)))
                } else if !wasCancelled {
                    cacheUpdates.append((cacheKey, .missing))
                }
            }
            if !cacheUpdates.isEmpty {
                if castPhotoCache.count + cacheUpdates.count > Self.maxCastPhotoCacheEntries {
                    castPhotoCache.removeAll(keepingCapacity: true)
                }
                for (key, value) in cacheUpdates where !key.isEmpty {
                    castPhotoCache[key] = value
                }
            }
        }

        guard photos.contains(where: { $0 != nil }) else {
            return []
        }

        return targets.enumerated().map { index, name in
            CastMember(name: name, character: nil, photo: photos[index])
        }
    }

    public func fetchCertification(for query: CertificationQuery) async -> String? {
        switch await fetchCertificationOutcome(for: query) {
        case .resolved(let cert):
            return cert
        case .failed:
            return nil
        }
    }

    public func enrich(meta: MediaMeta, includeCertification: Bool = true) async -> DetailsEnrichment {
        let cacheKey = Self.enrichmentCacheKey(for: meta, includeCertification: includeCertification)
        if let cached = enrichmentCache[cacheKey] {
            return cached
        }

        var enrichment = DetailsEnrichment.empty

        if meta.isSeries, let imdbId = Self.resolveImdbId(for: meta) {
            if let tvmaze = await fetchTVMazeEnrichment(imdbId: imdbId) {
                enrichment.merge(tvmaze)
            }
        }

        let missingNames = Self.missingCastPhotoNames(
            meta: meta,
            enrichment: enrichment.isEmpty ? nil : enrichment
        )
        if !missingNames.isEmpty {
            let fetchedCast = await fetchCastPhotos(names: missingNames)
            if !fetchedCast.isEmpty {
                enrichment.merge(DetailsEnrichment(cast: fetchedCast))
            }
        }

        var certificationFailed = false
        let hasExplicitCertification = !(meta.certification?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        if includeCertification,
           !hasExplicitCertification,
           !Task.isCancelled,
           let certQuery = CertificationQuery.from(meta: meta)
        {
            switch await fetchCertificationOutcome(for: certQuery) {
            case .resolved(let cert):
                if let cert {
                    enrichment.merge(DetailsEnrichment(certification: cert))
                }
            case .failed:
                certificationFailed = true
            }
        }

        if !Task.isCancelled && !certificationFailed {
            if enrichmentCache.count >= Self.maxShowCacheEntries {
                enrichmentCache.removeAll(keepingCapacity: true)
            }
            enrichmentCache[cacheKey] = enrichment
        }

        return enrichment
    }

    private func fetchCertificationOutcome(for query: CertificationQuery) async -> CertificationFetchOutcome {
        let key = Self.certificationCacheKey(for: query)
        if let cached = certificationCache[key] {
            switch cached {
            case .found(let cert):
                return .resolved(cert)
            case .missing:
                return .resolved(nil)
            }
        }

        let outcome = await Self.fetchCertificationWithURL(
            session: session,
            endpoint: justWatchGraphQLURL,
            query: query
        )
        if case .resolved(let cert) = outcome, !Task.isCancelled {
            if certificationCache.count >= Self.maxCertificationCacheEntries {
                certificationCache.removeAll(keepingCapacity: true)
            }
            certificationCache[key] = cert.map { .found($0) } ?? .missing
        }
        return outcome
    }

    private func cacheTVMazeResult(_ result: CachedShow, for imdbId: String) {
        if tvmazeCache.count >= Self.maxShowCacheEntries {
            tvmazeCache.removeAll(keepingCapacity: true)
        }
        tvmazeCache[imdbId] = result
    }

    private static func makeDefaultSession() -> URLSession {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 6
        config.timeoutIntervalForResource = 12
        config.httpAdditionalHeaders = ["User-Agent": "Lumenfin/0.1"]
        return URLSession(configuration: config)
    }

    private static func certificationCacheKey(for query: CertificationQuery) -> String {
        if let imdbId = query.imdbId.flatMap(normalizeImdbCandidate) {
            return "imdb:\(imdbId)"
        }
        let kind = query.isSeries ? "series" : "movie"
        let title = normalizePersonName(query.title)
        let year = query.releaseYear.map(String.init) ?? "any"
        return "title:\(kind):\(title):\(year)"
    }

    private static func enrichmentCacheKey(for meta: MediaMeta, includeCertification: Bool) -> String {
        let missing = missingCastPhotoNames(meta: meta, enrichment: nil)
            .map { $0.lowercased() }
            .joined(separator: ",")
        let hasCert = !(meta.certification?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        let certScope = includeCertification && !hasCert
            ? (CertificationQuery.from(meta: meta).map(certificationCacheKey(for:)) ?? "none")
            : "skip"
        return "\(meta.kind)::\(meta.id)::\(meta.isSeries ? "s" : "m")::\(certScope)::\(missing)"
    }

    private static func normalizeImdbCandidate(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let headSlice = trimmed.split(
            separator: ":",
            maxSplits: 1,
            omittingEmptySubsequences: false
        ).first else {
            return nil
        }
        let head = String(headSlice).trimmingCharacters(in: .whitespacesAndNewlines)
        guard head.hasPrefix("tt") else {
            return nil
        }
        let digits = head.dropFirst(2)
        guard !digits.isEmpty, digits.allSatisfy({ $0.isASCII && $0.isNumber }) else {
            return nil
        }
        return head
    }

    private static func foldLatinScalar(_ scalar: Unicode.Scalar) -> String? {
        switch scalar {
        case "à", "á", "â", "ã", "ä", "å", "ā", "ă", "ą":
            return "a"
        case "æ":
            return "ae"
        case "ç", "ć", "ĉ", "ċ", "č":
            return "c"
        case "ď", "đ", "ð":
            return "d"
        case "è", "é", "ê", "ë", "ē", "ĕ", "ė", "ę", "ě":
            return "e"
        case "ĝ", "ğ", "ġ", "ģ":
            return "g"
        case "ĥ", "ħ":
            return "h"
        case "ì", "í", "î", "ï", "ĩ", "ī", "ĭ", "į", "ı":
            return "i"
        case "ĵ":
            return "j"
        case "ķ":
            return "k"
        case "ĺ", "ļ", "ľ", "ŀ", "ł":
            return "l"
        case "ñ", "ń", "ņ", "ň":
            return "n"
        case "ò", "ó", "ô", "õ", "ö", "ø", "ō", "ŏ", "ő":
            return "o"
        case "œ":
            return "oe"
        case "ŕ", "ŗ", "ř":
            return "r"
        case "ś", "ŝ", "ş", "š":
            return "s"
        case "ß":
            return "ss"
        case "ţ", "ť", "ŧ", "þ":
            return "t"
        case "ù", "ú", "û", "ü", "ũ", "ū", "ŭ", "ů", "ű", "ų":
            return "u"
        case "ŵ":
            return "w"
        case "ý", "ÿ", "ŷ":
            return "y"
        case "ź", "ż", "ž":
            return "z"
        default:
            return nil
        }
    }

    private static func resizedImdbPhotoURL(_ raw: String) -> URL? {
        guard let parsed = URL(string: raw),
              let scheme = parsed.scheme?.lowercased(),
              scheme == "http" || scheme == "https"
        else {
            return nil
        }
        let host = parsed.host?.lowercased() ?? ""
        let isAmazonHost = host == "m.media-amazon.com" || host == "images-na.ssl-images-amazon.com"
        if isAmazonHost, let range = raw.range(of: "._V1_.") {
            var resized = raw
            resized.replaceSubrange(range, with: "._V1_UX300_.")
            if let valid = URL(string: resized) {
                return valid
            }
        }
        return parsed
    }

    private static func extractImageURL(from value: JSONValue?) -> URL? {
        guard let value else { return nil }
        return value["medium"]?.httpURL ?? value["original"]?.httpURL
    }

    private static func extractNonNegativeInt(from value: JSONValue?) -> Int? {
        guard let value else { return nil }
        switch value {
        case .int(let intValue):
            return intValue >= 0 ? intValue : nil
        case .double(let doubleValue):
            guard doubleValue.isFinite,
                  doubleValue >= 0,
                  doubleValue.rounded() == doubleValue,
                  doubleValue < Double(Int.max)
            else {
                return nil
            }
            return Int(doubleValue)
        default:
            return nil
        }
    }

    private static func extractDouble(from value: JSONValue?) -> Double? {
        guard let value else { return nil }
        switch value {
        case .double(let doubleValue):
            return doubleValue
        case .int(let intValue):
            return Double(intValue)
        default:
            return nil
        }
    }

    private static func formatRuntimeMinutes(_ minutes: Int) -> String? {
        guard minutes > 0 else { return nil }
        let hours = minutes / 60
        let mins = minutes % 60
        if hours > 0 && mins > 0 {
            return "\(hours)h \(mins)m"
        } else if hours > 0 {
            return "\(hours)h"
        } else {
            return "\(mins)m"
        }
    }

    private static func imdbSuggestionURL(baseURL: URL, actorName: String) -> URL? {
        let normalized = normalizePersonName(actorName)
        let asciiFiltered = String(normalized.unicodeScalars.filter { scalar in
            (scalar.isASCII && (scalar.properties.isAlphabetic || scalar.properties.numericType != nil))
                || scalar == " "
        })
        let asciiQuery = asciiFiltered
            .split(whereSeparator: { $0.isWhitespace })
            .joined(separator: " ")
        guard let firstScalar = asciiQuery.unicodeScalars.first(where: {
            $0.isASCII && ($0.properties.isAlphabetic || $0.properties.numericType != nil)
        }) else {
            return nil
        }
        return baseURL
            .appendingPathComponent(String(firstScalar), isDirectory: true)
            .appendingPathComponent("\(asciiQuery).json", isDirectory: false)
    }

    private static func tvmazePersonSearchURL(baseURL: URL, actorName: String) -> URL? {
        let trimmed = actorName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let endpoint = baseURL
            .appendingPathComponent("search", isDirectory: true)
            .appendingPathComponent("people", isDirectory: false)
        var components = URLComponents(url: endpoint, resolvingAgainstBaseURL: false)
        components?.queryItems = [URLQueryItem(name: "q", value: trimmed)]
        return components?.url
    }

    private static func tvmazeLookupURL(baseURL: URL, imdbId: String) -> URL? {
        let endpoint = baseURL
            .appendingPathComponent("lookup", isDirectory: true)
            .appendingPathComponent("shows", isDirectory: false)
        var components = URLComponents(url: endpoint, resolvingAgainstBaseURL: false)
        components?.queryItems = [URLQueryItem(name: "imdb", value: imdbId)]
        return components?.url
    }

    private static func tvmazeShowURL(baseURL: URL, showId: Int) -> URL? {
        let endpoint = baseURL
            .appendingPathComponent("shows", isDirectory: true)
            .appendingPathComponent(String(showId), isDirectory: false)
        var components = URLComponents(url: endpoint, resolvingAgainstBaseURL: false)
        components?.queryItems = [
            URLQueryItem(name: "embed[]", value: "seasons"),
            URLQueryItem(name: "embed[]", value: "cast"),
            URLQueryItem(name: "embed[]", value: "episodes"),
        ]
        return components?.url
    }

    private static func lookupSingleCastPhoto(
        session: URLSession,
        imdbBaseURL: URL,
        tvmazeBaseURL: URL,
        actorName: String
    ) async -> URL? {
        if let imdbURL = imdbSuggestionURL(baseURL: imdbBaseURL, actorName: actorName),
           let data = await fetchData(session: session, url: imdbURL, maxBytes: castPhotoResponseLimit),
           let photo = parseImdbPersonPhoto(from: data, actorName: actorName)
        {
            return photo
        }
        if Task.isCancelled {
            return nil
        }
        if let tvmazeURL = tvmazePersonSearchURL(baseURL: tvmazeBaseURL, actorName: actorName),
           let data = await fetchData(session: session, url: tvmazeURL, maxBytes: castPhotoResponseLimit),
           let photo = parseTVMazePersonPhoto(from: data, actorName: actorName)
        {
            return photo
        }
        return nil
    }

    private static func fetchData(session: URLSession, url: URL, maxBytes: Int) async -> Data? {
        do {
            let (data, response) = try await session.data(from: url)
            guard let http = response as? HTTPURLResponse,
                  (200..<300).contains(http.statusCode),
                  !data.isEmpty,
                  data.count <= maxBytes
            else {
                return nil
            }
            return data
        } catch {
            return nil
        }
    }

    private static func postJSON(
        session: URLSession,
        url: URL,
        body: Data,
        maxBytes: Int
    ) async -> JSONValue? {
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.httpBody = body

        do {
            let (data, response) = try await session.data(for: request)
            guard let http = response as? HTTPURLResponse,
                  (200..<300).contains(http.statusCode),
                  !data.isEmpty,
                  data.count <= maxBytes
            else {
                return nil
            }
            return try JSONValue.parse(from: data)
        } catch {
            return nil
        }
    }

    private static func justWatchCertificationBody(
        query: CertificationQuery,
        includeYear: Bool
    ) -> Data? {
        let objectType = query.isSeries ? "SHOW" : "MOVIE"
        var filter: [String: Any] = [
            "searchQuery": query.title,
            "objectTypes": [objectType],
        ]
        if includeYear, let year = query.releaseYear {
            filter["releaseYear"] = [
                "min": max(0, year - 1),
                "max": year + 1,
            ]
        }
        let payload: [String: Any] = [
            "operationName": "GetCertification",
            "query": justWatchCertificationQuery,
            "variables": [
                "country": "US",
                "language": "en",
                "first": 10,
                "filter": filter,
            ],
        ]
        return try? JSONSerialization.data(withJSONObject: payload, options: [])
    }

    private static func isGraphQLErrorWithoutEdges(_ payload: JSONValue) -> Bool {
        let edges = payload["data"]?["popularTitles"]?["edges"]
        let edgesMissingOrNull: Bool
        if let edges {
            edgesMissingOrNull = edges == .null
        } else {
            edgesMissingOrNull = true
        }
        guard edgesMissingOrNull,
              let errors = payload["errors"]?.arrayValue
        else {
            return false
        }
        return !errors.isEmpty
    }

    private static func fetchCertificationWithURL(
        session: URLSession,
        endpoint: URL,
        query: CertificationQuery
    ) async -> CertificationFetchOutcome {
        let includeYear = query.releaseYear != nil
        guard let firstBody = justWatchCertificationBody(query: query, includeYear: includeYear),
              let firstPayload = await postJSON(
                  session: session,
                  url: endpoint,
                  body: firstBody,
                  maxBytes: certificationResponseLimit
              ),
              !isGraphQLErrorWithoutEdges(firstPayload)
        else {
            return .failed
        }

        switch matchJustWatchCertification(payload: firstPayload, query: query) {
        case .matched(let cert):
            return .resolved(cert)
        case .noMatch where includeYear:
            guard !Task.isCancelled,
                  let retryBody = justWatchCertificationBody(query: query, includeYear: false),
                  let retryPayload = await postJSON(
                      session: session,
                      url: endpoint,
                      body: retryBody,
                      maxBytes: certificationResponseLimit
                  ),
                  !isGraphQLErrorWithoutEdges(retryPayload)
            else {
                return .failed
            }
            switch matchJustWatchCertification(payload: retryPayload, query: query) {
            case .matched(let cert):
                return .resolved(cert)
            case .noMatch:
                return .resolved(nil)
            }
        case .noMatch:
            return .resolved(nil)
        }
    }
}
