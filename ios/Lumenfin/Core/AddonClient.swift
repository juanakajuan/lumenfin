import Foundation

public enum AddonClientError: LocalizedError, Sendable {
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

private final class AddonRedirectGuard: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    private static let maxRedirects = 5

    private let lock = NSLock()
    private var redirectCount = 0
    private var sawHTTPS: Bool
    private var sawRemote: Bool
    private var _blockedReason: String?

    init(initialURL: URL) {
        self.sawHTTPS = initialURL.scheme?.lowercased() == "https"
        self.sawRemote = !initialURL.isLoopbackHost
        super.init()
    }

    var blockedReason: String? {
        lock.lock()
        defer { lock.unlock() }
        return _blockedReason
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
            if !responseURL.isLoopbackHost {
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
        if sawRemote && nextURL.isLoopbackHost {
            _blockedReason = "Blocked redirect to loopback host."
            lock.unlock()
            completionHandler(nil)
            return
        }

        redirectCount += 1
        if nextScheme == "https" {
            sawHTTPS = true
        }
        if !nextURL.isLoopbackHost {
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

public enum AddonFetchKind: Hashable, Sendable {
    case manifest
    case directory
    case catalog
    case meta
    case stream
    case releaseStream
    case subtitles

    public var timeoutSeconds: TimeInterval {
        switch self {
        case .manifest: return 10
        case .directory: return 12
        case .catalog: return 10
        case .meta: return 8
        case .stream: return 15
        case .releaseStream: return 8
        case .subtitles: return 7
        }
    }

    public var cacheTTL: Duration? {
        switch self {
        case .manifest, .releaseStream:
            return nil
        case .directory:
            return .seconds(300)
        case .catalog:
            return .seconds(180)
        case .meta:
            return .seconds(300)
        case .stream:
            return .seconds(45)
        case .subtitles:
            return .seconds(60)
        }
    }
}

public enum AddonBreakerDecision: Equatable, Sendable {
    case allow
    case allowHalfOpenProbe
    case rejectOpen
}

public actor AddonCircuitBreaker {
    private static let failureThreshold = 2
    private static let hedgeDeprioritizeThreshold = 2
    private static let maxTrackedAddons = 256

    private struct AddonHealth {
        var consecutiveFailures: Int = 0
        var openUntil: ContinuousClock.Instant?
        var halfOpenProbeInFlight: Bool = false
        var slowHedges: Int = 0
        var deprioritizedUntil: ContinuousClock.Instant?
    }

    private let cooldown: Duration
    private let deprioritizeDuration: Duration
    private var entries: [String: AddonHealth] = [:]

    public init(
        cooldown: Duration = .seconds(30),
        deprioritizeDuration: Duration = .seconds(30)
    ) {
        self.cooldown = cooldown
        self.deprioritizeDuration = deprioritizeDuration
    }

    public func check(key: String, now: ContinuousClock.Instant = .now) -> AddonBreakerDecision {
        guard var entry = entries[key] else {
            return .allow
        }
        if let until = entry.openUntil {
            if now < until {
                return .rejectOpen
            }
            if entry.halfOpenProbeInFlight {
                return .rejectOpen
            }
            entry.halfOpenProbeInFlight = true
            entries[key] = entry
            return .allowHalfOpenProbe
        }
        return .allow
    }

    public func healthRank(key: String, now: ContinuousClock.Instant = .now) -> Int {
        guard let entry = entries[key] else {
            return 0
        }
        if let until = entry.openUntil, now < until {
            return 2
        }
        if entry.halfOpenProbeInFlight {
            return 2
        }
        if let until = entry.deprioritizedUntil, now < until {
            return 1
        }
        return 0
    }

    public func isOpen(key: String, now: ContinuousClock.Instant = .now) -> Bool {
        guard let until = entries[key]?.openUntil else { return false }
        return now < until
    }

    public func recordSuccess(key: String) {
        guard var entry = entries[key] else { return }
        entry.consecutiveFailures = 0
        entry.openUntil = nil
        entry.halfOpenProbeInFlight = false
        entry.slowHedges = 0
        entry.deprioritizedUntil = nil
        entries[key] = entry
    }

    public func recordReachableClientError(key: String) {
        guard var entry = entries[key] else { return }
        entry.consecutiveFailures = 0
        entry.openUntil = nil
        entry.halfOpenProbeInFlight = false
        entries[key] = entry
    }

    public func recordFailure(
        key: String,
        isTimeout: Bool,
        now: ContinuousClock.Instant = .now
    ) {
        pruneIfNeeded(now: now)
        var entry = entries[key] ?? AddonHealth()
        if entry.halfOpenProbeInFlight {
            entry.halfOpenProbeInFlight = false
            entry.consecutiveFailures = Self.failureThreshold
            entry.openUntil = now.advanced(by: cooldown)
            entries[key] = entry
            return
        }
        entry.consecutiveFailures += 1
        if isTimeout || entry.consecutiveFailures >= Self.failureThreshold {
            entry.openUntil = now.advanced(by: cooldown)
        }
        entries[key] = entry
    }

    public func recordSlowHedge(key: String, now: ContinuousClock.Instant = .now) {
        pruneIfNeeded(now: now)
        var entry = entries[key] ?? AddonHealth()
        entry.slowHedges += 1
        if entry.slowHedges >= Self.hedgeDeprioritizeThreshold {
            entry.deprioritizedUntil = now.advanced(by: deprioritizeDuration)
        }
        entries[key] = entry
    }

    public func releaseProbe(key: String) {
        guard var entry = entries[key] else { return }
        entry.halfOpenProbeInFlight = false
        entries[key] = entry
    }

    public func reset(key: String) {
        entries.removeValue(forKey: key)
    }

    public func clear() {
        entries.removeAll()
    }

    private func pruneIfNeeded(now: ContinuousClock.Instant) {
        guard entries.count >= Self.maxTrackedAddons else { return }
        entries = entries.filter { _, health in
            health.halfOpenProbeInFlight
                || (health.openUntil.map { now < $0 } ?? false)
                || (health.deprioritizedUntil.map { now < $0 } ?? false)
        }
        if entries.count >= Self.maxTrackedAddons {
            entries.removeAll(keepingCapacity: true)
        }
    }
}

private actor AddonResponseCache {
    struct CacheKey: Hashable {
        let kind: AddonFetchKind
        let url: URL
    }

    struct Entry {
        let value: JSONValue
        let expiresAt: ContinuousClock.Instant
        var lastUsed: ContinuousClock.Instant
    }

    private struct InFlightRequest {
        let token: UUID
        let task: Task<Void, Never>
        var waiters: [UUID: CheckedContinuation<JSONValue, any Error>]
    }

    private var entries: [CacheKey: Entry] = [:]
    private var inFlight: [CacheKey: InFlightRequest] = [:]
    private let maxEntries: Int
    private let ttlOverride: Duration?

    init(maxEntries: Int = 512, ttlOverride: Duration? = nil) {
        self.maxEntries = max(1, maxEntries)
        self.ttlOverride = ttlOverride
    }

    private func effectiveTTL(for kind: AddonFetchKind) -> Duration? {
        guard let base = kind.cacheTTL else { return nil }
        return ttlOverride ?? base
    }

    func cachedValue(kind: AddonFetchKind, for url: URL) -> JSONValue? {
        guard effectiveTTL(for: kind) != nil else { return nil }
        let key = CacheKey(kind: kind, url: url)
        guard var entry = entries[key] else { return nil }
        let now = ContinuousClock.now
        if now >= entry.expiresAt {
            entries.removeValue(forKey: key)
            return nil
        }
        entry.lastUsed = now
        entries[key] = entry
        return entry.value
    }

    func store(_ value: JSONValue, kind: AddonFetchKind, for url: URL, ttl: Duration) {
        let key = CacheKey(kind: kind, url: url)
        let now = ContinuousClock.now
        if entries.count >= maxEntries {
            entries = entries.filter { $0.value.expiresAt > now }
            while entries.count >= maxEntries {
                guard let oldestKey = entries.min(by: { $0.value.lastUsed < $1.value.lastUsed })?.key else {
                    break
                }
                entries.removeValue(forKey: oldestKey)
            }
        }
        entries[key] = Entry(
            value: value,
            expiresAt: now.advanced(by: ttl),
            lastUsed: now
        )
    }

    func invalidate() {
        entries.removeAll()
    }

    private func registerWaiter(
        key: CacheKey,
        ttl: Duration,
        waiterId: UUID,
        continuation: CheckedContinuation<JSONValue, any Error>,
        loader: @escaping @Sendable () async throws -> JSONValue
    ) {
        if Task.isCancelled {
            continuation.resume(throwing: CancellationError())
            return
        }
        if var existing = inFlight[key] {
            existing.waiters[waiterId] = continuation
            inFlight[key] = existing
            return
        }
        let token = UUID()
        let task = Task {
            let result: Result<JSONValue, any Error>
            do {
                result = .success(try await loader())
            } catch {
                result = .failure(error)
            }
            await self.finishInFlight(key: key, token: token, ttl: ttl, result: result)
        }
        inFlight[key] = InFlightRequest(
            token: token,
            task: task,
            waiters: [waiterId: continuation]
        )
    }

    private func cancelWaiter(key: CacheKey, waiterId: UUID) {
        guard var existing = inFlight[key],
              let continuation = existing.waiters.removeValue(forKey: waiterId)
        else {
            return
        }
        if existing.waiters.isEmpty {
            inFlight.removeValue(forKey: key)
            existing.task.cancel()
        } else {
            inFlight[key] = existing
        }
        continuation.resume(throwing: CancellationError())
    }

    private func finishInFlight(
        key: CacheKey,
        token: UUID,
        ttl: Duration,
        result: Result<JSONValue, any Error>
    ) {
        guard let existing = inFlight[key], existing.token == token else {
            return
        }
        inFlight.removeValue(forKey: key)
        if case .success(let value) = result {
            store(value, kind: key.kind, for: key.url, ttl: ttl)
        }
        for continuation in existing.waiters.values {
            continuation.resume(with: result)
        }
    }

    func coalescedFetch(
        kind: AddonFetchKind,
        for url: URL,
        bypassCache: Bool = false,
        loader: @escaping @Sendable () async throws -> JSONValue
    ) async throws -> JSONValue {
        guard let ttl = effectiveTTL(for: kind), !bypassCache || kind == .stream else {
            return try await loader()
        }
        if bypassCache {
            entries.removeValue(forKey: CacheKey(kind: kind, url: url))
        }
        if let hit = cachedValue(kind: kind, for: url) {
            return hit
        }
        if Task.isCancelled {
            throw CancellationError()
        }
        let key = CacheKey(kind: kind, url: url)
        let waiterId = UUID()
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                registerWaiter(
                    key: key,
                    ttl: ttl,
                    waiterId: waiterId,
                    continuation: continuation,
                    loader: loader
                )
            }
        } onCancel: {
            Task {
                await self.cancelWaiter(key: key, waiterId: waiterId)
            }
        }
    }
}

public final class AddonClient: Sendable {
    public static let defaultCinemetaManifestURL = "https://v3-cinemeta.strem.io/manifest.json"
    public static let defaultMetaHedgeDelay: Duration = .milliseconds(250)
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
    private let responseCache: AddonResponseCache
    private let circuitBreaker: AddonCircuitBreaker

    public init(
        session: URLSession? = nil,
        circuitBreaker: AddonCircuitBreaker = AddonCircuitBreaker(),
        cacheTTLOverride: Duration? = nil,
        maxCacheEntries: Int = 512
    ) {
        self.session = session ?? Self.defaultSession
        self.circuitBreaker = circuitBreaker
        self.responseCache = AddonResponseCache(
            maxEntries: maxCacheEntries,
            ttlOverride: cacheTTLOverride
        )
    }

    func isolatedClient() -> AddonClient {
        AddonClient(session: session)
    }

    public func invalidateCache() async {
        await responseCache.invalidate()
    }

    public func resetAddonState(addonURL: URL) async {
        await circuitBreaker.reset(key: addonURL.absoluteString)
        await responseCache.invalidate()
    }

    public func isCircuitOpen(for addonURL: URL) async -> Bool {
        await circuitBreaker.isOpen(key: addonURL.absoluteString)
    }

    public func normalizeManifestURL(_ input: String) throws -> URL {
        try Self.normalizeManifestURL(input)
    }

    public static func normalizeManifestURL(_ input: String) throws -> URL {
        let trimmed = input.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw AddonClientError.invalidManifestURL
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
            throw AddonClientError.invalidManifestURL
        }

        let isLoopback = NetworkSecurity.isLoopback(host: host)
        let schemeAllowed = scheme == "https" || (isLoopback && scheme == "http")
        guard schemeAllowed, components.path.hasSuffix("/manifest.json") else {
            throw AddonClientError.invalidManifestURL
        }

        components.fragment = nil
        guard let normalized = components.url else {
            throw AddonClientError.invalidManifestURL
        }
        return normalized
    }

    public func installAddon(from rawInput: String) async throws -> Addon {
        let manifestURL = try normalizeManifestURL(rawInput)
        let root = try await fetchJSON(from: manifestURL, kind: .manifest, addonKey: nil)
        return try parseManifest(url: manifestURL, value: root)
    }

    public func fetchCatalog(
        addon: Addon,
        catalog: AddonCatalog,
        search: String? = nil,
        genre: String? = nil,
        skip: Int = 0,
        bypassCache: Bool = false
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
        let root = try await fetchJSON(
            from: url,
            kind: .catalog,
            addonKey: addon.url.absoluteString,
            bypassCache: bypassCache
        )
        guard let entries = root["metas"]?.arrayValue ?? root["metasDetailed"]?.arrayValue else {
            throw AddonClientError.missingPayload("catalog metas")
        }
        return entries.compactMap { parseMeta($0, fallbackKind: catalog.kind) }
    }

    public func fetchMeta(
        addon: Addon,
        kind: String,
        id: String,
        bypassCache: Bool = false
    ) async throws -> MediaMeta {
        let url = try buildEndpoint(
            for: addon,
            resource: "meta",
            kind: kind,
            id: id,
            extras: []
        )
        let root = try await fetchJSON(
            from: url,
            kind: .meta,
            addonKey: addon.url.absoluteString,
            bypassCache: bypassCache
        )
        guard let metaValue = root["meta"],
              let parsed = parseMeta(metaValue, fallbackKind: kind)
        else {
            throw AddonClientError.missingPayload("meta")
        }
        return parsed
    }

    public static func canLookupMeta(addons: [Addon], request: MetaRequest) -> Bool {
        func supported(_ id: String) -> Bool {
            lookupKinds(request.kind).contains { kind in
                addons.contains { $0.supports(resource: "meta", kind: kind, id: id) }
            }
        }
        if supported(request.id) {
            return true
        }
        if let imdb = request.imdbId.flatMap(ImdbId.parse), supported(imdb) {
            return true
        }
        if request.name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return false
        }
        let canSearch = addons.contains { addon in
            addon.catalogs.contains { catalog in
                catalog.search
                    && catalog.required.allSatisfy { $0 == "search" }
                    && kindsMatch(request.kind, catalog.kind)
            }
        }
        let hasProvider = addons.contains { addon in
            addon.resources.contains { resource in
                resource.name == "meta"
                    && (resource.types.isEmpty
                        || resource.types.contains { kindsMatch(request.kind, $0) })
            }
        }
        return canSearch && hasProvider
    }

