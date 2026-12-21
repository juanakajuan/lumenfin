import Foundation

public enum StremioClientError: LocalizedError, Sendable {
    case invalidManifestURL
    case configurationRequired
    case invalidManifest
    case missingAddonName
    case invalidIdentifier
    case invalidEndpointURL
    case networkFailure(String)
    case httpStatus(Int)
    case responseTooLarge
    case invalidResponse
    case missingPayload(String)
    case noDirectStreams

    public var errorDescription: String? {
        switch self {
        case .invalidManifestURL:
            return "Use a configured HTTPS or stremio:// link ending in /manifest.json."
        case .configurationRequired:
            return "Configure this add-on first, then copy its install link."
        case .invalidManifest:
            return "Invalid add-on manifest."
        case .missingAddonName:
            return "Add-on manifest is missing a name."
        case .invalidIdentifier:
            return "Invalid add-on resource identifier."
        case .invalidEndpointURL:
            return "Could not build add-on request URL."
        case .networkFailure(let message):
            return message
        case .httpStatus(let code):
            return "Add-on returned HTTP \(code)."
        case .responseTooLarge:
            return "Add-on response exceeded the 16 MB limit."
        case .invalidResponse:
            return "Invalid JSON response from add-on."
        case .missingPayload(let field):
            return "Add-on response is missing \(field)."
        case .noDirectStreams:
            return "No direct links. Check the add-on service settings."
        }
    }
}

private final class StremioRedirectGuard: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    private static let maxRedirects = 5

    private let lock = NSLock()
    private var redirectCount = 0
    private var sawHTTPS: Bool
    private var sawRemote: Bool
    private var _blockedReason: String?

    init(initialURL: URL) {
        self.sawHTTPS = initialURL.scheme?.lowercased() == "https"
        self.sawRemote = !Self.isLoopbackURL(initialURL)
        super.init()
    }

    var blockedReason: String? {
        lock.lock()
        defer { lock.unlock() }
        return _blockedReason
    }

    static func isLoopbackURL(_ url: URL) -> Bool {
        guard let rawHost = url.host?.lowercased(), !rawHost.isEmpty else {
            return false
        }
        let host = rawHost.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        if host == "localhost" || host.hasSuffix(".localhost") {
            return true
        }
        if host == "::1" || host == "::" || host == "0:0:0:0:0:0:0:1" || host == "0:0:0:0:0:0:0:0" {
            return true
        }
        if host == "0.0.0.0" || host.hasPrefix("127.") {
            return true
        }
        if host.hasPrefix("::ffff:") {
            let mapped = String(host.dropFirst("::ffff:".count))
            if mapped == "0.0.0.0" || mapped.hasPrefix("127.") {
                return true
            }
        }
        return false
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest,
        completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        guard let nextURL = request.url else {
            lock.lock()
            _blockedReason = "Invalid redirect target."
            lock.unlock()
            completionHandler(nil)
            return
        }

        let nextScheme = nextURL.scheme?.lowercased()
        lock.lock()
        if let responseURL = response.url {
            if responseURL.scheme?.lowercased() == "https" {
                sawHTTPS = true
            }
            if !Self.isLoopbackURL(responseURL) {
                sawRemote = true
            }
        }

        if redirectCount >= Self.maxRedirects {
            _blockedReason = "Too many redirects."
            lock.unlock()
            completionHandler(nil)
            return
        }
        guard nextScheme == "http" || nextScheme == "https" else {
            _blockedReason = "Unsupported redirect scheme."
            lock.unlock()
            completionHandler(nil)
            return
        }
        if sawHTTPS && nextScheme != "https" {
            _blockedReason = "Blocked HTTPS-to-HTTP redirect."
            lock.unlock()
            completionHandler(nil)
            return
        }
        if sawRemote && Self.isLoopbackURL(nextURL) {
            _blockedReason = "Blocked redirect to loopback host."
            lock.unlock()
            completionHandler(nil)
            return
        }

        redirectCount += 1
        if nextScheme == "https" {
            sawHTTPS = true
        }
        if !Self.isLoopbackURL(nextURL) {
            sawRemote = true
        }
        lock.unlock()

        completionHandler(request)
    }
}

public enum JSONValue: Decodable, Hashable, Sendable {
    case string(String)
    case int(Int)
    case double(Double)
    case bool(Bool)
    case array([JSONValue])
    case object([String: JSONValue])
    case null

