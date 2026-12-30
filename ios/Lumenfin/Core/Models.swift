import Foundation

public struct AddonResource: Codable, Hashable, Sendable {
    public let name: String
    public let types: [String]
    public let prefixes: [String]
}

public struct AddonCatalog: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public let kind: String
    public let name: String
    public let genres: [String]
    public let search: Bool
    public let required: [String]
    public let paginate: Bool

    public var uniqueKey: String { "\(kind)::\(id)" }

    public init(
        id: String,
        kind: String,
        name: String,
        genres: [String] = [],
        search: Bool = false,
        required: [String] = [],
        paginate: Bool = false
    ) {
        self.id = id
        self.kind = kind
        self.name = name
        self.genres = genres
        self.search = search
        self.required = required
        self.paginate = paginate
    }
}

public struct Addon: Codable, Hashable, Identifiable, Sendable {
    public var id: String { url.absoluteString }
    public let manifestId: String
    public let name: String
    public let url: URL
    public let version: String?
    public let description: String?
    public let logo: URL?
    public let types: [String]
    public let configurable: Bool
    public let catalogs: [AddonCatalog]
    public let resources: [AddonResource]

    public init(
        manifestId: String,
        name: String,
        url: URL,
        version: String? = nil,
        description: String? = nil,
        logo: URL? = nil,
        types: [String] = [],
        configurable: Bool = false,
        catalogs: [AddonCatalog] = [],
        resources: [AddonResource] = []
    ) {
        self.manifestId = manifestId
        self.name = name
        self.url = url
        self.version = version
        self.description = description
        self.logo = logo
        self.types = types
        self.configurable = configurable
        self.catalogs = catalogs
        self.resources = resources
    }

    public var isAIOStreams: Bool {
        if name.localizedCaseInsensitiveContains("aiostreams") {
            return true
        }
        if let host = url.host, host.localizedCaseInsensitiveContains("aiostreams") {
            return true
        }
        return url.path.localizedCaseInsensitiveContains("aiostreams")
    }

    public func supports(resource: String, kind: String, id: String) -> Bool {
        if resource == "catalog" {
            return catalogs.contains { $0.kind == kind && $0.id == id }
        }
        return resources.contains { res in
            res.name == resource
                && (res.types.isEmpty || res.types.contains(kind))
                && (res.prefixes.isEmpty || res.prefixes.contains { id.hasPrefix($0) })
        }
    }
}

public struct VideoEpisode: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public let title: String
    public let season: Int
    public let episode: Int
    public let released: String?
    public let description: String?
    public let thumbnail: URL?
    public let runtime: String?
    public let rating: String?

    public var shortCode: String {
        if season > 0 || episode > 0 {
            return String(format: "S%02dE%02d", season, episode)
        }
        return ""
    }

    public init(
        id: String,
        title: String,
        season: Int,
        episode: Int,
        released: String? = nil,
        description: String? = nil,
        thumbnail: URL? = nil,
        runtime: String? = nil,
        rating: String? = nil
    ) {
        self.id = id
        self.title = title
        self.season = season
        self.episode = episode
        self.released = released
        self.description = description
        self.thumbnail = thumbnail
        self.runtime = runtime
        self.rating = rating
    }
}

public struct CastMember: Codable, Hashable, Identifiable, Sendable {
    public var id: String { "\(name)::\(character ?? "")" }
    public let name: String
    public let character: String?
    public let photo: URL?

    public init(name: String, character: String? = nil, photo: URL? = nil) {
        self.name = name
        self.character = character
        self.photo = photo
    }

    public var initials: String {
        let parts = name
            .split(whereSeparator: { $0.isWhitespace })
            .prefix(2)
            .compactMap { $0.first.map { String($0).uppercased() } }
        return parts.isEmpty ? "?" : parts.joined()
    }
}

public struct MediaTrailer: Codable, Hashable, Identifiable, Sendable {
    public var id: String { "\(ytId ?? url.absoluteString)::\(type)" }
    public let title: String
    public let type: String
    public let url: URL
    public let ytId: String?

    public init(title: String, type: String = "Trailer", url: URL, ytId: String? = nil) {
        self.title = title
        self.type = type
        self.url = url
        self.ytId = ytId
    }

    public var thumbnailURLs: [URL] {
        guard let ytId, !ytId.isEmpty else { return [] }
        return [
            "https://img.youtube.com/vi/\(ytId)/maxresdefault.jpg",
            "https://img.youtube.com/vi/\(ytId)/mqdefault.jpg",
            "https://img.youtube.com/vi/\(ytId)/hqdefault.jpg",
        ].compactMap(URL.init(string:))
    }

    public static func extractYouTubeId(from url: URL) -> String? {
        guard let host = url.host?.lowercased() else { return nil }
        if host == "youtu.be" || host.hasSuffix(".youtu.be") {
            let candidate = url.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
            return candidate.isEmpty ? nil : candidate
        }
        if host == "youtube.com" || host.hasSuffix(".youtube.com") {
            if let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems,
               let v = items.first(where: { $0.name == "v" })?.value,
               !v.isEmpty
            {
                return v
            }
            let parts = url.pathComponents
            if let embedIndex = parts.firstIndex(of: "embed"), embedIndex + 1 < parts.count {
                let candidate = parts[embedIndex + 1]
                return candidate.isEmpty ? nil : candidate
            }
        }
        return nil
    }
}

public enum ImdbId {
    public static func parse(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let headSlice = trimmed.split(
            separator: ":",
            maxSplits: 1,
            omittingEmptySubsequences: false
        ).first else {
            return nil
        }
        let candidate = String(headSlice).trimmingCharacters(in: .whitespacesAndNewlines)
        guard candidate.count >= 9, candidate.count <= 12 else {
            return nil
        }
        let prefix = candidate.prefix(2)
        guard prefix.caseInsensitiveCompare("tt") == .orderedSame else {
            return nil
        }
        let digits = candidate.dropFirst(2)
        guard (7...10).contains(digits.count),
              digits.allSatisfy({ $0.isASCII && $0.isNumber })
        else {
            return nil
        }
        return "tt\(digits)"
    }
}

public struct MetaRequest: Equatable, Hashable, Sendable {
    public var kind: String
    public var id: String
    public var name: String
    public var year: String?
    public var imdbId: String?

    public init(
        kind: String,
        id: String,
        name: String = "",
        year: String? = nil,
        imdbId: String? = nil
    ) {
        self.kind = kind
        self.id = id
        self.name = name
        self.year = year
        self.imdbId = imdbId
    }

    public init(meta: MediaMeta) {
        self.kind = meta.kind
        self.id = meta.id
        self.name = meta.name
        self.year = meta.year
        self.imdbId = meta.imdbId
    }
}