    public func fetchMetaFromAddons(
        addons: [Addon],
        request: MetaRequest,
        bypassCache: Bool = false,
        hedgeDelay: Duration = AddonClient.defaultMetaHedgeDelay
    ) async throws -> MediaMeta {
        do {
            return try await fetchMetaFromAddonsDirect(
                addons: addons,
                kind: request.kind,
                id: request.id,
                bypassCache: bypassCache,
                hedgeDelay: hedgeDelay
            )
        } catch {
            if addons.contains(where: { $0.supports(resource: "meta", kind: request.kind, id: request.id) }) {
                throw error
            }
            if let resolved = await resolveMetaRequest(
                addons: addons,
                request: request,
                bypassCache: bypassCache,
                hedgeDelay: hedgeDelay
            ) {
                return resolved
            }
            throw error
        }
    }

    public func fetchMetaFromAddons(
        addons: [Addon],
        kind: String,
        id: String,
        bypassCache: Bool = false,
        hedgeDelay: Duration = AddonClient.defaultMetaHedgeDelay
    ) async throws -> MediaMeta {
        try await fetchMetaFromAddons(
            addons: addons,
            request: MetaRequest(kind: kind, id: id),
            bypassCache: bypassCache,
            hedgeDelay: hedgeDelay
        )
    }