    public init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .null
        } else if let boolValue = try? container.decode(Bool.self) {
            self = .bool(boolValue)
        } else if let intValue = try? container.decode(Int.self) {
            self = .int(intValue)
        } else if let doubleValue = try? container.decode(Double.self) {
            self = .double(doubleValue)
        } else if let stringValue = try? container.decode(String.self) {
            self = .string(stringValue)
        } else if let arrayValue = try? container.decode([JSONValue].self) {
            self = .array(arrayValue)
        } else if let objectValue = try? container.decode([String: JSONValue].self) {
            self = .object(objectValue)
        } else {
            throw DecodingError.dataCorruptedError(
                in: container,
                debugDescription: "Unsupported JSON value"
            )
        }
    }

    /// Fast zero-exception parser backed by Foundation's C `JSONSerialization` parser.
    public static func parse(from data: Data) throws -> JSONValue {
        let obj = try JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
        return fromFoundation(obj)
    }

    private static func fromFoundation(_ obj: Any) -> JSONValue {
        switch obj {
        case let str as String:
            return .string(str)
        case let num as NSNumber:
            if CFGetTypeID(num) == CFBooleanGetTypeID() {
                return .bool(num.boolValue)
            }
            let doubleVal = num.doubleValue
            if doubleVal.isFinite, doubleVal.rounded() == doubleVal,
               doubleVal >= Double(Int.min), doubleVal < Double(Int.max)
            {
                return .int(num.intValue)
            }
            return .double(doubleVal)
        case let arr as [Any]:
            return .array(arr.map(fromFoundation))
        case let dict as [String: Any]:
            var result: [String: JSONValue] = [:]
            result.reserveCapacity(dict.count)
            for (k, v) in dict {
                result[k] = fromFoundation(v)
            }
            return .object(result)
        case is NSNull:
            return .null
        default:
            return .null
        }
    }

    public subscript(_ key: String) -> JSONValue? {
        guard case .object(let dict) = self else { return nil }
        return dict[key]
    }

    public var nonEmptyString: String? {
        guard case .string(let value) = self else { return nil }
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    public var numberText: String? {
        switch self {
        case .string:
            return nonEmptyString
        case .int(let value):
            return String(value)
        case .double(let value):
            if value.rounded() == value, value >= Double(Int.min), value <= Double(Int.max) {
                return String(Int(value))
            }
            return String(value)
        default:
            return nil
        }
    }

    public var intValue: Int? {
        switch self {
        case .int(let value):
            return value
        case .double(let value):
            return Int(value)
        case .string(let value):
            return Int(value.trimmingCharacters(in: .whitespacesAndNewlines))
        default:
            return nil
        }
    }

    public var boolValue: Bool? {
        guard case .bool(let value) = self else { return nil }
        return value
    }

    public var arrayValue: [JSONValue]? {
        guard case .array(let items) = self else { return nil }
        return items
    }

    public var objectValue: [String: JSONValue]? {
        guard case .object(let dict) = self else { return nil }
        return dict
    }

    public var stringArray: [String] {
        guard case .array(let items) = self else { return [] }
        return items.compactMap(\.nonEmptyString)
    }

    public var httpURL: URL? {
        guard let raw = nonEmptyString, let url = URL(string: raw) else { return nil }
        guard let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else {
            return nil
        }
        return url
    }

    public var youtubeURL: URL? {
        guard let ytId = nonEmptyString else { return nil }
        var allowed = CharacterSet.alphanumerics
        allowed.insert(charactersIn: "-_")
        guard ytId.unicodeScalars.allSatisfy({ allowed.contains($0) }) else { return nil }
        return URL(string: "https://www.youtube.com/watch?v=\(ytId)")
    }
}

private actor StremioResponseCache {
    struct Entry {
        let value: JSONValue
        let expiresAt: ContinuousClock.Instant
    }

    private var entries: [URL: Entry] = [:]
    private var inFlight: [URL: Task<JSONValue, any Error>] = [:]
    private let maxEntries = 120

    func cachedValue(for url: URL) -> JSONValue? {
        guard let entry = entries[url] else { return nil }
        if ContinuousClock.now >= entry.expiresAt {
            entries.removeValue(forKey: url)
            return nil
        }
        return entry.value
    }

    func store(_ value: JSONValue, for url: URL, ttl: Duration) {
        if entries.count >= maxEntries {
            let now = ContinuousClock.now
            entries = entries.filter { $0.value.expiresAt > now }
            if entries.count >= maxEntries, let oldestKey = entries.min(by: { $0.value.expiresAt < $1.value.expiresAt })?.key {
                entries.removeValue(forKey: oldestKey)
            }
        }
        entries[url] = Entry(value: value, expiresAt: ContinuousClock.now.advanced(by: ttl))
    }

    func coalescedFetch(
        for url: URL,
        ttl: Duration?,
        loader: @escaping @Sendable () async throws -> JSONValue
    ) async throws -> JSONValue {
        if ttl != nil, let hit = cachedValue(for: url) {
            return hit
        }
        if let existing = inFlight[url] {
            return try await existing.value
        }
        let task = Task<JSONValue, any Error> {
            try await loader()
        }
        inFlight[url] = task
        do {
            let value = try await task.value
            inFlight.removeValue(forKey: url)
            if let ttl {
                store(value, for: url, ttl: ttl)
            }
            return value
        } catch {
            inFlight.removeValue(forKey: url)
            throw error
        }
    }

    func clear() {
        entries.removeAll(keepingCapacity: false)
    }
}