public struct MediaMeta: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public let kind: String
    public let name: String
    public let imdbId: String?
    public let poster: URL?
    public let background: URL?
    public let logo: URL?
    public let posterShape: String?
    public let description: String?
    public let year: String?
    public let rating: String?
    public let genres: [String]
    public let videos: [VideoEpisode]
    public let defaultVideo: String?
    public let runtime: String?
    public let cast: [String]
    public let castMembers: [CastMember]
    public let directors: [String]
    public let writers: [String]
    public let awards: String?
    public let trailer: URL?
    public let trailers: [MediaTrailer]
    public let status: String?
    public let released: String?
    public let certification: String?
    public let country: String?
    public let originalLanguage: String?
    public var details: DetailsEnrichment?

    public var resolvedImdbId: String? {
        imdbId.flatMap(ImdbId.parse) ?? ImdbId.parse(id)
    }

    public var primaryVideoId: String {
        defaultVideo ?? id
    }

    public var isSeries: Bool {
        kind == "series" || videos.contains { $0.season > 0 || $0.episode > 0 }
    }

    public var canRate: Bool {
        !kind.isEmpty && kind != "local" && !id.isEmpty
    }

    public var isCalendarSeries: Bool {
        kind != "local" && (kind == "series" || kind == "anime" || (kind != "movie" && !videos.isEmpty))
    }

    public func mergedPreservingRicher(with incoming: MediaMeta) -> MediaMeta {
        func mergeOptionalString(_ current: String?, _ next: String?) -> String? {
            if let next, !next.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                return next
            }
            return current
        }

        let resolvedName = incoming.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? name
            : incoming.name
        let resolvedVideos: [VideoEpisode]
        if videos.isEmpty || incoming.videos.count < videos.count {
            resolvedVideos = videos.isEmpty ? incoming.videos : videos
        } else if videos == incoming.videos {
            resolvedVideos = videos
        } else {
            let previous = Dictionary(videos.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
            resolvedVideos = incoming.videos.map { episode in
                guard let old = previous[episode.id], old.season == episode.season,
                      old.episode == episode.episode else { return episode }
                return VideoEpisode(
                    id: episode.id, title: episode.title, season: episode.season, episode: episode.episode,
                    released: episode.released ?? old.released, description: episode.description ?? old.description,
                    thumbnail: episode.thumbnail ?? old.thumbnail, runtime: episode.runtime ?? old.runtime,
                    rating: episode.rating ?? old.rating
                )
            }
        }
        let resolvedGenres = incoming.genres.isEmpty ? genres : incoming.genres
        let resolvedCast = incoming.cast.isEmpty ? cast : incoming.cast
        let resolvedCastMembers = incoming.castMembers.isEmpty ? castMembers
            : DetailsEnrichment(cast: castMembers).mergedCast(for: incoming)
        let resolvedDirectors = incoming.directors.isEmpty ? directors : incoming.directors
        let resolvedWriters = incoming.writers.isEmpty ? writers : incoming.writers
        let resolvedTrailers = incoming.trailers.isEmpty ? trailers : incoming.trailers

        return MediaMeta(
            id: id,
            kind: kind,
            name: resolvedName,
            imdbId: mergeOptionalString(imdbId, incoming.imdbId),
            poster: incoming.poster ?? poster,
            background: incoming.background ?? background,
            logo: incoming.logo ?? logo,
            description: mergeOptionalString(description, incoming.description),
            year: mergeOptionalString(year, incoming.year),
            rating: mergeOptionalString(rating, incoming.rating),
            genres: resolvedGenres,
            videos: resolvedVideos,
            defaultVideo: mergeOptionalString(defaultVideo, incoming.defaultVideo),
            runtime: mergeOptionalString(runtime, incoming.runtime),
            cast: resolvedCast,
            castMembers: resolvedCastMembers,
            directors: resolvedDirectors,
            posterShape: mergeOptionalString(posterShape, incoming.posterShape),
            writers: resolvedWriters,
            awards: mergeOptionalString(awards, incoming.awards),
            trailer: incoming.trailer ?? trailer,
            trailers: resolvedTrailers,
            status: mergeOptionalString(status, incoming.status),
            released: mergeOptionalString(released, incoming.released),
            certification: mergeOptionalString(certification, incoming.certification),
            country: mergeOptionalString(country, incoming.country),
            originalLanguage: mergeOptionalString(originalLanguage, incoming.originalLanguage),
            details: incoming.details?.merged(with: details ?? .empty) ?? details
        )
    }

    public static func deduplicatedArtworkURLs(_ candidates: [URL?]) -> [URL] {
        var urls: [URL] = []
        urls.reserveCapacity(candidates.count)
        for candidate in candidates {
            if let candidate, !urls.contains(candidate) {
                urls.append(candidate)
            }
        }
        return urls
    }

    public var posterArtworkURLs: [URL] {
        Self.deduplicatedArtworkURLs([poster, background])
    }

    public var backdropArtworkURLs: [URL] {
        Self.deduplicatedArtworkURLs([background, poster])
    }

    public func episodeArtworkURLs(for episode: VideoEpisode) -> [URL] {
        Self.deduplicatedArtworkURLs([episode.thumbnail, background, poster])
    }

    public var resolvedCastMembers: [CastMember] {
        if !castMembers.isEmpty {
            return castMembers
        }
        return cast.map { CastMember(name: $0) }
    }

    public var resolvedTrailers: [MediaTrailer] {
        if !trailers.isEmpty {
            return trailers
        }
        if let trailer {
            let ytId = MediaTrailer.extractYouTubeId(from: trailer)
            return [MediaTrailer(title: "Trailer", type: "Trailer", url: trailer, ytId: ytId)]
        }
        return []
    }

    public var formattedRuntime: String? {
        guard let raw = runtime?.trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty
        else {
            return nil
        }
        let lower = raw.lowercased()
        if lower.contains("h") {
            return raw
        }
        let digits = raw.prefix(while: { $0.isNumber })
        if let minutes = Int(digits), minutes > 0,
           lower == String(minutes) || lower.hasSuffix("min") || lower.hasSuffix("mins") || lower.hasSuffix("minutes") || lower.hasSuffix("m")
        {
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
        return raw
    }

    public var resolvedStatus: String? {
        if let explicit = status?.trimmingCharacters(in: .whitespacesAndNewlines), !explicit.isEmpty {
            return explicit
        }
        if !isSeries {
            if let released, let parsed = CalendarYMD.parse(released) {
                return parsed.isFuture(from: CalendarYMD.today()) ? "Upcoming" : "Released"
            }
            if let year, let numericYear = Int(year.prefix(4)) {
                let currentYear = CalendarYMD.today().year
                if numericYear > currentYear {
                    return "Upcoming"
                } else if numericYear > 1880 {
                    return "Released"
                }
            }
        }
        return nil
    }

    public var formattedOriginalLanguage: String? {
        guard let raw = originalLanguage?.trimmingCharacters(in: .whitespacesAndNewlines),
              !raw.isEmpty
        else {
            return nil
        }
        if raw.count <= 3 {
            return raw.uppercased()
        }
        return raw
    }

    public var seasons: [Int] {
        let unique = Set(videos.map(\.season))
        return unique.sorted { lhs, rhs in
            if lhs == 0 { return false }
            if rhs == 0 { return true }
            return lhs < rhs
        }
    }

    public func episodes(in season: Int) -> [VideoEpisode] {
        videos
            .filter { $0.season == season }
            .sorted { $0.episode < $1.episode }
    }

    public func slimSummary() -> MediaMeta {
        if videos.isEmpty && cast.isEmpty && castMembers.isEmpty && directors.isEmpty && writers.isEmpty && description == nil && awards == nil && trailer == nil && trailers.isEmpty && status == nil && released == nil && certification == nil && country == nil && originalLanguage == nil {
            return self
        }
        return MediaMeta(
            id: id,
            kind: kind,
            name: name,
            imdbId: imdbId,
            poster: poster,
            background: background,
            logo: logo,
            description: nil,
            year: year,
            rating: rating,
            genres: genres,
            videos: [],
            defaultVideo: defaultVideo,
            runtime: runtime,
            cast: [],
            castMembers: [],
            directors: [],
            posterShape: posterShape,
            writers: [],
            awards: nil,
            trailer: nil,
            trailers: [],
            status: nil,
            released: nil,
            certification: nil,
            country: nil,
            originalLanguage: nil
        )
    }

    public init(
        id: String,
        kind: String,
        name: String,
        imdbId: String? = nil,
        poster: URL? = nil,
        background: URL? = nil,
        logo: URL? = nil,
        description: String? = nil,
        year: String? = nil,
        rating: String? = nil,
        genres: [String] = [],
        videos: [VideoEpisode] = [],
        defaultVideo: String? = nil,
        runtime: String? = nil,
        cast: [String] = [],
        castMembers: [CastMember] = [],
        directors: [String] = [],
        posterShape: String? = nil,
        writers: [String] = [],
        awards: String? = nil,
        trailer: URL? = nil,
        trailers: [MediaTrailer] = [],
        status: String? = nil,
        released: String? = nil,
        certification: String? = nil,
        country: String? = nil,
        originalLanguage: String? = nil,
        details: DetailsEnrichment? = nil
    ) {
        self.id = id
        self.kind = kind
        self.name = name
        self.imdbId = imdbId
        self.poster = poster
        self.background = background
        self.logo = logo
        self.posterShape = posterShape
        self.description = description
        self.year = year
        self.rating = rating
        self.genres = genres
        self.videos = videos
        self.defaultVideo = defaultVideo
        self.runtime = runtime
        self.cast = cast
        self.castMembers = castMembers
        self.directors = directors
        self.writers = writers
        self.awards = awards
        self.trailer = trailer
        self.trailers = trailers
        self.status = status
        self.released = released
        self.certification = certification
        self.country = country
        self.originalLanguage = originalLanguage
        self.details = details
    }

    private enum CodingKeys: String, CodingKey {
        case id, kind, name, imdbId, poster, background, logo, posterShape
        case description, year, rating, genres, videos, defaultVideo
        case runtime, cast, castMembers, directors, writers, awards, trailer
        case trailers, status, released, certification, country, originalLanguage, details
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.kind = try c.decode(String.self, forKey: .kind)
        self.name = try c.decode(String.self, forKey: .name)
        self.imdbId = try c.decodeIfPresent(String.self, forKey: .imdbId)
        self.poster = try c.decodeIfPresent(URL.self, forKey: .poster)
        self.background = try c.decodeIfPresent(URL.self, forKey: .background)
        self.logo = try c.decodeIfPresent(URL.self, forKey: .logo)
        self.posterShape = try c.decodeIfPresent(String.self, forKey: .posterShape)
        self.description = try c.decodeIfPresent(String.self, forKey: .description)
        self.year = try c.decodeIfPresent(String.self, forKey: .year)
        self.rating = try c.decodeIfPresent(String.self, forKey: .rating)
        self.genres = try c.decodeIfPresent([String].self, forKey: .genres) ?? []
        self.videos = try c.decodeIfPresent([VideoEpisode].self, forKey: .videos) ?? []
        self.defaultVideo = try c.decodeIfPresent(String.self, forKey: .defaultVideo)
        self.runtime = try c.decodeIfPresent(String.self, forKey: .runtime)
        self.cast = try c.decodeIfPresent([String].self, forKey: .cast) ?? []
        self.castMembers = try c.decodeIfPresent([CastMember].self, forKey: .castMembers) ?? []
        self.directors = try c.decodeIfPresent([String].self, forKey: .directors) ?? []
        self.writers = try c.decodeIfPresent([String].self, forKey: .writers) ?? []
        self.awards = try c.decodeIfPresent(String.self, forKey: .awards)
        self.trailer = try c.decodeIfPresent(URL.self, forKey: .trailer)
        self.trailers = try c.decodeIfPresent([MediaTrailer].self, forKey: .trailers) ?? []
        self.status = try c.decodeIfPresent(String.self, forKey: .status)
        self.released = try c.decodeIfPresent(String.self, forKey: .released)
        self.certification = try c.decodeIfPresent(String.self, forKey: .certification)
        self.country = try c.decodeIfPresent(String.self, forKey: .country)
        self.details = try c.decodeIfPresent(DetailsEnrichment.self, forKey: .details)
        self.originalLanguage = try c.decodeIfPresent(String.self, forKey: .originalLanguage)
    }
}

public struct AddonListing: Identifiable, Codable, Hashable, Sendable {
    public let id: String
    public let name: String
    public let version: String?
    public let description: String
    public let logo: URL?
    public let types: [String]
    public let manifestURL: URL
    public let configureURL: URL?

    public init(
        id: String? = nil,
        name: String,
        version: String? = nil,
        description: String = "",
        logo: URL? = nil,
        types: [String] = [],
        manifestURL: URL,
        configureURL: URL? = nil
    ) {
        self.id = id ?? manifestURL.absoluteString
        self.name = name
        self.version = version
        self.description = description
        self.logo = logo
        self.types = types
        self.manifestURL = manifestURL
        self.configureURL = configureURL
    }
}