    private func resolveMetaRequest(
        addons: [Addon],
        request: MetaRequest,
        bypassCache: Bool,
        hedgeDelay: Duration
    ) async -> MediaMeta? {
        var tried: Set<String> = [request.id]
        if let meta = await fetchResolvedMeta(
            addons: addons,
            request: request,
            id: request.id,
            candidateKind: nil,
            bypassCache: bypassCache,
            hedgeDelay: hedgeDelay
        ) {
            return meta
        }
        if let imdb = request.imdbId.flatMap(ImdbId.parse), tried.insert(imdb).inserted {
            if let meta = await fetchResolvedMeta(
                addons: addons,
                request: request,
                id: imdb,
                candidateKind: nil,
                bypassCache: bypassCache,
                hedgeDelay: hedgeDelay
            ) {
                return meta
            }
        }
        let wantedName = Self.normalizeTitle(request.name)
        guard !wantedName.isEmpty else {
            return nil
        }
        let wantedYear = request.year.flatMap(Self.parseYear)
        var candidates: [(score: Int, order: Int, id: String, kind: String)] = []
        var order = 0
        for addon in addons {
            for catalog in addon.catalogs {
                guard catalog.search,
                      catalog.required.allSatisfy({ $0 == "search" }),
                      Self.kindsMatch(request.kind, catalog.kind)
                else {
                    continue
                }
                guard !Task.isCancelled else { return nil }
                guard let items = try? await fetchCatalog(
                    addon: addon,
                    catalog: catalog,
                    search: request.name.trimmingCharacters(in: .whitespacesAndNewlines),
                    genre: nil,
                    skip: 0
                ) else {
                    continue
                }
                for item in items {
                    guard Self.normalizeTitle(item.name) == wantedName,
                          Self.kindsMatch(request.kind, item.kind)
                    else {
                        continue
                    }
                    let itemYear = item.year.flatMap(Self.parseYear)
                    let score: Int
                    switch (wantedYear, itemYear) {
                    case let (wanted?, actual?) where wanted == actual:
                        score = 2
                    case (.some, .some):
                        continue
                    case (.some, .none):
                        score = 1
                    case (.none, _):
                        score = 2
                    }
                    var ids = [item.id]
                    if let imdb = item.imdbId.flatMap(ImdbId.parse), !ids.contains(imdb) {
                        ids.append(imdb)
                    }
                    for id in ids where !tried.contains(id) {
                        candidates.append((score: score, order: order, id: id, kind: item.kind))
                        order += 1
                    }
                }
            }
        }
        candidates.sort { lhs, rhs in
            if lhs.score != rhs.score {
                return lhs.score > rhs.score
            }
            return lhs.order < rhs.order
        }
        for candidate in candidates {
            guard !Task.isCancelled else { return nil }
            guard tried.insert(candidate.id).inserted else { continue }
            if let meta = await fetchResolvedMeta(
                addons: addons,
                request: request,
                id: candidate.id,
                candidateKind: candidate.kind,
                bypassCache: bypassCache,
                hedgeDelay: hedgeDelay
            ) {
                return meta
            }
        }
        return nil
    }

