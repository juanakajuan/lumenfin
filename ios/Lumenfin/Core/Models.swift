import Foundation

public struct AddonResource: Codable, Hashable, Sendable {
    public let name: String
    public let types: [String]
    public let prefixes: [String]

    public init(name: String, types: [String], prefixes: [String]) {
        self.name = name
        self.types = types
        self.prefixes = prefixes
    }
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
        thumbnail: URL? = nil
    ) {
        self.id = id
        self.title = title
        self.season = season
        self.episode = episode
        self.released = released
        self.description = description
        self.thumbnail = thumbnail
    }
}

public struct MediaMeta: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public let kind: String
    public let name: String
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
    public let directors: [String]
    public let writers: [String]
    public let awards: String?
    public let trailer: URL?

    public var primaryVideoId: String {
        defaultVideo ?? id
    }

    public var isSeries: Bool {
        kind == "series" || videos.contains { $0.season > 0 || $0.episode > 0 }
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

    public init(
        id: String,
        kind: String,
        name: String,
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
        directors: [String] = [],
        posterShape: String? = nil,
        writers: [String] = [],
        awards: String? = nil,
        trailer: URL? = nil
    ) {
        self.id = id
        self.kind = kind
        self.name = name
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
        self.directors = directors
        self.writers = writers
        self.awards = awards
        self.trailer = trailer
    }

    private enum CodingKeys: String, CodingKey {
        case id, kind, name, poster, background, logo, posterShape
        case description, year, rating, genres, videos, defaultVideo
        case runtime, cast, directors, writers, awards, trailer
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decode(String.self, forKey: .id)
        self.kind = try c.decode(String.self, forKey: .kind)
        self.name = try c.decode(String.self, forKey: .name)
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
        self.directors = try c.decodeIfPresent([String].self, forKey: .directors) ?? []
        self.writers = try c.decodeIfPresent([String].self, forKey: .writers) ?? []
        self.awards = try c.decodeIfPresent(String.self, forKey: .awards)
        self.trailer = try c.decodeIfPresent(URL.self, forKey: .trailer)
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
    public let required: Bool

    public init(
        id: String? = nil,
        name: String,
        version: String? = nil,
        description: String = "",
        logo: URL? = nil,
        types: [String] = [],
        manifestURL: URL,
        configureURL: URL? = nil,
        required: Bool = false
    ) {
        self.id = id ?? manifestURL.absoluteString
        self.name = name
        self.version = version
        self.description = description
        self.logo = logo
        self.types = types
        self.manifestURL = manifestURL
        self.configureURL = configureURL
        self.required = required
    }
}

public struct SubtitleTrack: Codable, Hashable, Identifiable, Sendable {
    public var id: String { "\(lang)::\(url.absoluteString)" }
    public let lang: String
    public let url: URL

    public init(lang: String, url: URL) {
        self.lang = lang
        self.url = url
    }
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
    public let headers: [String: String]
    public let subtitles: [SubtitleTrack]
    public let providerURL: URL?

    public func canContinue(group: String?) -> Bool {
        guard !external, let group, !group.isEmpty else {
            return false
        }
        return bingeGroup == group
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
    public var season: Int?
    public var episode: Int?
    public var positionSeconds: Double
    public var durationSeconds: Double
    public var watched: Bool
    public var timesWatched: Int
    public var updatedAt: Date
    public var bingeGroup: String?
    public var lastStream: SavedStream?

    public var progress: Double {
        guard durationSeconds > 1 else { return 0 }
        return min(max(positionSeconds / durationSeconds, 0), 1)
    }

    /// Explicit watched flag only — never derived from percentage thresholds.
    public var isCompleted: Bool {
        watched
    }

    public var subtitleLabel: String {
        if let season, let episode, season > 0 || episode > 0 {
            let code = String(format: "S%02dE%02d", season, episode)
            if let episodeTitle, !episodeTitle.isEmpty {
                return "\(code) · \(episodeTitle)"
            }
            return code
        }
        return meta.year ?? meta.kind.capitalized
    }

    public init(
        meta: MediaMeta,
        videoId: String,
        episodeTitle: String? = nil,
        season: Int? = nil,
        episode: Int? = nil,
        positionSeconds: Double = 0,
        durationSeconds: Double = 0,
        watched: Bool = false,
        timesWatched: Int = 0,
        updatedAt: Date = Date(),
        bingeGroup: String? = nil,
        lastStream: SavedStream? = nil
    ) {
        self.meta = meta
        self.videoId = videoId
        self.episodeTitle = episodeTitle
        self.season = season
        self.episode = episode
        self.positionSeconds = positionSeconds
        self.durationSeconds = durationSeconds
        self.watched = watched
        self.timesWatched = timesWatched
        self.updatedAt = updatedAt
        self.bingeGroup = bingeGroup
        self.lastStream = lastStream
    }

    private enum CodingKeys: String, CodingKey {
        case meta, videoId, episodeTitle, season, episode, positionSeconds, durationSeconds, watched, timesWatched, updatedAt, bingeGroup, lastStream
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.meta = try c.decode(MediaMeta.self, forKey: .meta)
        self.videoId = try c.decode(String.self, forKey: .videoId)
        self.episodeTitle = try c.decodeIfPresent(String.self, forKey: .episodeTitle)
        self.season = try c.decodeIfPresent(Int.self, forKey: .season)
        self.episode = try c.decodeIfPresent(Int.self, forKey: .episode)
        self.positionSeconds = try c.decodeIfPresent(Double.self, forKey: .positionSeconds) ?? 0
        self.durationSeconds = try c.decodeIfPresent(Double.self, forKey: .durationSeconds) ?? 0
        self.watched = try c.decodeIfPresent(Bool.self, forKey: .watched) ?? false
        self.timesWatched = try c.decodeIfPresent(Int.self, forKey: .timesWatched) ?? 0
        self.updatedAt = try c.decodeIfPresent(Date.self, forKey: .updatedAt) ?? Date()
        self.bingeGroup = try c.decodeIfPresent(String.self, forKey: .bingeGroup)
        self.lastStream = try c.decodeIfPresent(SavedStream.self, forKey: .lastStream)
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
        case .inApp: return "Lumenfin Player"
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

public enum InternalPlayerEngine: String, Codable, CaseIterable, Identifiable, Hashable, Sendable {
    case ksPlayer
    case avPlayer

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .ksPlayer: return "KSPlayer"
        case .avPlayer: return "Apple AVPlayer"
        }
    }

    public var subtitle: String {
        switch self {
        case .ksPlayer: return "Stremio default · MKV · Native HDR & PiP"
        case .avPlayer: return "Native HLS/MP4 · Auto-fallback to KSPlayer"
        }
    }

    public var badge: String {
        switch self {
        case .ksPlayer: return "Default"
        case .avPlayer: return "Native"
        }
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        let raw = (try? container.decode(String.self)) ?? Self.ksPlayer.rawValue
        self = InternalPlayerEngine(rawValue: raw) ?? .ksPlayer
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

    public var hexString: String {
        switch self {
        case .white: return "#FFFFFF"
        case .yellow: return "#F6D32D"
        case .cyan: return "#5CE1E6"
        case .green: return "#57E389"
        case .silver: return "#E0E0E0"
        }
    }
}

public typealias SubtitleTextColor = SubtitleColorPreset

public enum SubtitleBackgroundColor: String, CaseIterable, Codable, Identifiable, Hashable, Sendable {
    case translucentBlack = "#000000B3"
    case none = "#00000000"
    case solidBlack = "#000000FF"
    case charcoal = "#151515CC"

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .translucentBlack: return "Semi-Black"
        case .none: return "None"
        case .solidBlack: return "Solid Black"
        case .charcoal: return "Charcoal"
        }
    }

    public var hexRGBA: UInt32 {
        switch self {
        case .translucentBlack: return 0x000000B3
        case .none: return 0x00000000
        case .solidBlack: return 0x000000FF
        case .charcoal: return 0x151515CC
        }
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

public enum LibrarySort: String, CaseIterable, Codable, Identifiable, Hashable, Sendable {
    case lastWatched
    case name
    case nameReverse
    case timesWatched
    case notWatched
    case watched
    case lastAdded

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .lastWatched: return "Last Watched"
        case .name: return "Name"
        case .nameReverse: return "Name Z–A"
        case .timesWatched: return "Times Watched"
        case .notWatched: return "Not Watched"
        case .watched: return "Watched"
        case .lastAdded: return "Last Added"
        }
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
            let clamped = Self.clamp(backgroundOpacity, to: Self.backgroundOpacityRange, fallback: 0.45)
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

    public init(
        fontSize: Double = 24.0,
        isBold: Bool = false,
        color: SubtitleColorPreset = .white,
        backgroundOpacity: Double = 0.45,
        verticalMargin: Double = 28.0
    ) {
        self.fontSize = Self.clamp(fontSize, to: Self.fontSizeRange, fallback: 24.0)
        self.isBold = isBold
        self.color = color
        self.backgroundOpacity = Self.clamp(backgroundOpacity, to: Self.backgroundOpacityRange, fallback: 0.45)
        self.verticalMargin = Self.clamp(verticalMargin, to: Self.verticalMarginRange, fallback: 28.0)
    }

    private enum CodingKeys: String, CodingKey {
        case fontSize, isBold, color, backgroundOpacity, verticalMargin
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let rawFontSize = try c.decodeIfPresent(Double.self, forKey: .fontSize) ?? 24.0
        let rawOpacity = try c.decodeIfPresent(Double.self, forKey: .backgroundOpacity) ?? 0.45
        let rawMargin = try c.decodeIfPresent(Double.self, forKey: .verticalMargin) ?? 28.0
        self.fontSize = Self.clamp(rawFontSize, to: Self.fontSizeRange, fallback: 24.0)
        self.isBold = try c.decodeIfPresent(Bool.self, forKey: .isBold) ?? false
        self.color = try c.decodeIfPresent(SubtitleColorPreset.self, forKey: .color) ?? .white
        self.backgroundOpacity = Self.clamp(rawOpacity, to: Self.backgroundOpacityRange, fallback: 0.45)
        self.verticalMargin = Self.clamp(rawMargin, to: Self.verticalMarginRange, fallback: 28.0)
    }

    private static func clamp(_ value: Double, to range: ClosedRange<Double>, fallback: Double) -> Double {
        guard !value.isNaN else { return fallback }
        return min(max(value, range.lowerBound), range.upperBound)
    }
}

public enum AudioLeveler: String, Codable, CaseIterable, Identifiable, Sendable {
    case off
    case light
    case medium
    case strong

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .off: return "Off"
        case .light: return "Light"
        case .medium: return "Medium"
        case .strong: return "Strong"
        }
    }

    public var summary: String {
        switch self {
        case .off: return "Original dynamics"
        case .light: return "Gentle volume leveling"
        case .medium: return "Balanced movie & TV compression"
        case .strong: return "Night mode + vocal boost"
        }
    }

    public var mpvAudioFilter: String {
        switch self {
        case .off:
            return ""
        case .light:
            return "lavfi=[acompressor=threshold=-20dB:ratio=2.5:attack=25:release=350:makeup=1.6:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]"
        case .medium:
            return "lavfi=[acompressor=threshold=-24dB:ratio=4:attack=25:release=350:makeup=2.5:knee=6:link=maximum,alimiter=limit=0.85:attack=5:release=50:level=disabled]"
        case .strong:
            return "lavfi=[acompressor=threshold=-28dB:ratio=6:attack=25:release=350:makeup=3.5:knee=6:link=maximum,equalizer=f=2500:t=o:w=1.5:g=2.5,alimiter=limit=0.85:attack=5:release=50:level=disabled]"
        }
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

    public var panscanValue: Double {
        switch self {
        case .fit: return 0.0
        case .fill: return 1.0
        }
    }
}

public struct PlayerTrack: Identifiable, Hashable, Sendable {
    public let id: Int
    public let kind: String // "audio" | "sub"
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

    public static func formatLanguage(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "" }
        let base = trimmed.split(whereSeparator: { $0 == "-" || $0 == "_" }).first.map(String.init)?.lowercased() ?? trimmed.lowercased()
        let map: [String: String] = [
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
        if let full = map[base] {
            return full
        }
        return trimmed.count <= 3 ? trimmed.uppercased() : trimmed.capitalized
    }

    public init(
        id: Int,
        kind: String,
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
    public var internalPlayerEngine: InternalPlayerEngine
    public var stremioAuthKey: String?
    public var stremioEmail: String?
    public var seekIntervalSeconds: Int
    public var audioLeveler: AudioLeveler
    public var hdrMode: HDRMode
    public var videoFillMode: VideoFillMode
    public var subtitleScale: Double
    public var subtitleOffset: Int
    public var subtitleAppearance: SubtitleAppearance
    public var rememberedSeasons: [String: Int]
    public var syncServerURL: String
    public var syncToken: String?
    public var syncEmail: String?
    public var syncAccountId: String?
    public var syncCursor: Int64
    public var themeId: String
    public var spotlightAutoplay: Bool
    public var showSpotlight: Bool
    public var blurUnwatched: Bool
    public var showPlayerClock: Bool
    public var showPlayerStats: Bool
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
    public var libraryUpdatedAtMs: [String: Int64]
    public var libraryRemovedAtMs: [String: Int64]
    public var lastSyncedAtMs: Int64?

    public init(
        addons: [Addon] = [],
        library: [MediaMeta] = [],
        history: [WatchHistoryEntry] = [],
        preferredPlayer: PreferredPlayer = .inApp,
        stremioAuthKey: String? = nil,
        stremioEmail: String? = nil,
        seekIntervalSeconds: Int = 10,
        audioLeveler: AudioLeveler = .off,
        hdrMode: HDRMode = .auto,
        videoFillMode: VideoFillMode = .fit,
        subtitleScale: Double = 1.0,
        subtitleOffset: Int = 95,
        syncServerURL: String = "https://lumenfin-sync.juanix.workers.dev",
        syncToken: String? = nil,
        syncEmail: String? = nil,
        syncAccountId: String? = nil,
        syncCursor: Int64 = 0,
        internalPlayerEngine: InternalPlayerEngine = .ksPlayer,
        subtitleAppearance: SubtitleAppearance = SubtitleAppearance(),
        rememberedSeasons: [String: Int] = [:],
        themeId: String = "monochrome",
        spotlightAutoplay: Bool = true,
        showSpotlight: Bool = true,
        blurUnwatched: Bool = false,
        showPlayerClock: Bool = false,
        showPlayerStats: Bool = false,
        autoplayNextEpisode: Bool = true,
        nextVideoCountdownSecs: Int = 10,
        defaultPlaybackSpeed: Double = 1.0,
        primaryAudioLanguage: String = "eng",
        secondaryAudioLanguage: String = "",
        primarySubLanguage: String = "eng",
        secondarySubLanguage: String = "",
        assStyling: Bool = true,
        audioChannels: AudioChannels = .auto,
        subtitleBackgroundColor: SubtitleBackgroundColor = .translucentBlack,
        subtitleOutlineColor: SubtitleOutlineColor = .black,
        searchHistory: [String] = [],
        libraryUpdatedAtMs: [String: Int64] = [:],
        libraryRemovedAtMs: [String: Int64] = [:],
        lastSyncedAtMs: Int64? = nil
    ) {
        self.addons = addons
        self.library = library
        self.history = history
        self.preferredPlayer = preferredPlayer
        self.internalPlayerEngine = internalPlayerEngine
        self.stremioAuthKey = stremioAuthKey
        self.stremioEmail = stremioEmail
        self.seekIntervalSeconds = seekIntervalSeconds
        self.audioLeveler = audioLeveler
        self.hdrMode = hdrMode
        self.videoFillMode = videoFillMode
        self.subtitleScale = subtitleScale
        self.subtitleOffset = subtitleOffset
        self.subtitleAppearance = subtitleAppearance
        self.rememberedSeasons = rememberedSeasons
        self.syncServerURL = syncServerURL
        self.syncToken = syncToken
        self.syncEmail = syncEmail
        self.syncAccountId = syncAccountId
        self.syncCursor = syncCursor
        self.themeId = themeId
        self.spotlightAutoplay = spotlightAutoplay
        self.showSpotlight = showSpotlight
        self.blurUnwatched = blurUnwatched
        self.showPlayerClock = showPlayerClock
        self.showPlayerStats = showPlayerStats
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
        self.libraryUpdatedAtMs = libraryUpdatedAtMs
        self.libraryRemovedAtMs = libraryRemovedAtMs
        self.lastSyncedAtMs = lastSyncedAtMs
    }

    private enum CodingKeys: String, CodingKey {
        case addons, library, history, preferredPlayer, internalPlayerEngine, stremioAuthKey, stremioEmail
        case seekIntervalSeconds, audioLeveler, hdrMode, videoFillMode, subtitleScale, subtitleOffset
        case subtitleAppearance, rememberedSeasons
        case syncServerURL, syncToken, syncEmail, syncAccountId, syncCursor
        case themeId, spotlightAutoplay, showSpotlight, blurUnwatched
        case showPlayerClock, showPlayerStats, autoplayNextEpisode, nextVideoCountdownSecs
        case defaultPlaybackSpeed, primaryAudioLanguage, secondaryAudioLanguage
        case primarySubLanguage, secondarySubLanguage, assStyling, audioChannels
        case subtitleBackgroundColor, subtitleOutlineColor, searchHistory
        case libraryUpdatedAtMs, libraryRemovedAtMs, lastSyncedAtMs
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.addons = try c.decodeIfPresent([Addon].self, forKey: .addons) ?? []
        self.library = try c.decodeIfPresent([MediaMeta].self, forKey: .library) ?? []
        self.history = try c.decodeIfPresent([WatchHistoryEntry].self, forKey: .history) ?? []
        self.preferredPlayer = try c.decodeIfPresent(PreferredPlayer.self, forKey: .preferredPlayer) ?? .inApp
        self.internalPlayerEngine = try c.decodeIfPresent(InternalPlayerEngine.self, forKey: .internalPlayerEngine) ?? .ksPlayer
        self.stremioAuthKey = try c.decodeIfPresent(String.self, forKey: .stremioAuthKey)
        self.stremioEmail = try c.decodeIfPresent(String.self, forKey: .stremioEmail)
        self.seekIntervalSeconds = try c.decodeIfPresent(Int.self, forKey: .seekIntervalSeconds) ?? 10
        self.audioLeveler = try c.decodeIfPresent(AudioLeveler.self, forKey: .audioLeveler) ?? .off
        self.hdrMode = try c.decodeIfPresent(HDRMode.self, forKey: .hdrMode) ?? .auto
        self.videoFillMode = try c.decodeIfPresent(VideoFillMode.self, forKey: .videoFillMode) ?? .fit
        self.subtitleScale = try c.decodeIfPresent(Double.self, forKey: .subtitleScale) ?? 1.0
        self.subtitleOffset = try c.decodeIfPresent(Int.self, forKey: .subtitleOffset) ?? 95
        self.subtitleAppearance = try c.decodeIfPresent(SubtitleAppearance.self, forKey: .subtitleAppearance) ?? SubtitleAppearance()
        self.rememberedSeasons = try c.decodeIfPresent([String: Int].self, forKey: .rememberedSeasons) ?? [:]
        self.syncServerURL = try c.decodeIfPresent(String.self, forKey: .syncServerURL) ?? "https://lumenfin-sync.juanix.workers.dev"
        self.syncToken = try c.decodeIfPresent(String.self, forKey: .syncToken)
        self.syncEmail = try c.decodeIfPresent(String.self, forKey: .syncEmail)
        self.syncAccountId = try c.decodeIfPresent(String.self, forKey: .syncAccountId)
        self.syncCursor = try c.decodeIfPresent(Int64.self, forKey: .syncCursor) ?? 0
        self.themeId = try c.decodeIfPresent(String.self, forKey: .themeId) ?? "monochrome"
        self.spotlightAutoplay = try c.decodeIfPresent(Bool.self, forKey: .spotlightAutoplay) ?? true
        self.showSpotlight = try c.decodeIfPresent(Bool.self, forKey: .showSpotlight) ?? true
        self.blurUnwatched = try c.decodeIfPresent(Bool.self, forKey: .blurUnwatched) ?? false
        self.showPlayerClock = try c.decodeIfPresent(Bool.self, forKey: .showPlayerClock) ?? false
        self.showPlayerStats = try c.decodeIfPresent(Bool.self, forKey: .showPlayerStats) ?? false
        self.autoplayNextEpisode = try c.decodeIfPresent(Bool.self, forKey: .autoplayNextEpisode) ?? true
        self.nextVideoCountdownSecs = try c.decodeIfPresent(Int.self, forKey: .nextVideoCountdownSecs) ?? 10
        self.defaultPlaybackSpeed = try c.decodeIfPresent(Double.self, forKey: .defaultPlaybackSpeed) ?? 1.0
        self.primaryAudioLanguage = try c.decodeIfPresent(String.self, forKey: .primaryAudioLanguage) ?? "eng"
        self.secondaryAudioLanguage = try c.decodeIfPresent(String.self, forKey: .secondaryAudioLanguage) ?? ""
        self.primarySubLanguage = try c.decodeIfPresent(String.self, forKey: .primarySubLanguage) ?? "eng"
        self.secondarySubLanguage = try c.decodeIfPresent(String.self, forKey: .secondarySubLanguage) ?? ""
        self.assStyling = try c.decodeIfPresent(Bool.self, forKey: .assStyling) ?? true
        self.audioChannels = try c.decodeIfPresent(AudioChannels.self, forKey: .audioChannels) ?? .auto
        self.subtitleBackgroundColor = try c.decodeIfPresent(SubtitleBackgroundColor.self, forKey: .subtitleBackgroundColor) ?? .translucentBlack
        self.subtitleOutlineColor = try c.decodeIfPresent(SubtitleOutlineColor.self, forKey: .subtitleOutlineColor) ?? .black
        self.searchHistory = try c.decodeIfPresent([String].self, forKey: .searchHistory) ?? []
        self.libraryUpdatedAtMs = try c.decodeIfPresent([String: Int64].self, forKey: .libraryUpdatedAtMs) ?? [:]
        self.libraryRemovedAtMs = try c.decodeIfPresent([String: Int64].self, forKey: .libraryRemovedAtMs) ?? [:]
        self.lastSyncedAtMs = try c.decodeIfPresent(Int64.self, forKey: .lastSyncedAtMs)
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
    public var spotlightAutoplay: Bool

    public init(
        activeProfileId: ProfileId = .main,
        profiles: [StoredProfile] = [StoredProfile(meta: .mainDefault())],
        themeId: String = "monochrome",
        spotlightAutoplay: Bool = true
    ) {
        self.activeProfileId = activeProfileId
        self.profiles = profiles
        self.themeId = themeId
        self.spotlightAutoplay = spotlightAutoplay
    }

    private enum CodingKeys: String, CodingKey {
        case activeProfileId, profiles, themeId, spotlightAutoplay
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.activeProfileId = try c.decode(ProfileId.self, forKey: .activeProfileId)
        self.profiles = try c.decode([StoredProfile].self, forKey: .profiles)
        self.themeId = try c.decodeIfPresent(String.self, forKey: .themeId) ?? "monochrome"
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
    public let genres: [String]

    public init(
        id: String,
        title: String,
        kind: String,
        items: [MediaMeta],
        addonURL: URL? = nil,
        catalogId: String? = nil,
        genres: [String] = []
    ) {
        self.id = id
        self.title = title
        self.kind = kind
        self.items = items
        self.addonURL = addonURL
        self.catalogId = catalogId
        self.genres = genres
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

    public static let primaryTabs: [AppTab] = [.home, .discover, .library, .calendar]

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .home: return "Board"
        case .discover: return "Discover"
        case .library: return "Library"
        case .calendar: return "Calendar"
        case .search: return "Search"
        case .addons: return "Settings"
        }
    }

    public var systemImage: String {
        switch self {
        case .home: return "house.fill"
        case .discover: return "safari.fill"
        case .library: return "play.square.stack.fill"
        case .calendar: return "calendar"
        case .search: return "magnifyingglass"
        case .addons: return "gearshape.fill"
        }
    }

    public var outlineSystemImage: String {
        switch self {
        case .home: return "house"
        case .discover: return "safari"
        case .library: return "play.square.stack"
        case .calendar: return "calendar"
        case .search: return "magnifyingglass"
        case .addons: return "gearshape"
        }
    }
}