public struct SubtitleTrack: Codable, Hashable, Identifiable, Sendable {
    public var id: String { "\(lang)::\(url.absoluteString)" }
    public let lang: String
    public let url: URL
}

public struct SavedStream: Codable, Hashable, Sendable {
    public let url: URL?
    public let name: String
    public let description: String
    public let label: String
    public let bingeGroup: String?
    public let headers: [String: String]
    public let providerURL: URL?

    public init(
        url: URL? = nil,
        name: String = "",
        description: String = "",
        label: String = "",
        bingeGroup: String? = nil,
        headers: [String: String] = [:],
        providerURL: URL? = nil
    ) {
        self.url = url
        self.name = name
        self.description = description
        self.label = label
        self.bingeGroup = bingeGroup
        self.headers = headers
        self.providerURL = providerURL
    }

    public init(from stream: StreamSource) {
        self.url = stream.url
        self.name = stream.name
        self.description = stream.description
        self.label = stream.label
        self.bingeGroup = stream.bingeGroup
        self.headers = stream.headers
        self.providerURL = stream.providerURL
    }

    public func asStreamSource() -> StreamSource? {
        guard let url else { return nil }
        return StreamSource(
            addonName: name.isEmpty ? "Saved Stream" : name,
            bingeGroup: bingeGroup,
            name: name,
            description: description,
            label: label,
            url: url,
            external: false,
            headers: headers,
            subtitles: [],
            providerURL: providerURL
        )
    }

    private enum CodingKeys: String, CodingKey {
        case url, name, description, label, bingeGroup, headers, providerURL
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.url = try c.decodeIfPresent(URL.self, forKey: .url)
        self.name = try c.decodeIfPresent(String.self, forKey: .name) ?? ""
        self.description = try c.decodeIfPresent(String.self, forKey: .description) ?? ""
        self.label = try c.decodeIfPresent(String.self, forKey: .label) ?? ""
        self.bingeGroup = try c.decodeIfPresent(String.self, forKey: .bingeGroup)
        self.headers = try c.decodeIfPresent([String: String].self, forKey: .headers) ?? [:]
        self.providerURL = try c.decodeIfPresent(URL.self, forKey: .providerURL)
    }
}

public struct StreamSource: Identifiable, Hashable, Sendable {
    public let id: String
    public let addonName: String
    public let bingeGroup: String?
    public let name: String
    public let description: String
    public let label: String
    public let url: URL
    public let external: Bool
    public let informational: Bool
    public let headers: [String: String]
    public let subtitles: [SubtitleTrack]
    public let providerURL: URL?

    public var isPlayableReleaseStream: Bool {
        !external && !informational
    }

    public static func findMatchIndex(in streams: [StreamSource], saved: SavedStream) -> Int? {
        if let savedURL = saved.url,
           let idx = streams.firstIndex(where: { !$0.external && $0.url == savedURL })
        {
            return idx
        }
        let sameProvider: (StreamSource) -> Bool = { source in
            guard let savedProvider = saved.providerURL else { return false }
            return source.providerURL == savedProvider
        }
        if !saved.label.isEmpty {
            if let idx = streams.firstIndex(where: { !$0.external && sameProvider($0) && $0.label == saved.label }) {
                return idx
            }
            if let idx = streams.firstIndex(where: { !$0.external && $0.label == saved.label }) {
                return idx
            }
        }
        if !saved.name.isEmpty {
            if let idx = streams.firstIndex(where: {
                !$0.external && sameProvider($0) && $0.name == saved.name && $0.description == saved.description
            }) {
                return idx
            }
            if let idx = streams.firstIndex(where: {
                !$0.external && $0.name == saved.name && $0.description == saved.description
            }) {
                return idx
            }
        }
        return nil
    }

    public var isTorBox: Bool {
        let lower = label.lowercased()
        if lower.contains("torbox") || lower.contains("tor box") {
            return true
        }
        if let host = url.host?.lowercased(), host == "torbox.app" || host.hasSuffix(".torbox.app") {
            return true
        }
        return url.pathComponents.contains { $0.caseInsensitiveCompare("torbox") == .orderedSame }
    }

    public var qualityBadges: [String] {
        let hay = label.uppercased()
        var badges: [String] = []
        if hay.contains("2160P") || hay.contains("4K") || hay.contains("UHD") {
            badges.append("4K")
        } else if hay.contains("1080P") {
            badges.append("1080p")
        } else if hay.contains("720P") {
            badges.append("720p")
        }
        if hay.contains("HDR10+") {
            badges.append("HDR10+")
        } else if hay.contains("DOLBY VISION") || hay.contains("DV") {
            badges.append("DV")
        } else if hay.contains("HDR") {
            badges.append("HDR")
        }
        if hay.contains("ATMOS") {
            badges.append("Atmos")
        }
        if isTorBox {
            badges.append("TorBox")
        }
        return badges
    }

    public init(
        id: String = UUID().uuidString,
        addonName: String,
        bingeGroup: String? = nil,
        name: String,
        description: String,
        label: String,
        url: URL,
        external: Bool = false,
        informational: Bool = false,
        headers: [String: String] = [:],
        subtitles: [SubtitleTrack] = [],
        providerURL: URL? = nil
    ) {
        self.id = id
        self.addonName = addonName
        self.bingeGroup = bingeGroup
        self.name = name
        self.description = description
        self.label = label
        self.url = url
        self.external = external
        self.informational = informational
        self.headers = headers
        self.subtitles = subtitles
        self.providerURL = providerURL
    }
}

public struct WatchHistoryEntry: Codable, Hashable, Identifiable, Sendable {
    public var id: String { "\(meta.kind)::\(meta.id)::\(videoId)" }
    public var meta: MediaMeta
    public var videoId: String
    public var episodeTitle: String?
    public var episodeThumbnail: URL?
    public var season: Int?
    public var episode: Int?
    public var positionSeconds: Double
    public var durationSeconds: Double
    public var watched: Bool
    public var timesWatched: Int
    public var watchPeriods: WatchPeriods?
    public var episodeRuntime: String?
    public var updatedAt: Date
    public var bingeGroup: String?
    public var lastStream: SavedStream?

    public var completions: Int {
        max(timesWatched, watched ? 1 : 0)
    }

    public var progress: Double {
        guard durationSeconds > 1 else { return 0 }
        return min(max(positionSeconds / durationSeconds, 0), 1)
    }

    public var isCompleted: Bool {
        watched
    }

    public var isSeriesEpisode: Bool {
        if meta.isSeries || videoId != meta.primaryVideoId {
            return true
        }
        if let season, let episode, season > 0 || episode > 0 {
            return true
        }
        return Self.parseSeasonEpisode(from: videoId, metaId: meta.id) != nil
    }

    public var matchedVideo: VideoEpisode? {
        if let exact = meta.videos.first(where: { $0.id == videoId }) {
            return exact
        }
        let parsed = Self.parseSeasonEpisode(from: videoId, metaId: meta.id)
        let targetSeason = season ?? parsed?.season
        let targetEpisode = episode ?? parsed?.episode
        if let targetSeason, let targetEpisode, targetSeason > 0 || targetEpisode > 0 {
            return meta.videos.first(where: { $0.season == targetSeason && $0.episode == targetEpisode })
        }
        return nil
    }

    public var resolvedEpisodeThumbnail: URL? {
        episodeThumbnail ?? matchedVideo?.thumbnail
    }

    public var continueWatchingArtworkURLs: [URL] {
        MediaMeta.deduplicatedArtworkURLs([resolvedEpisodeThumbnail, meta.background, meta.poster])
    }

    public var continueWatchingArtworkURL: URL? {
        continueWatchingArtworkURLs.first
    }

    public var needsContinueWatchingMetadataHydration: Bool {
        if isSeriesEpisode {
            let trimmedTitle = (episodeTitle ?? matchedVideo?.title)?
                .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            let hasTitle = !trimmedTitle.isEmpty && trimmedTitle != meta.name.trimmingCharacters(in: .whitespacesAndNewlines)
            return resolvedEpisodeThumbnail == nil || !hasTitle || meta.background == nil
        }
        return meta.background == nil
    }

    public func needsWatchedMetadataHydration(hasSeriesVideos: Bool) -> Bool {
        if !watched || meta.kind == "local" {
            return false
        }
        if meta.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || meta.poster == nil {
            return true
        }
        return meta.kind == "series" && !hasSeriesVideos
    }

    public var subtitleLabel: String {
        let parsed = Self.parseSeasonEpisode(from: videoId, metaId: meta.id)
        let resolvedSeason = season ?? matchedVideo?.season ?? parsed?.season
        let resolvedEpisodeNumber = episode ?? matchedVideo?.episode ?? parsed?.episode
        if let resolvedSeason, let resolvedEpisodeNumber, resolvedSeason > 0 || resolvedEpisodeNumber > 0 {
            let code = String(format: "S%02dE%02d", resolvedSeason, resolvedEpisodeNumber)
            let rawTitle = (episodeTitle ?? matchedVideo?.title)?
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if let rawTitle, !rawTitle.isEmpty, rawTitle != meta.name.trimmingCharacters(in: .whitespacesAndNewlines) {
                return "\(code) · \(rawTitle)"
            }
            return code
        }
        return meta.year ?? meta.kind.capitalized
    }