    private func fetchResolvedMeta(
        addons: [Addon],
        request: MetaRequest,
        id: String,
        candidateKind: String?,
        bypassCache: Bool,
        hedgeDelay: Duration
    ) async -> MediaMeta? {
        var kinds = Self.lookupKinds(request.kind)
        if let candidateKind {
            for kind in Self.lookupKinds(candidateKind) where !kinds.contains(kind) {
                kinds.append(kind)
            }
        }
        for kind in kinds {
            guard !Task.isCancelled else { return nil }
            guard addons.contains(where: { $0.supports(resource: "meta", kind: kind, id: id) }) else {
                continue
            }
            if let meta = try? await fetchMetaFromAddonsDirect(
                addons: addons,
                kind: kind,
                id: id,
                bypassCache: bypassCache,
                hedgeDelay: hedgeDelay
            ) {
                return Self.rebaseResolvedMeta(meta, request: request)
            }
        }
        return nil
    }

    internal static func rebaseResolvedMeta(_ meta: MediaMeta, request: MetaRequest) -> MediaMeta {
        let resolvedId = meta.id
        var videos = meta.videos
        var defaultVideo = meta.defaultVideo
        var imdbId = meta.imdbId
        var id = meta.id

        if resolvedId != request.id {
            let oldPrefix = "\(resolvedId):"
            let newPrefix = "\(request.id):"
            videos = meta.videos.map { video in
                let rebasedVideoId: String
                if video.id.hasPrefix(oldPrefix) {
                    rebasedVideoId = newPrefix + video.id.dropFirst(oldPrefix.count)
                } else if video.id == resolvedId {
                    rebasedVideoId = request.id
                } else {
                    rebasedVideoId = video.id
                }
                guard rebasedVideoId != video.id else { return video }
                return VideoEpisode(
                    id: rebasedVideoId,
                    title: video.title,
                    season: video.season,
                    episode: video.episode,
                    released: video.released,
                    description: video.description,
                    thumbnail: video.thumbnail,
                    runtime: video.runtime,
                    rating: video.rating
                )
            }
            if let currentDefault = defaultVideo {
                if currentDefault.hasPrefix(oldPrefix) {
                    defaultVideo = newPrefix + currentDefault.dropFirst(oldPrefix.count)
                } else if currentDefault == resolvedId {
                    defaultVideo = request.id
                }
            }
            if imdbId == nil, let parsed = ImdbId.parse(resolvedId) {
                imdbId = parsed
            }
            id = request.id
        }

        return MediaMeta(
            id: id,
            kind: request.kind,
            name: meta.name,
            imdbId: imdbId,
            poster: meta.poster,
            background: meta.background,
            logo: meta.logo,
            description: meta.description,
            year: meta.year,
            rating: meta.rating,
            genres: meta.genres,
            videos: videos,
            defaultVideo: defaultVideo,
            runtime: meta.runtime,
            cast: meta.cast,
            castMembers: meta.castMembers,
            directors: meta.directors,
            posterShape: meta.posterShape,
            writers: meta.writers,
            awards: meta.awards,
            trailer: meta.trailer,
            trailers: meta.trailers,
            status: meta.status,
            released: meta.released,
            certification: meta.certification,
            country: meta.country,
            originalLanguage: meta.originalLanguage
        )
    }