public final class StremioClient: Sendable {
    public static let defaultCinemetaManifestURL = "https://v3-cinemeta.strem.io/manifest.json"
    private static let maxResponseBytes = 16 * 1024 * 1024

    private static let defaultSession: URLSession = {
        let config = URLSessionConfiguration.default
        config.timeoutIntervalForRequest = 15
        config.timeoutIntervalForResource = 45
        config.httpAdditionalHeaders = [
            "User-Agent": "Lumenfin-iOS/1.0",
            "Accept": "application/json",
        ]
        return URLSession(configuration: config)
    }()

    private static let pathSegmentAllowed: CharacterSet = {
        var set = CharacterSet.urlPathAllowed
        set.remove(charactersIn: "/?#%")
        return set
    }()

    private static let extraValueAllowed: CharacterSet = {
        var set = CharacterSet.alphanumerics
        set.insert(charactersIn: "-._~")
        return set
    }()

    private let session: URLSession
    private let responseCache = StremioResponseCache()

    public init(session: URLSession? = nil) {
        self.session = session ?? Self.defaultSession
    }

    public func clearCache() async {
        await responseCache.clear()
    }

    public func normalizeManifestURL(_ input: String) throws -> URL {
        try Self.normalizeManifestURL(input)
    }

    public static func normalizeManifestURL(_ input: String) throws -> URL {
        let trimmed = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw StremioClientError.invalidManifestURL
        }

        let candidate: String
        if trimmed.lowercased().hasPrefix("stremio://") {
            let suffix = trimmed.dropFirst("stremio://".count)
            candidate = "https://\(suffix)"
        } else {
            candidate = trimmed
        }

        guard var components = URLComponents(string: candidate),
              let scheme = components.scheme?.lowercased(),
              let host = components.host?.lowercased(),
              !host.isEmpty
        else {
            throw StremioClientError.invalidManifestURL
        }

        let isLoopback = host == "localhost" || host == "127.0.0.1" || host == "::1" || host == "[::1]"
        let schemeAllowed = scheme == "https" || (isLoopback && scheme == "http")
        guard schemeAllowed, components.path.hasSuffix("/manifest.json") else {
            throw StremioClientError.invalidManifestURL
        }