    public static func parseSeasonEpisode(from videoId: String, metaId: String) -> (season: Int, episode: Int)? {
        guard videoId != metaId else { return nil }
        if videoId.hasPrefix(metaId + ":") {
            let suffix = videoId.dropFirst(metaId.count + 1)
            let tail = suffix.split(separator: ":")
            if tail.count == 2,
               let season = Int(tail[0]),
               let episode = Int(tail[1]),
               season >= 0, episode >= 0,
               season > 0 || episode > 0
            {
                return (season, episode)
            }
            return nil
        }
        let parts = videoId.split(separator: ":")
        guard parts.count == 3,
              let season = Int(parts[1]),
              let episode = Int(parts[2]),
              season >= 0, episode >= 0,
              season > 0 || episode > 0
        else {
            return nil
        }
        return (season, episode)
    }

    public var resolvedEpisode: VideoEpisode? {
        if let matched = matchedVideo {
            return matched
        }
        let parsed = Self.parseSeasonEpisode(from: videoId, metaId: meta.id)
        let resolvedSeason = season ?? parsed?.season
        let resolvedEpisodeNumber = episode ?? parsed?.episode
        guard isSeriesEpisode else { return nil }
        return VideoEpisode(
            id: videoId,
            title: episodeTitle ?? "",
            season: resolvedSeason ?? 0,
            episode: resolvedEpisodeNumber ?? 0,
            thumbnail: episodeThumbnail
        )
    }

    public init(
        meta: MediaMeta,
        videoId: String,
        episodeTitle: String? = nil,
        episodeThumbnail: URL? = nil,
        season: Int? = nil,
        episode: Int? = nil,
        positionSeconds: Double = 0,
        durationSeconds: Double = 0,
        watched: Bool = false,
        timesWatched: Int = 0,
        watchPeriods: WatchPeriods? = nil,
        episodeRuntime: String? = nil,
        updatedAt: Date = Date(),
        bingeGroup: String? = nil,
        lastStream: SavedStream? = nil
    ) {
        self.meta = meta
        self.videoId = videoId
        self.episodeTitle = episodeTitle
        self.episodeThumbnail = episodeThumbnail
        self.season = season
        self.episode = episode
        self.positionSeconds = positionSeconds
        self.durationSeconds = durationSeconds
        self.watched = watched
        self.timesWatched = timesWatched
        self.watchPeriods = watchPeriods
        self.episodeRuntime = episodeRuntime
        self.updatedAt = updatedAt
        self.bingeGroup = bingeGroup
        self.lastStream = lastStream
    }

    private enum CodingKeys: String, CodingKey {
        case meta, videoId, episodeTitle, episodeThumbnail, season, episode, positionSeconds, durationSeconds, watched, timesWatched, watchPeriods, episodeRuntime, updatedAt, bingeGroup, lastStream
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.meta = try c.decode(MediaMeta.self, forKey: .meta)
        self.videoId = try c.decode(String.self, forKey: .videoId)
        self.episodeTitle = try c.decodeIfPresent(String.self, forKey: .episodeTitle)
        self.episodeThumbnail = try c.decodeIfPresent(URL.self, forKey: .episodeThumbnail)
        self.season = try c.decodeIfPresent(Int.self, forKey: .season)
        self.episode = try c.decodeIfPresent(Int.self, forKey: .episode)
        self.positionSeconds = try c.decodeIfPresent(Double.self, forKey: .positionSeconds) ?? 0
        self.durationSeconds = try c.decodeIfPresent(Double.self, forKey: .durationSeconds) ?? 0
        self.watched = try c.decodeIfPresent(Bool.self, forKey: .watched) ?? false
        self.timesWatched = try c.decodeIfPresent(Int.self, forKey: .timesWatched) ?? 0
        self.watchPeriods = try c.decodeIfPresent(WatchPeriods.self, forKey: .watchPeriods)
        self.episodeRuntime = try c.decodeIfPresent(String.self, forKey: .episodeRuntime)
        self.updatedAt = try c.decodeIfPresent(Date.self, forKey: .updatedAt) ?? Date()
        self.bingeGroup = try c.decodeIfPresent(String.self, forKey: .bingeGroup)
        self.lastStream = try c.decodeIfPresent(SavedStream.self, forKey: .lastStream)
    }
}

public enum WatchCompletionPolicy: Sendable {
    public static let minimumDurationSeconds: Double = 60.0
    public static let episodeWatchedProgressThreshold: Double = 0.90
    public static let episodeMaxRemainingSeconds: Double = 300.0
    public static let movieWatchedProgressThreshold: Double = 0.93
    public static let movieFallbackProgressThreshold: Double = 0.90
    public static let movieMaxRemainingSeconds: Double = 480.0
    public static let nextEpisodeAdvanceProgressThreshold: Double = 0.85

    public static func shouldMarkWatched(
        positionSeconds: Double,
        durationSeconds: Double,
        isSeriesEpisode: Bool,
        ended: Bool = false
    ) -> Bool {
        if ended {
            return true
        }
        guard durationSeconds.isFinite,
              positionSeconds.isFinite,
              durationSeconds >= minimumDurationSeconds,
              positionSeconds > 0
        else {
            return false
        }
        let progress = positionSeconds / durationSeconds
        let remaining = max(0, durationSeconds - positionSeconds)
        if isSeriesEpisode {
            return progress >= episodeWatchedProgressThreshold && remaining <= episodeMaxRemainingSeconds
        }
        return progress >= movieWatchedProgressThreshold
            || (progress >= movieFallbackProgressThreshold && remaining <= movieMaxRemainingSeconds)
    }

    public static func shouldMarkWatchedWhenAdvancingNext(
        positionSeconds: Double,
        durationSeconds: Double,
        ended: Bool
    ) -> Bool {
        if ended {
            return true
        }
        guard durationSeconds.isFinite,
              positionSeconds.isFinite,
              durationSeconds >= minimumDurationSeconds,
              positionSeconds > 0
        else {
            return false
        }
        let progress = positionSeconds / durationSeconds
        return progress >= nextEpisodeAdvanceProgressThreshold
            || shouldMarkWatched(
                positionSeconds: positionSeconds,
                durationSeconds: durationSeconds,
                isSeriesEpisode: true,
                ended: false
            )
    }
}

public enum BackgroundPlaybackAction: Equatable, Sendable {
    case keepPictureInPicture
    case continueAudioOnly
    case pause
}

public enum BackgroundPlaybackPolicy: Sendable {
    public static func actionOnBackground(
        backgroundPlayEnabled: Bool,
        isPipActiveOrStarting: Bool,
        hasAudioTrack: Bool
    ) -> BackgroundPlaybackAction {
        if isPipActiveOrStarting {
            return .keepPictureInPicture
        }
        if backgroundPlayEnabled && hasAudioTrack {
            return .continueAudioOnly
        }
        return .pause
    }

    public static func shouldDeferBackgroundActionForAutoPiP(
        canAutoStartPiP: Bool,
        isPipPossible: Bool
    ) -> Bool {
        canAutoStartPiP && isPipPossible
    }

    public static func shouldProhibitBackgroundAudioPlayback(
        backgroundPlayEnabled: Bool
    ) -> Bool {
        !backgroundPlayEnabled
    }
}

public enum PreferredPlayer: String, Codable, CaseIterable, Identifiable, Sendable {
    case inApp = "in_app"
    case infuse = "infuse"
    case vlc = "vlc"
    case outplayer = "outplayer"
    case vidhub = "vidhub"

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .inApp: return "KSPlayer"
        case .infuse: return "Infuse"
        case .vlc: return "VLC"
        case .outplayer: return "Outplayer"
        case .vidhub: return "VidHub"
        }
    }

    public func externalURL(for streamURL: URL) -> URL? {
        let encoded = streamURL.absoluteString.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? streamURL.absoluteString
        switch self {
        case .inApp:
            return nil
        case .infuse:
            return URL(string: "infuse://x-callback-url/play?url=\(encoded)")
        case .vlc:
            return URL(string: "vlc-x-callback://x-callback-url/stream?url=\(encoded)")
        case .outplayer:
            return URL(string: "outplayer://\(streamURL.absoluteString)")
        case .vidhub:
            return URL(string: "open-vidhub://x-callback-url/open?url=\(encoded)")
        }
    }
}

public enum SubtitleColorPreset: String, Codable, CaseIterable, Identifiable, Hashable, Sendable {
    case white
    case yellow
    case cyan
    case green
    case silver

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .white: return "White"
        case .yellow: return "Yellow"
        case .cyan: return "Cyan"
        case .green: return "Green"
        case .silver: return "Silver"
        }
    }

    public var hexRGB: UInt32 {
        switch self {
        case .white: return 0xFFFFFF
        case .yellow: return 0xF6D32D
        case .cyan: return 0x5CE1E6
        case .green: return 0x57E389
        case .silver: return 0xE0E0E0
        }
    }
}

public enum SubtitleBackgroundColor: String, CaseIterable, Codable, Identifiable, Hashable, Sendable {
    case none = "#00000000"
    case translucentBlack = "#000000B3"
    case charcoal = "#151515CC"
    case solidBlack = "#000000FF"

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .none: return "None"
        case .translucentBlack: return "Black"
        case .charcoal: return "Charcoal"
        case .solidBlack: return "Solid"
        }
    }

    public var hexRGBA: UInt32 {
        switch self {
        case .none: return 0x00000000
        case .translucentBlack: return 0x000000B3
        case .charcoal: return 0x151515CC
        case .solidBlack: return 0x000000FF
        }
    }

    public var rgbHex: UInt32 {
        hexRGBA >> 8
    }
}

public enum SubtitleFontFamily: String, CaseIterable, Codable, Identifiable, Hashable, Sendable {
    case system
    case rounded
    case serif
    case monospaced

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .system: return "Sans"
        case .rounded: return "Rounded"
        case .serif: return "Serif"
        case .monospaced: return "Mono"
        }
    }
}