    private static func lookupKinds(_ kind: String) -> [String] {
        switch kind {
        case "tv", "anime":
            return [kind, "series"]
        default:
            return [kind]
        }
    }

    private static func kindsMatch(_ left: String, _ right: String) -> Bool {
        func isEpisodic(_ kind: String) -> Bool {
            kind == "series" || kind == "anime" || kind == "tv"
        }
        return left == right || (isEpisodic(left) && isEpisodic(right))
    }

    internal static func normalizeTitle(_ raw: String) -> String {
        var normalized = ""
        normalized.reserveCapacity(raw.count)
        var pendingSpace = false
        for scalar in raw.lowercased().unicodeScalars {
            if CharacterSet.alphanumerics.contains(scalar) {
                if pendingSpace && !normalized.isEmpty {
                    normalized.append(" ")
                }
                pendingSpace = false
                normalized.unicodeScalars.append(scalar)
            } else {
                pendingSpace = true
            }
        }
        return normalized
    }

    internal static func parseYear(_ raw: String) -> Int? {
        let bytes = Array(raw.utf8)
        guard bytes.count >= 4 else { return nil }
        for start in 0...(bytes.count - 4) {
            let slice = bytes[start..<(start + 4)]
            if slice.allSatisfy({ $0 >= 48 && $0 <= 57 }),
               let text = String(bytes: slice, encoding: .ascii),
               let year = Int(text)
            {
                return year
            }
        }
        return nil
    }

