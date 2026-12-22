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
    public var country: String?
    public var language: String?

    public static let empty = DetailsEnrichment()

    public var isEmpty: Bool {
        seasonPosters.isEmpty
            && cast.isEmpty
            && episodeRatings.isEmpty
            && episodeRuntimes.isEmpty
            && status == nil
            && country == nil
            && language == nil
    }

    public init(
        seasonPosters: [Int: URL] = [:],
        cast: [CastMember] = [],
        episodeRatings: [EpisodeKey: String] = [:],
        episodeRuntimes: [EpisodeKey: String] = [:],
        status: String? = nil,
        country: String? = nil,
        language: String? = nil
    ) {
        self.seasonPosters = seasonPosters
        self.cast = cast
        self.episodeRatings = episodeRatings
        self.episodeRuntimes = episodeRuntimes
        self.status = status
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
        if country == nil {
            country = incoming.country
        }
        if language == nil {
            language = incoming.language
        }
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

public actor DetailsEnrichmentService {
    public static let shared = DetailsEnrichmentService()

    public static let defaultImdbSuggestionBaseURL = URL(string: "https://v3.sg.media-imdb.com/suggestion")!
    public static let defaultTVMazeBaseURL = URL(string: "https://api.tvmaze.com")!
    public static let maxCastPhotoLookups = 16
    public static let maxCastPhotoConcurrency = 4
    public static let maxCastPhotoCacheEntries = 1024

    private static let maxShowCacheEntries = 256
    private static let castPhotoResponseLimit = 1024 * 1024
    private static let tvmazeLookupResponseLimit = 2 * 1024 * 1024
    private static let tvmazeShowResponseLimit = 8 * 1024 * 1024

    private enum CachedPhoto: Sendable {
        case found(URL)
        case missing
    }

    private enum CachedShow: Sendable {
        case found(DetailsEnrichment)
        case missing
    }

    private struct PendingCastLookup: Sendable {
        let slotIndex: Int
        let name: String
        let cacheKey: String
    }

    private let session: URLSession
    private let imdbSuggestionBaseURL: URL
    private let tvmazeBaseURL: URL
    private var tvmazeCache: [String: CachedShow] = [:]
    private var castPhotoCache: [String: CachedPhoto] = [:]
    private var enrichmentCache: [String: DetailsEnrichment] = [:]

    public init(
        session: URLSession? = nil,
        imdbSuggestionBaseURL: URL = DetailsEnrichmentService.defaultImdbSuggestionBaseURL,
        tvmazeBaseURL: URL = DetailsEnrichmentService.defaultTVMazeBaseURL
    ) {
        self.session = session ?? Self.makeDefaultSession()
        self.imdbSuggestionBaseURL = imdbSuggestionBaseURL
        self.tvmazeBaseURL = tvmazeBaseURL
    }

    public func clearCache() {
        tvmazeCache.removeAll()
        castPhotoCache.removeAll()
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

    public func enrich(meta: MediaMeta) async -> DetailsEnrichment {
        let cacheKey = Self.enrichmentCacheKey(for: meta)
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

        if !Task.isCancelled {
            if enrichmentCache.count >= Self.maxShowCacheEntries {
                enrichmentCache.removeAll(keepingCapacity: true)
            }
            enrichmentCache[cacheKey] = enrichment
        }

        return enrichment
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

    private static func enrichmentCacheKey(for meta: MediaMeta) -> String {
        let missing = missingCastPhotoNames(meta: meta, enrichment: nil)
            .map { $0.lowercased() }
            .joined(separator: ",")
        return "\(meta.kind)::\(meta.id)::\(meta.isSeries ? "s" : "m")::\(missing)"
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
}