public enum SubtitleOutlineThickness: String, CaseIterable, Codable, Identifiable, Hashable, Sendable {
    case none
    case thin
    case medium
    case thick

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .none: return "Off"
        case .thin: return "Thin"
        case .medium: return "Med"
        case .thick: return "Thick"
        }
    }

    public var strokeRadius: Double {
        switch self {
        case .none: return 0.0
        case .thin: return 1.15
        case .medium: return 1.85
        case .thick: return 2.7
        }
    }
}

public enum SubtitleStylePreset: String, CaseIterable, Identifiable, Hashable, Sendable {
    case classic
    case cinema
    case boxed
    case minimal

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .classic: return "Classic"
        case .cinema: return "Cinema"
        case .boxed: return "Boxed"
        case .minimal: return "Minimal"
        }
    }

    public var appearance: SubtitleAppearance {
        switch self {
        case .classic:
            return SubtitleAppearance(
                fontSize: 24.0,
                isBold: false,
                color: .white,
                backgroundOpacity: 0.0,
                verticalMargin: 28.0,
                fontFamily: .system,
                outlineThickness: .medium,
                dropShadow: true
            )
        case .cinema:
            return SubtitleAppearance(
                fontSize: 24.0,
                isBold: false,
                color: .yellow,
                backgroundOpacity: 0.0,
                verticalMargin: 28.0,
                fontFamily: .system,
                outlineThickness: .medium,
                dropShadow: true
            )
        case .boxed:
            return SubtitleAppearance(
                fontSize: 22.0,
                isBold: false,
                color: .white,
                backgroundOpacity: 0.65,
                verticalMargin: 28.0,
                fontFamily: .system,
                outlineThickness: .thin,
                dropShadow: false
            )
        case .minimal:
            return SubtitleAppearance(
                fontSize: 24.0,
                isBold: false,
                color: .white,
                backgroundOpacity: 0.0,
                verticalMargin: 28.0,
                fontFamily: .rounded,
                outlineThickness: .none,
                dropShadow: true
            )
        }
    }

    public var backgroundColor: SubtitleBackgroundColor {
        switch self {
        case .boxed: return .translucentBlack
        case .classic, .cinema, .minimal: return .none
        }
    }

    public var outlineColor: SubtitleOutlineColor {
        switch self {
        case .minimal: return .none
        case .classic, .cinema, .boxed: return .black
        }
    }
}

public struct SubtitleCueSpan: Equatable, Hashable, Sendable {
    public let text: String
    public let isItalic: Bool
    public let isBold: Bool
    public let isUnderline: Bool
    public let isStrikethrough: Bool
    public let customColorHex: UInt32?
    public let relativeSizeScale: Double?

    public init(
        text: String,
        isItalic: Bool = false,
        isBold: Bool = false,
        isUnderline: Bool = false,
        isStrikethrough: Bool = false,
        customColorHex: UInt32? = nil,
        relativeSizeScale: Double? = nil
    ) {
        self.text = text
        self.isItalic = isItalic
        self.isBold = isBold
        self.isUnderline = isUnderline
        self.isStrikethrough = isStrikethrough
        self.customColorHex = customColorHex
        self.relativeSizeScale = relativeSizeScale
    }
}

public struct SubtitleCueLine: Equatable, Hashable, Sendable {
    public let spans: [SubtitleCueSpan]

    public var plainText: String {
        spans.map(\.text).joined()
    }
}

extension SubtitleCueLine {
    public init(plainText: String) {
        self.spans = [SubtitleCueSpan(text: plainText)]
    }
}

public enum SubtitleOutlineColor: String, CaseIterable, Codable, Identifiable, Hashable, Sendable {
    case black = "#000000"
    case darkGray = "#222222"
    case none = "#00000000"

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .black: return "Black"
        case .darkGray: return "Dark Gray"
        case .none: return "None"
        }
    }

    public var hexRGBA: UInt32 {
        switch self {
        case .black: return 0x000000FF
        case .darkGray: return 0x222222FF
        case .none: return 0x00000000
        }
    }
}

public enum AudioChannels: String, CaseIterable, Codable, Identifiable, Hashable, Sendable {
    case auto = "auto"
    case stereo = "stereo"
    case surround51 = "5.1"
    case surround71 = "7.1"

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .auto: return "Auto"
        case .stereo: return "Stereo"
        case .surround51: return "5.1"
        case .surround71: return "7.1"
        }
    }

    public var summary: String {
        switch self {
        case .auto: return "Match system audio layout"
        case .stereo: return "Downmix multichannel tracks to 2.0 stereo"
        case .surround51: return "Output 5.1 surround channels"
        case .surround71: return "Output 7.1 surround channels"
        }
    }
}

public enum WatchlistConstants {
    public static let watchLaterId = "watch_later"
    public static let followingId = "following"
    public static let favoritesId = "favorites"
    public static let customListNameMaxChars = 60
    public static let reservedListNames: Set<String> = [
        "watch later",
        "following",
        "favorites",
        "watched",
        "local files",
    ]

    public static func isBuiltinListId(_ id: String) -> Bool {
        id == watchLaterId || id == followingId || id == favoritesId
    }

    public static func listItemKey(listId: String, kind: String, id: String) -> String {
        "\(listId)|\(kind):\(id)"
    }

    public static func savedMetaKey(kind: String, id: String) -> String {
        "\(kind):\(id)"
    }
}

public struct CustomList: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public var name: String
    public var position: Int64
    public var updatedAtMs: Int64
    public var removed: Bool

    public init(
        id: String,
        name: String,
        position: Int64 = 0,
        updatedAtMs: Int64 = 0,
        removed: Bool = false
    ) {
        self.id = id
        self.name = name
        self.position = position
        self.updatedAtMs = updatedAtMs
        self.removed = removed
    }

    private enum CodingKeys: String, CodingKey {
        case id, name, position, updatedAtMs, removed
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.name = try c.decodeIfPresent(String.self, forKey: .name) ?? ""
        self.position = try c.decodeIfPresent(Int64.self, forKey: .position) ?? 0
        self.updatedAtMs = try c.decodeIfPresent(Int64.self, forKey: .updatedAtMs) ?? 0
        self.removed = try c.decodeIfPresent(Bool.self, forKey: .removed) ?? false
    }
}

public struct ListMembership: Codable, Hashable, Sendable {
    public let listId: String
    public let kind: String
    public let metaId: String
    public var addedAtMs: Int64
    public var updatedAtMs: Int64
    public var removed: Bool

    public init(
        listId: String,
        kind: String,
        metaId: String,
        addedAtMs: Int64 = 0,
        updatedAtMs: Int64 = 0,
        removed: Bool = false
    ) {
        self.listId = listId
        self.kind = kind
        self.metaId = metaId
        self.addedAtMs = addedAtMs
        self.updatedAtMs = updatedAtMs
        self.removed = removed
    }

    private enum CodingKeys: String, CodingKey {
        case listId, kind, metaId, addedAtMs, updatedAtMs, removed
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.listId = try c.decode(String.self, forKey: .listId)
        self.kind = try c.decode(String.self, forKey: .kind)
        self.metaId = try c.decode(String.self, forKey: .metaId)
        self.addedAtMs = try c.decodeIfPresent(Int64.self, forKey: .addedAtMs) ?? 0
        self.updatedAtMs = try c.decodeIfPresent(Int64.self, forKey: .updatedAtMs) ?? 0
        self.removed = try c.decodeIfPresent(Bool.self, forKey: .removed) ?? false
    }
}

public struct ReleaseNotificationState: Codable, Hashable, Sendable {
    public var kind: String
    public var metaId: String
    public var updatedAtMs: Int64
    public var removed: Bool

    public init(
        kind: String,
        metaId: String,
        updatedAtMs: Int64 = 0,
        removed: Bool = false
    ) {
        self.kind = kind
        self.metaId = metaId
        self.updatedAtMs = updatedAtMs
        self.removed = removed
    }

    private enum CodingKeys: String, CodingKey {
        case kind, metaId, updatedAtMs, removed
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.kind = try c.decode(String.self, forKey: .kind)
        self.metaId = try c.decode(String.self, forKey: .metaId)
        self.updatedAtMs = try c.decodeIfPresent(Int64.self, forKey: .updatedAtMs) ?? 0
        self.removed = try c.decodeIfPresent(Bool.self, forKey: .removed) ?? false
    }
}

public enum WatchLaterTransition: Equatable, Sendable {
    case none
    case removedCompletedMovie
    case movedSeriesToFollowing
}

public enum WatchlistViewSelection: Hashable, Sendable {
    case watchLater
    case following
    case favorites
    case watched
    case rated
    case custom(String)
    case localFiles
}

public enum CustomListError: LocalizedError, Equatable, Sendable {
    case emptyName
    case nameTooLong(Int)
    case controlCharacters
    case reservedName
    case duplicateName
    case builtinCannotBeRenamed
    case listNotFound

    public var errorDescription: String? {
        switch self {
        case .emptyName:
            return "List name cannot be empty."
        case .nameTooLong(let maxChars):
            return "List name must be at most \(maxChars) characters."
        case .controlCharacters:
            return "List name cannot contain control characters."
        case .reservedName:
            return "That name is reserved for a built-in list."
        case .duplicateName:
            return "A list with that name already exists."
        case .builtinCannotBeRenamed:
            return "Built-in lists cannot be renamed."
        case .listNotFound:
            return "List not found."
        }
    }
}