    private func fetchMetaFromAddonsDirect(
        addons: [Addon],
        kind: String,
        id: String,
        bypassCache: Bool = false,
        hedgeDelay: Duration = AddonClient.defaultMetaHedgeDelay
    ) async throws -> MediaMeta {
        let supporting = addons.filter {
            $0.supports(resource: "meta", kind: kind, id: id)
        }
        guard !supporting.isEmpty else {
            throw AddonClientError.missingPayload("meta")
        }

        let now = ContinuousClock.now
        var ranked: [(index: Int, rank: Int, addon: Addon)] = []
        ranked.reserveCapacity(supporting.count)
        for (index, addon) in supporting.enumerated() {
            let rank = await circuitBreaker.healthRank(key: addon.url.absoluteString, now: now)
            ranked.append((index: index, rank: rank, addon: addon))
        }
        ranked.sort { lhs, rhs in
            if lhs.rank != rhs.rank {
                return lhs.rank < rhs.rank
            }
            return lhs.index < rhs.index
        }
        let ordered = ranked.map(\.addon)

        if !bypassCache {
            for addon in ordered {
                if let url = try? buildEndpoint(for: addon, resource: "meta", kind: kind, id: id, extras: []),
                   let cached = await responseCache.cachedValue(kind: .meta, for: url),
                   let metaValue = cached["meta"],
                   let parsed = parseMeta(metaValue, fallbackKind: kind)
                {
                    return parsed
                }
            }
        }

        if ordered.count == 1 {
            return try await fetchMeta(addon: ordered[0], kind: kind, id: id, bypassCache: bypassCache)
        }

        let primaryAddon = ordered[0]
        let secondaryAddon = ordered[1]

        enum HedgedOutcome: Sendable {
            case primary(Result<MediaMeta, any Error>)
            case secondary(Result<MediaMeta, any Error>)
            case hedgeTimer
        }

        var firstError: (any Error)?
        let hedgedResult: MediaMeta? = await withTaskGroup(of: HedgedOutcome.self) { group in
            group.addTask {
                do {
                    let meta = try await self.fetchMeta(
                        addon: primaryAddon,
                        kind: kind,
                        id: id,
                        bypassCache: bypassCache
                    )
                    return .primary(.success(meta))
                } catch {
                    return .primary(.failure(error))
                }
            }

            group.addTask {
                try? await Task.sleep(for: hedgeDelay)
                return .hedgeTimer
            }

            var secondaryStarted = false
            var primaryFinished = false

            while let event = await group.next() {
                switch event {
                case .primary(.success(let meta)):
                    group.cancelAll()
                    return meta
                case .primary(.failure(let error)):
                    primaryFinished = true
                    if firstError == nil {
                        firstError = error
                    }
                    if !secondaryStarted {
                        secondaryStarted = true
                        group.addTask {
                            do {
                                let meta = try await self.fetchMeta(
                                    addon: secondaryAddon,
                                    kind: kind,
                                    id: id,
                                    bypassCache: bypassCache
                                )
                                return .secondary(.success(meta))
                            } catch {
                                return .secondary(.failure(error))
                            }
                        }
                    }
                case .hedgeTimer:
                    if !primaryFinished && !secondaryStarted {
                        secondaryStarted = true
                        group.addTask {
                            do {
                                let meta = try await self.fetchMeta(
                                    addon: secondaryAddon,
                                    kind: kind,
                                    id: id,
                                    bypassCache: bypassCache
                                )
                                return .secondary(.success(meta))
                            } catch {
                                return .secondary(.failure(error))
                            }
                        }
                    }
                case .secondary(.success(let meta)):
                    if !primaryFinished {
                        await self.circuitBreaker.recordSlowHedge(key: primaryAddon.url.absoluteString)
                    }
                    group.cancelAll()
                    return meta
                case .secondary(.failure(let error)):
                    if firstError == nil {
                        firstError = error
                    }
                }
            }
            return nil
        }

        if let hedgedResult {
            return hedgedResult
        }

        for addon in ordered.dropFirst(2) {
            guard !Task.isCancelled else { throw CancellationError() }
            do {
                return try await fetchMeta(addon: addon, kind: kind, id: id, bypassCache: bypassCache)
            } catch {
                if firstError == nil {
                    firstError = error
                }
            }
        }

        throw firstError ?? AddonClientError.missingPayload("meta")
    }