        components.fragment = nil
        guard let normalized = components.url else {
            throw StremioClientError.invalidManifestURL
        }
        return normalized
    }

    public func installAddon(from rawInput: String) async throws -> Addon {
        let manifestURL = try normalizeManifestURL(rawInput)
        let root = try await fetchJSON(from: manifestURL)
        return try parseManifest(url: manifestURL, value: root)
    }

    public func fetchCatalog(
        addon: Addon,
        catalog: AddonCatalog,
        search: String? = nil,
        genre: String? = nil,
        skip: Int = 0
    ) async throws -> [MediaMeta] {
        var extras: [(String, String)] = []
        if let search = search?.trimmingCharacters(in: .whitespacesAndNewlines), !search.isEmpty {
            extras.append(("search", search))
        }
        if let genre = genre?.trimmingCharacters(in: .whitespacesAndNewlines), !genre.isEmpty {
            extras.append(("genre", genre))
        }
        if skip > 0 {
            extras.append(("skip", String(skip)))
        }

        let url = try buildEndpoint(
            for: addon,
            resource: "catalog",
            kind: catalog.kind,
            id: catalog.id,
            extras: extras
        )
        let root = try await fetchJSON(from: url)
        guard let entries = root["metas"]?.arrayValue ?? root["metasDetailed"]?.arrayValue else {
            throw StremioClientError.missingPayload("catalog metas")
        }
        return entries.compactMap { parseMeta($0, fallbackKind: catalog.kind) }
    }

    public func fetchMeta(addon: Addon, kind: String, id: String) async throws -> MediaMeta {
        let url = try buildEndpoint(
            for: addon,
            resource: "meta",
            kind: kind,
            id: id,
            extras: []
        )
        let root = try await fetchJSON(from: url, cacheTTL: .seconds(300))
        guard let metaValue = root["meta"],
              let parsed = parseMeta(metaValue, fallbackKind: kind)
        else {
            throw StremioClientError.missingPayload("meta")
        }
        return parsed
    }

    public func fetchStreams(addon: Addon, kind: String, videoId: String) async throws -> [StreamSource] {
        let url = try buildEndpoint(
            for: addon,
            resource: "stream",
            kind: kind,
            id: videoId,
            extras: []
        )
        let root = try await fetchJSON(from: url)
        guard let entries = root["streams"]?.arrayValue else {
            throw StremioClientError.missingPayload("streams")
        }
        let streams = entries.compactMap { parseStream($0, addonName: addon.name, providerURL: addon.url) }
        if !entries.isEmpty && streams.isEmpty {
            throw StremioClientError.noDirectStreams
        }
        return streams
    }

    public func fetchAddonDirectory(official: Bool) async throws -> [AddonListing] {
        let group = official ? "official" : "community"
        guard let url = URL(string: "https://v3-cinemeta.strem.io/addon_catalog/all/\(group).json") else {
            throw StremioClientError.invalidEndpointURL
        }
        let root = try await fetchJSON(from: url, cacheTTL: .seconds(600))
        guard let entries = root["addons"]?.arrayValue else {
            throw StremioClientError.missingPayload("addons")
        }
        return entries.compactMap { entry in
            guard let transport = entry["transportUrl"]?.nonEmptyString,
                  let manifestURL = try? Self.normalizeManifestURL(transport),
                  manifestURL.scheme?.lowercased() == "https",
                  let manifest = entry["manifest"],
                  let name = manifest["name"]?.nonEmptyString
            else {
                return nil
            }
            let hints = manifest["behaviorHints"]
            let required = hints?["configurationRequired"]?.boolValue ?? false
            let configurable = hints?["configurable"]?.boolValue ?? false
            let configureURL: URL?
            if required || configurable {
                configureURL = Self.buildConfigureURL(from: manifestURL)
            } else {
                configureURL = nil
            }
            return AddonListing(
                id: manifestURL.absoluteString,
                name: name,
                version: manifest["version"]?.nonEmptyString,
                description: manifest["description"]?.nonEmptyString ?? "",
                logo: manifest["logo"]?.httpURL,
                types: manifest["types"]?.stringArray ?? [],
                manifestURL: manifestURL,
                configureURL: configureURL,
                required: required
            )
        }
    }

    private static func buildConfigureURL(from manifestURL: URL) -> URL? {
        guard var components = URLComponents(url: manifestURL, resolvingAgainstBaseURL: false) else {
            return nil
        }
        let suffix = "/manifest.json"
        var path = components.percentEncodedPath
        guard path.hasSuffix(suffix) else { return nil }
        path.removeLast(suffix.count)
        components.percentEncodedPath = "\(path)/configure"
        components.fragment = nil
        return components.url
    }

    public func fetchSubtitles(addon: Addon, kind: String, videoId: String) async throws -> [SubtitleTrack] {
        let url = try buildEndpoint(
            for: addon,
            resource: "subtitles",
            kind: kind,
            id: videoId,
            extras: []
        )
        let root = try await fetchJSON(from: url)
        guard let entries = root["subtitles"]?.arrayValue else {
            return []
        }
        return entries.compactMap { parseSubtitle($0) }
    }

    // MARK: - Networking

    private func fetchJSON(from url: URL, cacheTTL: Duration? = nil) async throws -> JSONValue {
        return try await responseCache.coalescedFetch(for: url, ttl: cacheTTL) { [session] in
            var request = URLRequest(url: url)
            request.httpMethod = "GET"
            request.setValue("application/json", forHTTPHeaderField: "Accept")

            let redirectGuard = StremioRedirectGuard(initialURL: url)
            let data: Data
            let response: URLResponse
            do {
                (data, response) = try await session.data(for: request, delegate: redirectGuard)
            } catch is CancellationError {
                throw CancellationError()
            } catch let error as URLError where error.code == .cancelled {
                throw CancellationError()
            } catch let error as URLError where error.code == .timedOut {
                throw StremioClientError.networkFailure("Add-on timed out.")
            } catch {
                if let blocked = redirectGuard.blockedReason {
                    throw StremioClientError.networkFailure(blocked)
                }
                throw StremioClientError.networkFailure("Cannot reach add-on: \(error.localizedDescription)")
            }

            if let blocked = redirectGuard.blockedReason {
                throw StremioClientError.networkFailure(blocked)
            }

            guard let http = response as? HTTPURLResponse else {
                throw StremioClientError.invalidResponse
            }
            guard (200...299).contains(http.statusCode) else {
                throw StremioClientError.httpStatus(http.statusCode)
            }
            if http.expectedContentLength > Int64(Self.maxResponseBytes) || data.count > Self.maxResponseBytes {
                throw StremioClientError.responseTooLarge
            }

            do {
                return try JSONValue.parse(from: data)
            } catch {
                throw StremioClientError.invalidResponse
            }
        }
    }

    // MARK: - Endpoint Building

    private func buildEndpoint(
        for addon: Addon,
        resource: String,
        kind: String,
        id: String,
        extras: [(String, String)]
    ) throws -> URL {
        if kind.isEmpty || kind == "." || kind == ".." || id.isEmpty || id == "." || id == ".." {
            throw StremioClientError.invalidIdentifier
        }

        guard var components = URLComponents(url: addon.url, resolvingAgainstBaseURL: false) else {
            throw StremioClientError.invalidEndpointURL
        }

        let manifestSuffix = "/manifest.json"
        var basePath = components.percentEncodedPath
        guard basePath.hasSuffix(manifestSuffix) else {
            throw StremioClientError.invalidEndpointURL
        }
        basePath.removeLast(manifestSuffix.count)

        guard let encodedResource = resource.addingPercentEncoding(withAllowedCharacters: Self.pathSegmentAllowed),
              let encodedKind = kind.addingPercentEncoding(withAllowedCharacters: Self.pathSegmentAllowed),
              let encodedId = id.addingPercentEncoding(withAllowedCharacters: Self.pathSegmentAllowed)
        else {
            throw StremioClientError.invalidEndpointURL
        }

        var fullPath = "\(basePath)/\(encodedResource)/\(encodedKind)/\(encodedId)"
        if !extras.isEmpty {
            let encodedPairs: [String] = try extras.map { key, value in
                guard let k = key.addingPercentEncoding(withAllowedCharacters: Self.extraValueAllowed),
                      let v = value.addingPercentEncoding(withAllowedCharacters: Self.extraValueAllowed)
                else {
                    throw StremioClientError.invalidEndpointURL
                }
                return "\(k)=\(v)"
            }
            fullPath += "/\(encodedPairs.joined(separator: "&"))"
        }
        fullPath += ".json"

        components.percentEncodedPath = fullPath
        components.fragment = nil
        guard let url = components.url else {
            throw StremioClientError.invalidEndpointURL
        }
        return url
    }

    // MARK: - Manifest & Payload Parsing

    private func parseManifest(url: URL, value: JSONValue) throws -> Addon {
        if value["behaviorHints"]?["configurationRequired"]?.boolValue == true {
            throw StremioClientError.configurationRequired
        }

        guard let manifestId = value["id"]?.nonEmptyString else {
            throw StremioClientError.invalidManifest
        }
        guard let name = value["name"]?.nonEmptyString else {
            throw StremioClientError.missingAddonName
        }

        let topTypes = value["types"]?.stringArray ?? []
        let topPrefixes = value["idPrefixes"]?.stringArray ?? []

        let rawResources = value["resources"]?.arrayValue ?? []
        let resources: [AddonResource] = rawResources.compactMap { entry in
            if let resourceName = entry.nonEmptyString {
                return AddonResource(name: resourceName, types: topTypes, prefixes: topPrefixes)
            }
            guard let resourceName = entry["name"]?.nonEmptyString else { return nil }
            let types = entry["types"]?.arrayValue != nil ? (entry["types"]?.stringArray ?? []) : topTypes
            let prefixes = entry["idPrefixes"]?.arrayValue != nil ? (entry["idPrefixes"]?.stringArray ?? []) : topPrefixes
            return AddonResource(name: resourceName, types: types, prefixes: prefixes)
        }

        guard !resources.isEmpty else {
            throw StremioClientError.invalidManifest
        }

        let catalogs = (value["catalogs"]?.arrayValue ?? []).compactMap(parseCatalog)
        let configurable = value["behaviorHints"]?["configurable"]?.boolValue ?? false

        return Addon(
            manifestId: manifestId,
            name: name,
            url: url,
            version: value["version"]?.nonEmptyString,
            description: value["description"]?.nonEmptyString,
            logo: value["logo"]?.httpURL,
            types: topTypes,
            configurable: configurable,
            catalogs: catalogs,
            resources: resources
        )
    }

    private func parseCatalog(_ value: JSONValue) -> AddonCatalog? {
        guard let id = value["id"]?.nonEmptyString,
              let kind = value["type"]?.nonEmptyString
        else {
            return nil
        }

        var genres = value["genres"]?.stringArray ?? []
        var required = value["extraRequired"]?.stringArray ?? []
        var supported = value["extraSupported"]?.stringArray ?? []

        for extra in value["extra"]?.arrayValue ?? [] {
            guard let extraName = extra["name"]?.nonEmptyString else { continue }
            if extraName == "genre", genres.isEmpty {
                genres = extra["options"]?.stringArray ?? []
            }
            if extra["isRequired"]?.boolValue == true, !required.contains(extraName) {
                required.append(extraName)
            }
            supported.append(extraName)
        }

        return AddonCatalog(
            id: id,
            kind: kind,
            name: value["name"]?.nonEmptyString ?? id,
            genres: genres,
            search: supported.contains("search"),
            required: required,
            paginate: supported.contains("skip")
        )
    }

    internal func parseMeta(_ value: JSONValue, fallbackKind: String) -> MediaMeta? {
        guard let id = value["id"]?.nonEmptyString,
              let name = value["name"]?.nonEmptyString
        else {
            return nil
        }

        let resolvedKind = value["type"]?.nonEmptyString ?? fallbackKind
        var videos = (value["videos"]?.arrayValue ?? []).compactMap(parseVideo)
        if resolvedKind == "series" || videos.contains(where: { $0.season > 0 || $0.episode > 0 }) {
            videos.sort { lhs, rhs in
                if lhs.season != rhs.season {
                    return lhs.season < rhs.season
                }
                return lhs.episode < rhs.episode
            }
        }

        let genres: [String]
        if value["genres"]?.arrayValue != nil {
            genres = value["genres"]?.stringArray ?? []
        } else {
            genres = value["genre"]?.stringArray ?? []
        }

        var directors = value["director"]?.stringArray ?? []
        if directors.isEmpty {
            directors = parsePersonNames(value["app_extras"]?["directors"])
        }
        if directors.isEmpty {
            directors = (value["links"]?.arrayValue ?? []).compactMap { link in
                guard let category = link["category"]?.nonEmptyString?.lowercased(),
                      category == "director" || category == "directors"
                else {
                    return nil
                }
                return link["name"]?.nonEmptyString
            }
        }

        var writers = value["writer"]?.stringArray ?? []
        if writers.isEmpty {
            writers = value["writers"]?.stringArray ?? []
        }
        if writers.isEmpty {
            writers = parsePersonNames(value["app_extras"]?["writers"])
        }
        if writers.isEmpty {
            writers = (value["links"]?.arrayValue ?? []).compactMap { link in
                guard let category = link["category"]?.nonEmptyString?.lowercased(),
                      category == "writer" || category == "writers"
                else {
                    return nil
                }
                return link["name"]?.nonEmptyString
            }
        }

        let castMembers = parseCastMembers(value)
        let castNames = castMembers.map(\.name)
        let trailers = parseTrailers(value, mediaName: name)
        let trailer = trailers.first?.url

        let certification = value["certification"]?.nonEmptyString
            ?? value["ageRating"]?.nonEmptyString
            ?? value["rated"]?.nonEmptyString
            ?? value["contentRating"]?.nonEmptyString
            ?? value["app_extras"]?["certification"]?.nonEmptyString

        let country: String? = {
            if let single = value["country"]?.nonEmptyString {
                return single
            }
            let list = value["countries"]?.stringArray
                ?? value["originCountry"]?.stringArray
                ?? value["origin_country"]?.stringArray
                ?? []
            return list.isEmpty ? nil : list.joined(separator: ", ")
        }()

        let originalLanguage = value["originalLanguage"]?.nonEmptyString
            ?? value["original_language"]?.nonEmptyString
            ?? value["language"]?.nonEmptyString

        let status = value["status"]?.nonEmptyString
        let released = value["released"]?.nonEmptyString

        return MediaMeta(
            id: id,
            kind: resolvedKind,
            name: name,
            poster: value["poster"]?.httpURL,
            background: value["background"]?.httpURL,
            logo: value["logo"]?.httpURL,
            description: value["description"]?.nonEmptyString,
            year: value["releaseInfo"]?.numberText ?? value["year"]?.numberText,
            rating: value["imdbRating"]?.numberText,
            genres: genres,
            videos: videos,
            defaultVideo: value["behaviorHints"]?["defaultVideoId"]?.nonEmptyString,
            runtime: value["runtime"]?.nonEmptyString,
            cast: castNames,
            castMembers: castMembers,
            directors: directors,
            posterShape: value["posterShape"]?.nonEmptyString,
            writers: writers,
            awards: value["awards"]?.nonEmptyString,
            trailer: trailer,
            trailers: trailers,
            status: status,
            released: released,
            certification: certification,
            country: country,
            originalLanguage: originalLanguage
        )
    }

    private func parsePersonNames(_ value: JSONValue?) -> [String] {
        guard let items = value?.arrayValue else { return [] }
        return items.compactMap { item in
            item.nonEmptyString ?? item["name"]?.nonEmptyString
        }
    }

    private func parseCastMembers(_ value: JSONValue) -> [CastMember] {
        var result: [CastMember] = []
        var seen = Set<String>()

        func appendMember(name: String, character: String? = nil, photo: URL? = nil) {
            let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmedName.isEmpty else { return }
            let key = trimmedName.lowercased()
            let cleanChar = character?.trimmingCharacters(in: .whitespacesAndNewlines)
            let resolvedChar = (cleanChar?.isEmpty == false) ? cleanChar : nil
            if seen.insert(key).inserted {
                result.append(CastMember(name: trimmedName, character: resolvedChar, photo: photo))
            } else if let idx = result.firstIndex(where: { $0.name.lowercased() == key }) {
                let existing = result[idx]
                if existing.photo == nil || existing.character == nil {
                    result[idx] = CastMember(
                        name: existing.name,
                        character: existing.character ?? resolvedChar,
                        photo: existing.photo ?? photo
                    )
                }
            }
        }

        func parsePhotoURL(_ entry: JSONValue) -> URL? {
            if let direct = entry["photo"]?.httpURL
                ?? entry["image"]?.httpURL
                ?? entry["avatar"]?.httpURL
                ?? entry["profile"]?.httpURL
            {
                return direct
            }
            if let profilePath = entry["profile_path"]?.nonEmptyString ?? entry["profilePath"]?.nonEmptyString {
                if profilePath.hasPrefix("http://") || profilePath.hasPrefix("https://") {
                    return URL(string: profilePath)
                }
                if profilePath.hasPrefix("/") {
                    return URL(string: "https://image.tmdb.org/t/p/w300\(profilePath)")
                }
            }
            return nil
        }

        let richArrays: [[JSONValue]] = [
            value["app_extras"]?["cast"]?.arrayValue ?? [],
            value["credits_cast"]?.arrayValue ?? [],
            value["cast"]?.arrayValue ?? [],
        ]

        for array in richArrays {
            for entry in array {
                if let name = entry.nonEmptyString {
                    appendMember(name: name)
                } else if let name = entry["name"]?.nonEmptyString {
                    let character = entry["character"]?.nonEmptyString
                        ?? entry["role"]?.nonEmptyString
                    appendMember(name: name, character: character, photo: parsePhotoURL(entry))
                }
            }
        }

        if result.isEmpty {
            for link in value["links"]?.arrayValue ?? [] {
                guard let category = link["category"]?.nonEmptyString?.lowercased(),
                      category == "cast",
                      let name = link["name"]?.nonEmptyString
                else {
                    continue
                }
                appendMember(name: name)
            }
        }

        return result
    }

    private func parseTrailers(_ value: JSONValue, mediaName: String) -> [MediaTrailer] {
        var result: [MediaTrailer] = []
        var indexByKey: [String: Int] = [:]
        let normalizedMediaName = mediaName.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()

        func cleanedTitle(_ raw: String?, fallbackType: String) -> String {
            guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !trimmed.isEmpty,
                  trimmed.lowercased() != normalizedMediaName
            else {
                return fallbackType
            }
            return trimmed
        }

        func upsert(url: URL, ytId: String?, type: String, rawTitle: String?) {
            let key = ytId?.lowercased() ?? url.absoluteString.lowercased()
            let cleanType = type.trimmingCharacters(in: .whitespacesAndNewlines)
            let resolvedType = cleanType.isEmpty ? "Trailer" : cleanType
            let title = cleanedTitle(rawTitle, fallbackType: resolvedType)

            if let existingIdx = indexByKey[key] {
                let existing = result[existingIdx]
                let betterTitle = (existing.title.lowercased() == existing.type.lowercased() && title.lowercased() != resolvedType.lowercased())
                    ? title
                    : existing.title
                let betterType = existing.type == "Trailer" && resolvedType != "Trailer" ? resolvedType : existing.type
                result[existingIdx] = MediaTrailer(
                    title: betterTitle,
                    type: betterType,
                    url: existing.url,
                    ytId: existing.ytId ?? ytId
                )
            } else {
                indexByKey[key] = result.count
                result.append(MediaTrailer(title: title, type: resolvedType, url: url, ytId: ytId))
            }
        }

        for entry in value["trailers"]?.arrayValue ?? [] {
            let type = entry["type"]?.nonEmptyString ?? "Trailer"
            let rawTitle = entry["name"]?.nonEmptyString ?? entry["title"]?.nonEmptyString
            if let ytId = entry["source"]?.nonEmptyString, let ytURL = entry["source"]?.youtubeURL {
                upsert(url: ytURL, ytId: ytId, type: type, rawTitle: rawTitle)
            } else if let directURL = entry["url"]?.httpURL {
                upsert(
                    url: directURL,
                    ytId: MediaTrailer.extractYouTubeId(from: directURL),
                    type: type,
                    rawTitle: rawTitle
                )
            }
        }

        for entry in value["trailerStreams"]?.arrayValue ?? [] {
            let type = entry["type"]?.nonEmptyString ?? "Trailer"
            let rawTitle = entry["title"]?.nonEmptyString ?? entry["name"]?.nonEmptyString
            if let ytId = entry["ytId"]?.nonEmptyString, let ytURL = entry["ytId"]?.youtubeURL {
                upsert(url: ytURL, ytId: ytId, type: type, rawTitle: rawTitle)
            } else if let directURL = entry["url"]?.httpURL {
                upsert(
                    url: directURL,
                    ytId: MediaTrailer.extractYouTubeId(from: directURL),
                    type: type,
                    rawTitle: rawTitle
                )
            }
        }

        return result
    }

    private func parseVideo(_ value: JSONValue) -> VideoEpisode? {
        guard let id = value["id"]?.nonEmptyString else { return nil }
        let title = value["title"]?.nonEmptyString
            ?? value["name"]?.nonEmptyString
            ?? id
        let season = max(0, value["season"]?.intValue ?? 0)
        let episode = max(0, value["episode"]?.intValue ?? value["number"]?.intValue ?? 0)
        let released = value["released"]?.nonEmptyString ?? value["firstAired"]?.nonEmptyString
        let description = value["description"]?.nonEmptyString ?? value["overview"]?.nonEmptyString

        return VideoEpisode(
            id: id,
            title: title,
            season: season,
            episode: episode,
            released: released,
            description: description,
            thumbnail: value["thumbnail"]?.httpURL
        )
    }

    private func parseSubtitle(_ value: JSONValue) -> SubtitleTrack? {
        guard let lang = value["lang"]?.nonEmptyString,
              let url = value["url"]?.httpURL
        else {
            return nil
        }
        return SubtitleTrack(lang: lang, url: url)
    }

    private func parseStream(_ value: JSONValue, addonName: String, providerURL: URL?) -> StreamSource? {
        let resolvedURL: URL
        let isExternal: Bool

        if let directURL = value["url"]?.httpURL {
            resolvedURL = directURL
            isExternal = false
        } else if let externalURL = value["externalUrl"]?.httpURL
            ?? value["playerFrameUrl"]?.httpURL
            ?? value["ytId"]?.youtubeURL
        {
            resolvedURL = externalURL
            isExternal = true
        } else {
            // Bare P2P infoHash streams without a direct HTTP URL are not playable on iOS.
            return nil
        }

        var headers: [String: String] = [:]
        if let requestHeaders = value["behaviorHints"]?["proxyHeaders"]?["request"]?.objectValue {
            for (headerKey, headerVal) in requestHeaders {
                if let headerString = headerVal.nonEmptyString {
                    headers[headerKey] = headerString
                }
            }
        }

        let name = value["name"]?.nonEmptyString ?? "Play"
        let description = value["description"]?.nonEmptyString
            ?? value["title"]?.nonEmptyString
            ?? ""
        let label = description.isEmpty ? name : "\(name)  ·  \(description)"
        let bingeGroup = value["behaviorHints"]?["bingeGroup"]?.nonEmptyString
        let subtitles = (value["subtitles"]?.arrayValue ?? []).compactMap(parseSubtitle)

        return StreamSource(
            addonName: addonName,
            bingeGroup: bingeGroup,
            name: name,
            description: description,
            label: label,
            url: resolvedURL,
            external: isExternal,
            headers: headers,
            subtitles: subtitles,
            providerURL: providerURL
        )
    }
}