public enum LibrarySort: String, CaseIterable, Codable, Identifiable, Hashable, Sendable {
    case lastAdded
    case highestRated
    case lastRated
    case lastWatched
    case name
    case nameReverse
    case notWatched
    case watched

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .highestRated: return "Highest Rated"
        case .lastRated: return "Last Rated"
        case .lastAdded: return "Last Added"
        case .lastWatched: return "Last Watched"
        case .name: return "Name"
        case .nameReverse: return "Name Z–A"
        case .notWatched: return "Not Watched"
        case .watched: return "Watched"
        }
    }

    public var requiresWatchHistory: Bool {
        switch self {
        case .lastWatched, .notWatched, .watched: return true
        case .lastAdded, .name, .nameReverse, .highestRated, .lastRated: return false
        }
    }

    public var isWatchFilter: Bool {
        self == .watched || self == .notWatched
    }

    public static let watchedOptions: [LibrarySort] = [.lastWatched, .name, .nameReverse]

    public static func availableOptions(for view: WatchlistViewSelection) -> [LibrarySort] {
        switch view {
        case .watchLater:
            return [.lastAdded, .name, .nameReverse]
        case .watched:
            return watchedOptions
        case .rated:
            return [.highestRated, .lastRated, .name, .nameReverse]
        case .following, .favorites, .custom, .localFiles:
            return [.lastAdded, .lastWatched, .name, .nameReverse, .notWatched, .watched]
        }
    }

    public func resolved(for view: WatchlistViewSelection) -> LibrarySort {
        let options = Self.availableOptions(for: view)
        return options.contains(self) ? self : options[0]
    }
}

public struct SubtitleAppearance: Codable, Hashable, Sendable {
    public static let fontSizeRange: ClosedRange<Double> = 14.0...44.0
    public static let backgroundOpacityRange: ClosedRange<Double> = 0.0...0.85
    public static let verticalMarginRange: ClosedRange<Double> = 8.0...120.0

    public var fontSize: Double {
        didSet {
            let clamped = Self.clamp(fontSize, to: Self.fontSizeRange, fallback: 24.0)
            if fontSize != clamped {
                fontSize = clamped
            }
        }
    }

    public var isBold: Bool
    public var color: SubtitleColorPreset

    public var backgroundOpacity: Double {
        didSet {
            let clamped = Self.clamp(backgroundOpacity, to: Self.backgroundOpacityRange, fallback: 0.0)
            if backgroundOpacity != clamped {
                backgroundOpacity = clamped
            }
        }
    }

    public var verticalMargin: Double {
        didSet {
            let clamped = Self.clamp(verticalMargin, to: Self.verticalMarginRange, fallback: 28.0)
            if verticalMargin != clamped {
                verticalMargin = clamped
            }
        }
    }

    public var fontFamily: SubtitleFontFamily
    public var outlineThickness: SubtitleOutlineThickness
    public var dropShadow: Bool

    public init(
        fontSize: Double = 24.0,
        isBold: Bool = false,
        color: SubtitleColorPreset = .white,
        backgroundOpacity: Double = 0.0,
        verticalMargin: Double = 28.0,
        fontFamily: SubtitleFontFamily = .system,
        outlineThickness: SubtitleOutlineThickness = .medium,
        dropShadow: Bool = true
    ) {
        self.fontSize = Self.clamp(fontSize, to: Self.fontSizeRange, fallback: 24.0)
        self.isBold = isBold
        self.color = color
        self.backgroundOpacity = Self.clamp(backgroundOpacity, to: Self.backgroundOpacityRange, fallback: 0.0)
        self.verticalMargin = Self.clamp(verticalMargin, to: Self.verticalMarginRange, fallback: 28.0)
        self.fontFamily = fontFamily
        self.outlineThickness = outlineThickness
        self.dropShadow = dropShadow
    }

    private enum CodingKeys: String, CodingKey {
        case fontSize, isBold, color, backgroundOpacity, verticalMargin
        case fontFamily, outlineThickness, dropShadow
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let rawFontSize = try c.decodeIfPresent(Double.self, forKey: .fontSize) ?? 24.0
        let rawOpacity = try c.decodeIfPresent(Double.self, forKey: .backgroundOpacity) ?? 0.0
        let rawMargin = try c.decodeIfPresent(Double.self, forKey: .verticalMargin) ?? 28.0
        self.fontSize = Self.clamp(rawFontSize, to: Self.fontSizeRange, fallback: 24.0)
        self.isBold = try c.decodeIfPresent(Bool.self, forKey: .isBold) ?? false
        self.color = try c.decodeIfPresent(SubtitleColorPreset.self, forKey: .color) ?? .white
        self.backgroundOpacity = Self.clamp(rawOpacity, to: Self.backgroundOpacityRange, fallback: 0.0)
        self.verticalMargin = Self.clamp(rawMargin, to: Self.verticalMarginRange, fallback: 28.0)
        self.fontFamily = try c.decodeIfPresent(SubtitleFontFamily.self, forKey: .fontFamily) ?? .system
        self.outlineThickness = try c.decodeIfPresent(SubtitleOutlineThickness.self, forKey: .outlineThickness) ?? .medium
        self.dropShadow = try c.decodeIfPresent(Bool.self, forKey: .dropShadow) ?? true
    }

    private static func clamp(_ value: Double, to range: ClosedRange<Double>, fallback: Double) -> Double {
        guard !value.isNaN else { return fallback }
        return min(max(value, range.lowerBound), range.upperBound)
    }
}

public enum HDRMode: String, Codable, CaseIterable, Identifiable, Sendable {
    case auto
    case passthrough
    case toneMapSDR

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .auto: return "Auto (EDR)"
        case .passthrough: return "HDR Passthrough"
        case .toneMapSDR: return "Bright Tone-Map"
        }
    }

    public var summary: String {
        switch self {
        case .auto: return "Native Apple HDR / EDR on OLED, auto tone-map on SDR"
        case .passthrough: return "Always send HDR/Dolby Vision colorspace to display"
        case .toneMapSDR: return "Tone-map HDR to high-brightness SDR curve"
        }
    }
}

public enum VideoFillMode: String, Codable, CaseIterable, Identifiable, Sendable {
    case fit
    case fill

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .fit: return "Fit"
        case .fill: return "Fill"
        }
    }
}

public struct PlayerTrack: Identifiable, Hashable, Sendable {
    public enum Kind: String, Hashable, Sendable {
        case audio
        case sub
    }

    public let id: Int
    public let kind: Kind
    public let title: String
    public let language: String
    public let codec: String
    public let isExternal: Bool
    public let isSelected: Bool

    public var displayName: String {
        let cleanTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanLang = Self.formatLanguage(language)
        if cleanTitle.isEmpty && cleanLang.isEmpty {
            return "Track \(id)"
        }
        if cleanTitle.isEmpty {
            return cleanLang
        }
        if cleanLang.isEmpty || cleanTitle.localizedCaseInsensitiveContains(cleanLang) {
            return cleanTitle
        }
        return "\(cleanTitle) (\(cleanLang))"
    }

    private static let languageMap: [String: String] = [
        "en": "English", "eng": "English",
        "es": "Spanish", "spa": "Spanish",
        "fr": "French", "fra": "French", "fre": "French",
        "de": "German", "deu": "German", "ger": "German",
        "ja": "Japanese", "jpn": "Japanese",
        "pt": "Portuguese", "por": "Portuguese",
        "it": "Italian", "ita": "Italian",
        "ko": "Korean", "kor": "Korean",
        "zh": "Chinese", "zho": "Chinese", "chi": "Chinese",
        "ru": "Russian", "rus": "Russian",
        "ar": "Arabic", "ara": "Arabic",
        "hi": "Hindi", "hin": "Hindi",
        "nl": "Dutch", "nld": "Dutch", "dut": "Dutch",
        "pl": "Polish", "pol": "Polish",
        "tr": "Turkish", "tur": "Turkish",
        "sv": "Swedish", "swe": "Swedish"
    ]

    public static func formatLanguage(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "" }
        let base = trimmed.split(whereSeparator: { $0 == "-" || $0 == "_" }).first.map(String.init)?.lowercased() ?? trimmed.lowercased()
        if let full = Self.languageMap[base] {
            return full
        }
        return trimmed.count <= 3 ? trimmed.uppercased() : trimmed.capitalized
    }

    public init(
        id: Int,
        kind: Kind,
        title: String = "",
        language: String = "",
        codec: String = "",
        isExternal: Bool = false,
        isSelected: Bool = false
    ) {
        self.id = id
        self.kind = kind
        self.title = title
        self.language = language
        self.codec = codec
        self.isExternal = isExternal
        self.isSelected = isSelected
    }
}

public struct PlayerTelemetry: Equatable, Sendable {
    public var width: Int = 0
    public var height: Int = 0
    public var videoCodec: String = ""
    public var audioCodec: String = ""
    public var hwdec: String = ""
    public var pixelFormat: String = ""
    public var primaries: String = ""
    public var gamma: String = ""
    public var sigPeak: Double = 1.0
    public var fps: Double = 0
    public var droppedFrames: Int = 0
    public var cacheSeconds: Double = 0
    public var hdrActive: Bool = false
    public var edrHeadroom: Double = 1.0

    public var resolutionLabel: String {
        guard width > 0 && height > 0 else { return "—" }
        return "\(width)×\(height)"
    }

    public var qualityBadge: String? {
        if height >= 2100 || width >= 3800 { return "4K" }
        if height >= 1000 || width >= 1900 { return "1080p" }
        if height >= 700 || width >= 1200 { return "720p" }
        if height > 0 { return "\(height)p" }
        return nil
    }

    public var isHDRSource: Bool {
        let g = gamma.lowercased()
        return sigPeak > 1.05 || g == "pq" || g == "hlg" || g == "st2084"
    }

    public var colorSpaceSummary: String {
        if primaries.isEmpty && gamma.isEmpty { return "SDR" }
        let p = primaries.isEmpty ? "—" : primaries.uppercased()
        let g = gamma.isEmpty ? "—" : gamma.uppercased()
        if isHDRSource {
            return hdrActive ? "\(p)/\(g) · EDR" : "\(p)/\(g) · Tone-Mapped"
        }
        return "\(p)/\(g)"
    }

    public init() {}
}