    public func fetchStreams(
        addon: Addon,
        kind: String,
        videoId: String,
        bypassCache: Bool = false
    ) async throws -> [StreamSource] {
        try await fetchStreamsInternal(
            addon: addon,
            kind: kind,
            videoId: videoId,
            fetchKind: .stream,
            bypassCache: bypassCache
        )
    }

    public func fetchReleaseStreams(
        addon: Addon,
        kind: String,
        videoId: String
    ) async throws -> [StreamSource] {
        try await fetchStreamsInternal(
            addon: addon,
            kind: kind,
            videoId: videoId,
            fetchKind: .releaseStream,
            bypassCache: true
        )
    }

    private func fetchStreamsInternal(
        addon: Addon,
        kind: String,
        videoId: String,
        fetchKind: AddonFetchKind,
        bypassCache: Bool
    ) async throws -> [StreamSource] {
        let url = try buildEndpoint(
            for: addon,
            resource: "stream",
            kind: kind,
            id: videoId,
            extras: []
        )
        let root = try await fetchJSON(
            from: url,
            kind: fetchKind,
            addonKey: addon.url.absoluteString,
            bypassCache: bypassCache
        )
        guard let entries = root["streams"]?.arrayValue else {
            throw AddonClientError.missingPayload("streams")
        }
        let streams = entries.compactMap { parseStream($0, addonName: addon.name, providerURL: addon.url) }
        if !entries.isEmpty && streams.isEmpty {
            throw AddonClientError.noDirectStreams
        }
        return streams
    }