public struct ProfileData: Codable, Equatable, Sendable {
    public var addons: [Addon]
    public var library: [MediaMeta]
    public var history: [WatchHistoryEntry]
    public var preferredPlayer: PreferredPlayer
    public var seekIntervalSeconds: Int
    public var hdrMode: HDRMode
    public var videoFillMode: VideoFillMode
    public var subtitleAppearance: SubtitleAppearance
    public var rememberedSeasons: [String: Int]
    public var syncServerURL: String
    public var syncToken: String?
    public var syncEmail: String?
    public var syncAccountId: String?
    public var ratings: [String: SyncRatingRecord] = [:]
    public var ratingsBackfilled = false
    public var syncCursor: Int64
    public var themeId: String
    public var interfaceLanguage: String
    public var spotlightAutoplay: Bool
    public var showSpotlight: Bool
    public var blurUnwatched: Bool
    public var showPlayerClock: Bool
    public var showPlayerStats: Bool
    public var skipSegmentsEnabled: Bool
    public var backgroundPlayEnabled: Bool
    public var autoplayNextEpisode: Bool
    public var nextVideoCountdownSecs: Int
    public var defaultPlaybackSpeed: Double
    public var primaryAudioLanguage: String
    public var secondaryAudioLanguage: String
    public var primarySubLanguage: String
    public var secondarySubLanguage: String
    public var assStyling: Bool
    public var audioChannels: AudioChannels
    public var subtitleBackgroundColor: SubtitleBackgroundColor
    public var subtitleOutlineColor: SubtitleOutlineColor
    public var searchHistory: [String]
    public var episodeNotifications: Set<String>
    public var notifiedEpisodes: Set<String>
    public var releaseNotifications: Set<String>
    public var notifiedReleases: Set<String>
    public var releaseNotificationStates: [String: ReleaseNotificationState]
    public var libraryUpdatedAtMs: [String: Int64]
    public var libraryRemovedAtMs: [String: Int64]
    public var customLists: [CustomList]
    public var listItems: [String: ListMembership]
    public var savedMetas: [String: MediaMeta]
    public var localFiles: [MediaMeta]
    public var libraryMigratedV2: Bool
    public var lastSyncedAtMs: Int64?
    public var syncDirtyInitialized: Bool
    public var syncDirty: SyncDirtyState

    public init(
        addons: [Addon] = [],
        library: [MediaMeta] = [],
        history: [WatchHistoryEntry] = [],
        preferredPlayer: PreferredPlayer = .inApp,
        seekIntervalSeconds: Int = 10,
        hdrMode: HDRMode = .auto,
        videoFillMode: VideoFillMode = .fit,
        syncServerURL: String = "https://lumenfin-sync.juanix.workers.dev",
        syncToken: String? = nil,
        syncEmail: String? = nil,
        syncAccountId: String? = nil,
        ratings: [String: SyncRatingRecord] = [:],
        ratingsBackfilled: Bool = false,
        syncCursor: Int64 = 0,
        subtitleAppearance: SubtitleAppearance = SubtitleAppearance(),
        rememberedSeasons: [String: Int] = [:],
        themeId: String = "monochrome",
        interfaceLanguage: String = "en",
        spotlightAutoplay: Bool = true,
        showSpotlight: Bool = true,
        blurUnwatched: Bool = false,
        showPlayerClock: Bool = false,
        showPlayerStats: Bool = false,
        skipSegmentsEnabled: Bool = true,
        backgroundPlayEnabled: Bool = true,
        autoplayNextEpisode: Bool = true,
        nextVideoCountdownSecs: Int = 10,
        defaultPlaybackSpeed: Double = 1.0,
        primaryAudioLanguage: String = "eng",
        secondaryAudioLanguage: String = "",
        primarySubLanguage: String = "eng",
        secondarySubLanguage: String = "",
        assStyling: Bool = true,
        audioChannels: AudioChannels = .auto,
        subtitleBackgroundColor: SubtitleBackgroundColor = .none,
        subtitleOutlineColor: SubtitleOutlineColor = .black,
        searchHistory: [String] = [],
        episodeNotifications: Set<String> = [],
        notifiedEpisodes: Set<String> = [],
        releaseNotifications: Set<String> = [],
        notifiedReleases: Set<String> = [],
        releaseNotificationStates: [String: ReleaseNotificationState] = [:],
        libraryUpdatedAtMs: [String: Int64] = [:],
        libraryRemovedAtMs: [String: Int64] = [:],
        customLists: [CustomList] = [],
        listItems: [String: ListMembership] = [:],
        savedMetas: [String: MediaMeta] = [:],
        localFiles: [MediaMeta] = [],
        libraryMigratedV2: Bool = true,
        lastSyncedAtMs: Int64? = nil,
        syncDirtyInitialized: Bool = false,
        syncDirty: SyncDirtyState = SyncDirtyState()
    ) {
        self.addons = addons
        self.library = library
        self.history = history
        self.preferredPlayer = preferredPlayer
        self.seekIntervalSeconds = seekIntervalSeconds
        self.hdrMode = hdrMode
        self.videoFillMode = videoFillMode
        self.subtitleAppearance = subtitleAppearance
        self.rememberedSeasons = rememberedSeasons
        self.syncServerURL = syncServerURL
        self.syncToken = syncToken
        self.syncEmail = syncEmail
        self.syncAccountId = syncAccountId
        self.ratings = ratings
        self.ratingsBackfilled = ratingsBackfilled
        self.syncCursor = syncCursor
        self.themeId = themeId
        self.interfaceLanguage = interfaceLanguage
        self.spotlightAutoplay = spotlightAutoplay
        self.showSpotlight = showSpotlight
        self.blurUnwatched = blurUnwatched
        self.showPlayerClock = showPlayerClock
        self.showPlayerStats = showPlayerStats
        self.skipSegmentsEnabled = skipSegmentsEnabled
        self.backgroundPlayEnabled = backgroundPlayEnabled
        self.autoplayNextEpisode = autoplayNextEpisode
        self.nextVideoCountdownSecs = nextVideoCountdownSecs
        self.defaultPlaybackSpeed = defaultPlaybackSpeed
        self.primaryAudioLanguage = primaryAudioLanguage
        self.secondaryAudioLanguage = secondaryAudioLanguage
        self.primarySubLanguage = primarySubLanguage
        self.secondarySubLanguage = secondarySubLanguage
        self.assStyling = assStyling
        self.audioChannels = audioChannels
        self.subtitleBackgroundColor = subtitleBackgroundColor
        self.subtitleOutlineColor = subtitleOutlineColor
        self.searchHistory = searchHistory
        self.episodeNotifications = episodeNotifications
        self.notifiedEpisodes = notifiedEpisodes
        self.releaseNotifications = releaseNotifications
        self.notifiedReleases = notifiedReleases
        self.releaseNotificationStates = releaseNotificationStates
        self.libraryUpdatedAtMs = libraryUpdatedAtMs
        self.libraryRemovedAtMs = libraryRemovedAtMs
        self.customLists = customLists
        self.listItems = listItems
        self.savedMetas = savedMetas
        self.localFiles = localFiles
        self.libraryMigratedV2 = libraryMigratedV2
        self.lastSyncedAtMs = lastSyncedAtMs
        self.syncDirtyInitialized = syncDirtyInitialized
        self.syncDirty = syncDirty
    }

    private enum CodingKeys: String, CodingKey {
        case addons, library, history, preferredPlayer
        case seekIntervalSeconds, hdrMode, videoFillMode
        case subtitleAppearance, rememberedSeasons
        case ratings, ratingsBackfilled
        case syncServerURL, syncToken, syncEmail, syncAccountId, syncCursor
        case themeId, interfaceLanguage, spotlightAutoplay, showSpotlight, blurUnwatched
        case showPlayerClock, showPlayerStats, skipSegmentsEnabled, backgroundPlayEnabled, autoplayNextEpisode, nextVideoCountdownSecs
        case defaultPlaybackSpeed, primaryAudioLanguage, secondaryAudioLanguage
        case primarySubLanguage, secondarySubLanguage, assStyling, audioChannels
        case subtitleBackgroundColor, subtitleOutlineColor, searchHistory
        case episodeNotifications, notifiedEpisodes
        case releaseNotifications, notifiedReleases, releaseNotificationStates
        case libraryUpdatedAtMs, libraryRemovedAtMs
        case customLists, listItems, savedMetas, localFiles, libraryMigratedV2
        case lastSyncedAtMs, syncDirtyInitialized, syncDirty
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.addons = try c.decodeIfPresent([Addon].self, forKey: .addons) ?? []
        self.library = try c.decodeIfPresent([MediaMeta].self, forKey: .library) ?? []
        self.history = try c.decodeIfPresent([WatchHistoryEntry].self, forKey: .history) ?? []
        self.preferredPlayer = try c.decodeIfPresent(PreferredPlayer.self, forKey: .preferredPlayer) ?? .inApp
        self.seekIntervalSeconds = try c.decodeIfPresent(Int.self, forKey: .seekIntervalSeconds) ?? 10
        self.hdrMode = try c.decodeIfPresent(HDRMode.self, forKey: .hdrMode) ?? .auto
        self.videoFillMode = try c.decodeIfPresent(VideoFillMode.self, forKey: .videoFillMode) ?? .fit
        self.subtitleAppearance = try c.decodeIfPresent(SubtitleAppearance.self, forKey: .subtitleAppearance) ?? SubtitleAppearance()
        self.rememberedSeasons = try c.decodeIfPresent([String: Int].self, forKey: .rememberedSeasons) ?? [:]
        self.syncServerURL = try c.decodeIfPresent(String.self, forKey: .syncServerURL) ?? "https://lumenfin-sync.juanix.workers.dev"
        self.syncToken = try c.decodeIfPresent(String.self, forKey: .syncToken)
        self.syncEmail = try c.decodeIfPresent(String.self, forKey: .syncEmail)
        self.syncAccountId = try c.decodeIfPresent(String.self, forKey: .syncAccountId)
        ratings = try c.decodeIfPresent([String: SyncRatingRecord].self, forKey: .ratings) ?? [:]
        ratingsBackfilled = try c.decodeIfPresent(Bool.self, forKey: .ratingsBackfilled) ?? false
        self.syncCursor = try c.decodeIfPresent(Int64.self, forKey: .syncCursor) ?? 0
        self.themeId = try c.decodeIfPresent(String.self, forKey: .themeId) ?? "monochrome"
        self.interfaceLanguage = try c.decodeIfPresent(String.self, forKey: .interfaceLanguage) ?? "en"
        self.spotlightAutoplay = try c.decodeIfPresent(Bool.self, forKey: .spotlightAutoplay) ?? true
        self.showSpotlight = try c.decodeIfPresent(Bool.self, forKey: .showSpotlight) ?? true
        self.blurUnwatched = try c.decodeIfPresent(Bool.self, forKey: .blurUnwatched) ?? false
        self.showPlayerClock = try c.decodeIfPresent(Bool.self, forKey: .showPlayerClock) ?? false
        self.showPlayerStats = try c.decodeIfPresent(Bool.self, forKey: .showPlayerStats) ?? false
        self.skipSegmentsEnabled = try c.decodeIfPresent(Bool.self, forKey: .skipSegmentsEnabled) ?? true
        self.backgroundPlayEnabled = try c.decodeIfPresent(Bool.self, forKey: .backgroundPlayEnabled) ?? true
        self.autoplayNextEpisode = try c.decodeIfPresent(Bool.self, forKey: .autoplayNextEpisode) ?? true
        self.nextVideoCountdownSecs = try c.decodeIfPresent(Int.self, forKey: .nextVideoCountdownSecs) ?? 10
        self.defaultPlaybackSpeed = try c.decodeIfPresent(Double.self, forKey: .defaultPlaybackSpeed) ?? 1.0
        self.primaryAudioLanguage = try c.decodeIfPresent(String.self, forKey: .primaryAudioLanguage) ?? "eng"
        self.secondaryAudioLanguage = try c.decodeIfPresent(String.self, forKey: .secondaryAudioLanguage) ?? ""
        self.primarySubLanguage = try c.decodeIfPresent(String.self, forKey: .primarySubLanguage) ?? "eng"
        self.secondarySubLanguage = try c.decodeIfPresent(String.self, forKey: .secondarySubLanguage) ?? ""
        self.assStyling = try c.decodeIfPresent(Bool.self, forKey: .assStyling) ?? true
        self.audioChannels = try c.decodeIfPresent(AudioChannels.self, forKey: .audioChannels) ?? .auto
        self.subtitleBackgroundColor = try c.decodeIfPresent(SubtitleBackgroundColor.self, forKey: .subtitleBackgroundColor) ?? .none
        self.subtitleOutlineColor = try c.decodeIfPresent(SubtitleOutlineColor.self, forKey: .subtitleOutlineColor) ?? .black
        self.searchHistory = try c.decodeIfPresent([String].self, forKey: .searchHistory) ?? []
        self.episodeNotifications = try c.decodeIfPresent(Set<String>.self, forKey: .episodeNotifications) ?? []
        self.notifiedEpisodes = try c.decodeIfPresent(Set<String>.self, forKey: .notifiedEpisodes) ?? []
        self.releaseNotifications = try c.decodeIfPresent(Set<String>.self, forKey: .releaseNotifications) ?? []
        self.notifiedReleases = try c.decodeIfPresent(Set<String>.self, forKey: .notifiedReleases) ?? []
        self.releaseNotificationStates = try c.decodeIfPresent([String: ReleaseNotificationState].self, forKey: .releaseNotificationStates) ?? [:]
        self.libraryUpdatedAtMs = try c.decodeIfPresent([String: Int64].self, forKey: .libraryUpdatedAtMs) ?? [:]
        self.libraryRemovedAtMs = try c.decodeIfPresent([String: Int64].self, forKey: .libraryRemovedAtMs) ?? [:]
        self.customLists = try c.decodeIfPresent([CustomList].self, forKey: .customLists) ?? []
        self.listItems = try c.decodeIfPresent([String: ListMembership].self, forKey: .listItems) ?? [:]
        self.savedMetas = try c.decodeIfPresent([String: MediaMeta].self, forKey: .savedMetas) ?? [:]
        self.localFiles = try c.decodeIfPresent([MediaMeta].self, forKey: .localFiles) ?? []
        self.libraryMigratedV2 = try c.decodeIfPresent(Bool.self, forKey: .libraryMigratedV2) ?? false
        self.lastSyncedAtMs = try c.decodeIfPresent(Int64.self, forKey: .lastSyncedAtMs)
        self.syncDirtyInitialized = try c.decodeIfPresent(Bool.self, forKey: .syncDirtyInitialized) ?? false
        self.syncDirty = try c.decodeIfPresent(SyncDirtyState.self, forKey: .syncDirty) ?? SyncDirtyState()
    }
}

public struct StoredProfile: Codable, Sendable, Identifiable, Equatable {
    public var id: ProfileId { meta.id }
    public var meta: ProfileMeta
    public var data: ProfileData

    public init(meta: ProfileMeta, data: ProfileData = ProfileData()) {
        self.meta = meta
        self.data = data
    }
}

public struct MultiProfileStoreData: Codable, Sendable, Equatable {
    public var activeProfileId: ProfileId
    public var profiles: [StoredProfile]
    public var themeId: String
    public var interfaceLanguage: String
    public var spotlightAutoplay: Bool

    public init(
        activeProfileId: ProfileId = .main,
        profiles: [StoredProfile] = [StoredProfile(meta: .mainDefault())],
        themeId: String = "monochrome",
        interfaceLanguage: String = "en",
        spotlightAutoplay: Bool = true
    ) {
        self.activeProfileId = activeProfileId
        self.profiles = profiles
        self.themeId = themeId
        self.interfaceLanguage = interfaceLanguage
        self.spotlightAutoplay = spotlightAutoplay
    }

    private enum CodingKeys: String, CodingKey {
        case activeProfileId, profiles, themeId, interfaceLanguage, spotlightAutoplay
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.activeProfileId = try c.decode(ProfileId.self, forKey: .activeProfileId)
        self.profiles = try c.decode([StoredProfile].self, forKey: .profiles)
        self.themeId = try c.decodeIfPresent(String.self, forKey: .themeId) ?? "monochrome"
        self.interfaceLanguage = try c.decodeIfPresent(String.self, forKey: .interfaceLanguage) ?? "en"
        self.spotlightAutoplay = try c.decodeIfPresent(Bool.self, forKey: .spotlightAutoplay) ?? true
    }
}

public struct CatalogRail: Identifiable, Hashable, Sendable {
    public let id: String
    public let title: String
    public let kind: String
    public let items: [MediaMeta]
    public let addonURL: URL?
    public let catalogId: String?

    public init(
        id: String,
        title: String,
        kind: String,
        items: [MediaMeta],
        addonURL: URL? = nil,
        catalogId: String? = nil
    ) {
        self.id = id
        self.title = title
        self.kind = kind
        self.items = items
        self.addonURL = addonURL
        self.catalogId = catalogId
    }
}

public struct DiscoverCatalogOption: Identifiable, Hashable, Sendable {
    public var id: String { "\(addon.url.absoluteString)::\(catalog.kind)::\(catalog.id)" }
    public let addon: Addon
    public let catalog: AddonCatalog
    public var displayTitle: String

    public init(addon: Addon, catalog: AddonCatalog, displayTitle: String? = nil) {
        self.addon = addon
        self.catalog = catalog
        if let displayTitle, !displayTitle.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            self.displayTitle = displayTitle
        } else {
            let trimmedName = catalog.name.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmedName.isEmpty {
                self.displayTitle = "\(catalog.id) · \(addon.name)"
            } else if trimmedName.caseInsensitiveCompare(catalog.kind) == .orderedSame {
                self.displayTitle = "\(addon.name) · \(trimmedName.capitalized)"
            } else {
                self.displayTitle = trimmedName
            }
        }
    }
}

public struct PlaybackSession: Identifiable, Hashable, Sendable {
    public let id: UUID
    public let meta: MediaMeta
    public let episode: VideoEpisode?
    public let stream: StreamSource
    public let resumeSeconds: Double

    public var videoId: String {
        episode?.id ?? meta.primaryVideoId
    }

    public var displayTitle: String {
        if let episode {
            let code = episode.shortCode
            return code.isEmpty ? "\(meta.name) · \(episode.title)" : "\(meta.name) · \(code)"
        }
        return meta.name
    }

    public init(
        id: UUID = UUID(),
        meta: MediaMeta,
        episode: VideoEpisode? = nil,
        stream: StreamSource,
        resumeSeconds: Double = 0
    ) {
        self.id = id
        self.meta = meta
        self.episode = episode
        self.stream = stream
        self.resumeSeconds = resumeSeconds
    }
}

public enum AppTab: String, CaseIterable, Identifiable, Sendable {
    case home
    case discover
    case library
    case calendar
    case search
    case addons

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .home: return "Board"
        case .discover: return "Discover"
        case .library: return "Watchlist"
        case .calendar: return "Calendar"
        case .search: return "Search"
        case .addons: return "Settings"
        }
    }

    @MainActor
    public var localizedTitle: String {
        switch self {
        case .home: return L10n.tr(.navBoard)
        case .discover: return L10n.tr(.navDiscover)
        case .library: return L10n.tr(.navLibrary)
        case .calendar: return L10n.tr(.navCalendar)
        case .search: return L10n.tr(.navSearch)
        case .addons: return L10n.tr(.navSettings)
        }
    }
}