    public func fetchAddonDirectory(official: Bool) async throws -> [AddonListing] {
        let group = official ? "official" : "community"
        guard let url = URL(string: "https://v3-cinemeta.strem.io/addon_catalog/all/\(group).json") else {
            throw AddonClientError.invalidEndpointURL
        }
        let root = try await fetchJSON(from: url, kind: .directory, addonKey: nil)
        guard let entries = root["addons"]?.arrayValue else {
            throw AddonClientError.missingPayload("addons")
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
                configureURL: configureURL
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

    public func fetchSubtitles(
        addon: Addon,
        kind: String,
        videoId: String,
        bypassCache: Bool = false
    ) async throws -> [SubtitleTrack] {
        let url = try buildEndpoint(
            for: addon,
            resource: "subtitles",
            kind: kind,
            id: videoId,
            extras: []
        )
        let root = try await fetchJSON(
            from: url,
            kind: .subtitles,
            addonKey: addon.url.absoluteString,
            bypassCache: bypassCache
        )
        guard let entries = root["subtitles"]?.arrayValue else {
            return []
        }
        return entries.compactMap { parseSubtitle($0) }
    }

    private func fetchJSON(
        from url: URL,
        kind: AddonFetchKind,
        addonKey: String?,
        bypassCache: Bool = false
    ) async throws -> JSONValue {
        try await responseCache.coalescedFetch(kind: kind, for: url, bypassCache: bypassCache) { [session, circuitBreaker] in
            var isHalfOpenProbe = false
            if let addonKey {
                let decision = await circuitBreaker.check(key: addonKey)
                switch decision {
                case .allow:
                    break
                case .allowHalfOpenProbe:
                    isHalfOpenProbe = true
                case .rejectOpen:
                    throw AddonClientError.networkFailure("Add-on temporarily unavailable.")
                }
            }

            var request = URLRequest(url: url)
            request.httpMethod = "GET"
            request.timeoutInterval = kind.timeoutSeconds
            request.setValue("application/json", forHTTPHeaderField: "Accept")

            let redirectGuard = AddonRedirectGuard(initialURL: url)
            let data: Data
            let response: URLResponse
            do {
                (data, response) = try await session.data(for: request, delegate: redirectGuard)
            } catch is CancellationError {
                if let addonKey, isHalfOpenProbe {
                    await circuitBreaker.releaseProbe(key: addonKey)
                }
                throw CancellationError()
            } catch let error as URLError where error.code == .cancelled {
                if let addonKey, isHalfOpenProbe {
                    await circuitBreaker.releaseProbe(key: addonKey)
                }
                throw CancellationError()
            } catch let error as URLError where error.code == .timedOut {
                if let addonKey {
                    await circuitBreaker.recordFailure(key: addonKey, isTimeout: true)
                }
                throw AddonClientError.networkFailure("Add-on timed out.")
            } catch {
                if let addonKey {
                    await circuitBreaker.recordFailure(key: addonKey, isTimeout: false)
                }
                if let blocked = redirectGuard.blockedReason {
                    throw AddonClientError.networkFailure(blocked)
                }
                throw AddonClientError.networkFailure("Cannot reach add-on: \(error.localizedDescription)")
            }

            if let blocked = redirectGuard.blockedReason {
                if let addonKey {
                    await circuitBreaker.recordFailure(key: addonKey, isTimeout: false)
                }
                throw AddonClientError.networkFailure(blocked)
            }

            guard let http = response as? HTTPURLResponse else {
                if let addonKey {
                    await circuitBreaker.recordFailure(key: addonKey, isTimeout: false)
                }
                throw AddonClientError.invalidResponse
            }
            guard (200...299).contains(http.statusCode) else {
                if let addonKey {
                    let code = http.statusCode
                    if code >= 500 || code == 408 || code == 429 {
                        await circuitBreaker.recordFailure(key: addonKey, isTimeout: code == 408)
                    } else {
                        await circuitBreaker.recordReachableClientError(key: addonKey)
                    }
                }
                throw AddonClientError.httpStatus(http.statusCode)
            }
            if http.expectedContentLength > Int64(Self.maxResponseBytes) || data.count > Self.maxResponseBytes {
                if let addonKey {
                    await circuitBreaker.recordReachableClientError(key: addonKey)
                }
                throw AddonClientError.responseTooLarge
            }

            do {
                let parsed = try JSONValue.parse(from: data)
                if let addonKey {
                    await circuitBreaker.recordSuccess(key: addonKey)
                }
                return parsed
            } catch {
                if let addonKey {
                    await circuitBreaker.recordFailure(key: addonKey, isTimeout: false)
                }
                throw AddonClientError.invalidResponse
            }
        }
    }

    private func buildEndpoint(
        for addon: Addon,
        resource: String,
        kind: String,
        id: String,
        extras: [(String, String)]
    ) throws -> URL {
        if kind.isEmpty || kind == "." || kind == ".." || id.isEmpty || id == "." || id == ".." {
            throw AddonClientError.invalidIdentifier
        }

        guard var components = URLComponents(url: addon.url, resolvingAgainstBaseURL: false) else {
            throw AddonClientError.invalidEndpointURL
        }

        let manifestSuffix = "/manifest.json"
        var basePath = components.percentEncodedPath
        guard basePath.hasSuffix(manifestSuffix) else {
            throw AddonClientError.invalidEndpointURL
        }
        basePath.removeLast(manifestSuffix.count)

        guard let encodedResource = resource.addingPercentEncoding(withAllowedCharacters: Self.pathSegmentAllowed),
              let encodedKind = kind.addingPercentEncoding(withAllowedCharacters: Self.pathSegmentAllowed),
              let encodedId = id.addingPercentEncoding(withAllowedCharacters: Self.pathSegmentAllowed)
        else {
            throw AddonClientError.invalidEndpointURL
        }

        var fullPath = "\(basePath)/\(encodedResource)/\(encodedKind)/\(encodedId)"
        if !extras.isEmpty {
            let encodedPairs: [String] = try extras.map { key, value in
                guard let k = key.addingPercentEncoding(withAllowedCharacters: Self.extraValueAllowed),
                      let v = value.addingPercentEncoding(withAllowedCharacters: Self.extraValueAllowed)
                else {
                    throw AddonClientError.invalidEndpointURL
                }
                return "\(k)=\(v)"
            }
            fullPath += "/\(encodedPairs.joined(separator: "&"))"
        }
        fullPath += ".json"

        components.percentEncodedPath = fullPath
        components.fragment = nil
        guard let url = components.url else {
            throw AddonClientError.invalidEndpointURL
        }
        return url
    }

    private func parseManifest(url: URL, value: JSONValue) throws -> Addon {
        if value["behaviorHints"]?["configurationRequired"]?.boolValue == true {
            throw AddonClientError.configurationRequired
        }

        guard let manifestId = value["id"]?.nonEmptyString else {
            throw AddonClientError.invalidManifest
        }
        guard let name = value["name"]?.nonEmptyString else {
            throw AddonClientError.missingAddonName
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
            throw AddonClientError.invalidManifest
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

        let imdbId = value["imdb_id"]?.nonEmptyString ?? value["imdbId"]?.nonEmptyString

        return MediaMeta(
            id: id,
            kind: resolvedKind,
            name: name,
            imdbId: imdbId,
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
            thumbnail: value["thumbnail"]?.httpURL,
            runtime: value["runtime"]?.numberText,
            rating: value["imdbRating"]?.numberText ?? value["rating"]?.numberText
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

    internal func parseStream(_ value: JSONValue, addonName: String, providerURL: URL?) -> StreamSource? {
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
        let streamType = value["streamData"]?["type"]?.nonEmptyString?.lowercased()
        let informational = streamType == "error" || streamType == "statistic" || streamType == "info"

        return StreamSource(
            addonName: addonName,
            bingeGroup: bingeGroup,
            name: name,
            description: description,
            label: label,
            url: resolvedURL,
            external: isExternal,
            informational: informational,
            headers: headers,
            subtitles: subtitles,
            providerURL: providerURL
        )
    }
}
