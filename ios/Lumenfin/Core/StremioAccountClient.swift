import Foundation

public enum StremioAccountError: LocalizedError, Sendable {
    case invalidCredentials
    case apiError(String)
    case httpStatus(Int)
    case networkFailure(String)
    case invalidResponse

    public var errorDescription: String? {
        switch self {
        case .invalidCredentials:
            return "Enter both your Stremio email and password."
        case .apiError(let message):
            return message
        case .httpStatus(let code):
            return "Stremio API returned HTTP \(code)."
        case .networkFailure(let message):
            return message
        case .invalidResponse:
            return "Unexpected response from Stremio API."
        }
    }
}

public struct StremioLinkCode: Codable, Hashable, Sendable {
    public let code: String
    public let link: URL
    public let qrcode: URL?

    public init(code: String, link: URL, qrcode: URL? = nil) {
        self.code = code
        self.link = link
        self.qrcode = qrcode
    }
}

public struct StremioAuthSession: Codable, Hashable, Sendable {
    public let authKey: String
    public let email: String?

    public init(authKey: String, email: String? = nil) {
        self.authKey = authKey
        self.email = email
    }
}

public struct StremioLibraryItemState: Codable, Hashable, Sendable {
    public let mtimeMs: Int64?
    public let timeOffset: Double
    public let duration: Double
    public let flaggedWatched: Bool
    public let videoId: String?
    public let timesWatched: Int

    public init(
        mtimeMs: Int64? = nil,
        timeOffset: Double = 0,
        duration: Double = 0,
        flaggedWatched: Bool = false,
        videoId: String? = nil,
        timesWatched: Int = 0
    ) {
        self.mtimeMs = mtimeMs
        self.timeOffset = max(0, timeOffset)
        self.duration = max(0, duration)
        self.flaggedWatched = flaggedWatched
        self.videoId = videoId
        self.timesWatched = max(0, timesWatched)
    }
}

public struct StremioLibraryItem: Codable, Hashable, Sendable {
    public let meta: MediaMeta
    public let removed: Bool
    public let temp: Bool
    public let state: StremioLibraryItemState

    public init(
        meta: MediaMeta,
        removed: Bool = false,
        temp: Bool = false,
        state: StremioLibraryItemState = StremioLibraryItemState()
    ) {
        self.meta = meta
        self.removed = removed
        self.temp = temp
        self.state = state
    }
}

public struct StremioLibraryUploadItem: Codable, Hashable, Sendable {
    public let id: String
    public let kind: String
    public let name: String
    public let removed: Bool
    public let temp: Bool
    public let state: StremioLibraryItemState?

    public init(
        id: String,
        kind: String,
        name: String,
        removed: Bool = false,
        temp: Bool = false,
        state: StremioLibraryItemState? = nil
    ) {
        self.id = id
        self.kind = kind
        self.name = name
        self.removed = removed
        self.temp = temp
        self.state = state
    }
}

public final class StremioAccountClient: Sendable {
    private static let loginURL = URL(string: "https://api.strem.io/api/login")!
    private static let addonCollectionURL = URL(string: "https://api.strem.io/api/addonCollectionGet")!
    private static let datastoreGetURL = URL(string: "https://api.strem.io/api/datastoreGet")!
    private static let datastorePutURL = URL(string: "https://api.strem.io/api/datastorePut")!
    private static let linkCreateURL = URL(string: "https://link.stremio.com/api/v2/create?type=Create")!
    private static let linkReadBaseURL = "https://link.stremio.com/api/v2/read"

    private static let defaultSession: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 15
        config.timeoutIntervalForResource = 30
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        config.httpAdditionalHeaders = [
            "User-Agent": "Lumenfin-iOS/1.0",
            "Accept": "application/json",
        ]
        return URLSession(configuration: config)
    }()

    private static let iso8601FractionalStyle = Date.ISO8601FormatStyle(includingFractionalSeconds: true)

    private let session: URLSession

    public init(session: URLSession? = nil) {
        self.session = session ?? Self.defaultSession
    }

    public func login(email: String, password: String) async throws -> String {
        let trimmedEmail = email.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedEmail.isEmpty, !password.isEmpty else {
            throw StremioAccountError.invalidCredentials
        }

        let payload = LoginRequest(email: trimmedEmail, password: password, type: "Login")
        let result: LoginResult = try await post(to: Self.loginURL, body: payload)
        guard !result.authKey.isEmpty else {
            throw StremioAccountError.invalidResponse
        }
        return result.authKey
    }

    public func fetchAddons(authKey: String) async throws -> [String] {
        let payload = AddonCollectionRequest(
            type: "AddonCollectionGet",
            authKey: authKey,
            update: true
        )
        let result: AddonCollectionResult = try await post(to: Self.addonCollectionURL, body: payload)
        return result.addons.compactMap { descriptor in
            let url = descriptor.transportUrl?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return url.isEmpty ? nil : url
        }
    }

    public func createLinkCode() async throws -> StremioLinkCode {
        let result: CreateLinkCodeResult = try await get(from: Self.linkCreateURL)
        let trimmedCode = result.code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedCode.isEmpty,
              let linkURL = URL(string: result.link),
              Self.isTrustedStremioLinkURL(linkURL)
        else {
            throw StremioAccountError.apiError("Invalid sign-in link.")
        }

        let qrcodeURL = result.qrcode.flatMap { raw -> URL? in
            guard let url = URL(string: raw),
                  url.scheme?.lowercased() == "https"
            else {
                return nil
            }
            return url
        }

        return StremioLinkCode(code: trimmedCode, link: linkURL, qrcode: qrcodeURL)
    }

    public func readLinkCode(code: String) async throws -> StremioAuthSession? {
        let trimmedCode = code.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedCode.isEmpty else {
            throw StremioAccountError.apiError("Invalid link code.")
        }

        guard var components = URLComponents(string: Self.linkReadBaseURL) else {
            throw StremioAccountError.invalidResponse
        }
        components.queryItems = [
            URLQueryItem(name: "type", value: "Read"),
            URLQueryItem(name: "code", value: trimmedCode),
        ]
        guard let url = components.url else {
            throw StremioAccountError.invalidResponse
        }

        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.setValue("application/json", forHTTPHeaderField: "Accept")

        let (data, http) = try await perform(request)

        let decoder = JSONDecoder()
        if let envelope = try? decoder.decode(APIEnvelope<ReadLinkCodeResult>.self, from: data) {
            if let apiError = envelope.error {
                if Self.isLinkPendingError(apiError) {
                    return nil
                }
                let sanitized = apiError.rawMessage.flatMap(Self.sanitizeAPIError)
                throw StremioAccountError.apiError(sanitized ?? "Stremio API error.")
            }

            guard (200...299).contains(http.statusCode) else {
                throw StremioAccountError.httpStatus(http.statusCode)
            }

            guard let result = envelope.result,
                  let rawAuthKey = result.authKey?.trimmingCharacters(in: .whitespacesAndNewlines),
                  !rawAuthKey.isEmpty
            else {
                return nil
            }

            let trimmedEmail = result.user?.email?.trimmingCharacters(in: .whitespacesAndNewlines)
            return StremioAuthSession(
                authKey: rawAuthKey,
                email: trimmedEmail?.isEmpty == false ? trimmedEmail : nil
            )
        }

        guard (200...299).contains(http.statusCode) else {
            throw StremioAccountError.httpStatus(http.statusCode)
        }
        throw StremioAccountError.invalidResponse
    }

    public func fetchLibraryItems(authKey: String) async throws -> [StremioLibraryItem] {
        let payload = DatastoreGetRequest(
            type: "DatastoreGet",
            authKey: authKey,
            collection: "libraryItem",
            all: true
        )
        let items: [LibraryItemDTO] = try await post(to: Self.datastoreGetURL, body: payload)
        return items.compactMap { item in
            guard let id = item.id?.trimmingCharacters(in: .whitespacesAndNewlines), !id.isEmpty,
                  let name = item.name?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty,
                  let kind = item.type?.trimmingCharacters(in: .whitespacesAndNewlines),
                  kind == "movie" || kind == "series"
            else {
                return nil
            }
            let posterURL = item.poster.flatMap { raw -> URL? in
                guard let url = URL(string: raw),
                      let scheme = url.scheme?.lowercased(),
                      scheme == "http" || scheme == "https"
                else {
                    return nil
                }
                return url
            }
            let meta = MediaMeta(
                id: id,
                kind: kind,
                name: name,
                poster: posterURL,
                year: item.year?.textValue
            )
            let rawState = item.state
            let state = StremioLibraryItemState(
                mtimeMs: item.mtime?.epochMilliseconds,
                timeOffset: Double(rawState?.timeOffset?.milliseconds ?? 0) / 1000.0,
                duration: Double(rawState?.duration?.milliseconds ?? 0) / 1000.0,
                flaggedWatched: (rawState?.flaggedWatched?.intValue ?? 0) > 0,
                videoId: rawState?.videoId?.textValue,
                timesWatched: rawState?.timesWatched?.intValue ?? 0
            )
            return StremioLibraryItem(
                meta: meta,
                removed: item.removed?.boolValue ?? false,
                temp: item.temp?.boolValue ?? false,
                state: state
            )
        }
    }

    public func fetchLibrary(authKey: String) async throws -> [MediaMeta] {
        let items = try await fetchLibraryItems(authKey: authKey)
        return items.compactMap { item in
            if item.removed || item.temp {
                return nil
            }
            return item.meta
        }
    }

    public func putLibraryItems(authKey: String, items: [StremioLibraryUploadItem]) async throws {
        let trimmedAuthKey = authKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedAuthKey.isEmpty else {
            throw StremioAccountError.apiError("No Stremio account is linked.")
        }
        guard !items.isEmpty else {
            return
        }

        let nowISO = Self.iso8601FractionalStyle.format(Date())
        let changes = items.map { item -> DatastorePutChange in
            let timeOffsetMs = Self.secondsToMilliseconds(item.state?.timeOffset ?? 0)
            let durationMs = Self.secondsToMilliseconds(item.state?.duration ?? 0)
            let flaggedWatched = (item.state?.flaggedWatched ?? false) ? 1 : 0
            let timesWatched = max(0, item.state?.timesWatched ?? 0)
            let mtimeISO: String
            if let mtimeMs = item.state?.mtimeMs {
                let date = Date(timeIntervalSince1970: Double(mtimeMs) / 1000.0)
                mtimeISO = Self.iso8601FractionalStyle.format(date)
            } else {
                mtimeISO = nowISO
            }

            return DatastorePutChange(
                id: item.id,
                ctime: nowISO,
                mtime: mtimeISO,
                type: item.kind,
                name: item.name,
                posterShape: "poster",
                removed: item.removed,
                temp: item.temp,
                state: DatastorePutState(
                    timeWatched: 0,
                    timeOffset: timeOffsetMs,
                    overallTimeWatched: 0,
                    timesWatched: timesWatched,
                    flaggedWatched: flaggedWatched,
                    duration: durationMs,
                    videoId: item.state?.videoId,
                    noNotif: false
                ),
                behaviorHints: [:]
            )
        }

        let payload = DatastorePutRequest(
            type: "DatastorePut",
            authKey: trimmedAuthKey,
            collection: "libraryItem",
            changes: changes
        )
        let result: DatastorePutResult = try await post(to: Self.datastorePutURL, body: payload)
        guard result.success else {
            throw StremioAccountError.invalidResponse
        }
    }

    // MARK: - Typed Request / Response Models

    private func get<ResultPayload: Decodable & Sendable>(
        from url: URL
    ) async throws -> ResultPayload {
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        return try await decodeEnvelope(from: request)
    }

    private func post<RequestBody: Encodable & Sendable, ResultPayload: Decodable & Sendable>(
        to url: URL,
        body: RequestBody
    ) async throws -> ResultPayload {
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.httpBody = try JSONEncoder().encode(body)
        return try await decodeEnvelope(from: request)
    }

    private func perform(_ request: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: request)
        } catch is CancellationError {
            throw CancellationError()
        } catch let error as URLError where error.code == .cancelled {
            throw CancellationError()
        } catch let error as URLError where error.code == .timedOut {
            throw StremioAccountError.networkFailure("Stremio API request timed out.")
        } catch {
            throw StremioAccountError.networkFailure("Could not reach Stremio API: \(error.localizedDescription)")
        }

        guard let http = response as? HTTPURLResponse else {
            throw StremioAccountError.invalidResponse
        }
        return (data, http)
    }

    private func decodeEnvelope<ResultPayload: Decodable & Sendable>(
        from request: URLRequest
    ) async throws -> ResultPayload {
        let (data, http) = try await perform(request)

        let decoder = JSONDecoder()
        if let envelope = try? decoder.decode(APIEnvelope<ResultPayload>.self, from: data) {
            if let apiError = envelope.error {
                let sanitized = apiError.rawMessage.flatMap(Self.sanitizeAPIError)
                throw StremioAccountError.apiError(sanitized ?? "Stremio API error.")
            }
            guard (200...299).contains(http.statusCode) else {
                throw StremioAccountError.httpStatus(http.statusCode)
            }
            guard let result = envelope.result else {
                throw StremioAccountError.invalidResponse
            }
            return result
        }

        if let errorOnly = try? decoder.decode(APIErrorOnlyEnvelope.self, from: data),
           let apiError = errorOnly.error,
           let sanitized = apiError.rawMessage.flatMap(Self.sanitizeAPIError)
        {
            throw StremioAccountError.apiError(sanitized)
        }

        guard (200...299).contains(http.statusCode) else {
            throw StremioAccountError.httpStatus(http.statusCode)
        }
        throw StremioAccountError.invalidResponse
    }

    private static func isTrustedStremioLinkURL(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https",
              let host = url.host?.lowercased()
        else {
            return false
        }
        return host == "stremio.com"
            || host.hasSuffix(".stremio.com")
            || host == "strem.io"
            || host.hasSuffix(".strem.io")
    }

    private static func isLinkPendingError(_ error: APIErrorField) -> Bool {
        if error.code == 101 {
            return true
        }
        guard let message = error.rawMessage?.lowercased() else {
            return false
        }
        return message.contains("not yet")
            || message.contains("pending")
            || message.contains("waiting")
            || message.contains("not linked")
            || message.contains("not authenticated")
    }

    private static func sanitizeAPIError(_ raw: String) -> String? {
        let collapsed = raw
            .split(whereSeparator: \.isWhitespace)
            .map { word in
                String(word.unicodeScalars.filter { $0.properties.generalCategory != .control })
            }
            .filter { !$0.isEmpty }
            .joined(separator: " ")

        guard !collapsed.isEmpty else {
            return nil
        }
        let lower = collapsed.lowercased()
        if lower.hasPrefix("<!doctype") || lower.hasPrefix("<html") {
            return nil
        }
        let maxChars = 160
        if collapsed.count > maxChars {
            return String(collapsed.prefix(maxChars - 1)) + "…"
        }
        return collapsed
    }

    private static func secondsToMilliseconds(_ seconds: Double) -> Int64 {
        guard seconds.isFinite, seconds > 0 else {
            return 0
        }
        let ms = (seconds * 1000.0).rounded()
        if ms >= Double(Int64.max) {
            return Int64.max
        }
        return Int64(ms)
    }
}

private struct LoginRequest: Encodable, Sendable {
    let email: String
    let password: String
    let type: String
}

private struct AddonCollectionRequest: Encodable, Sendable {
    let type: String
    let authKey: String
    let update: Bool
}

private struct DatastoreGetRequest: Encodable, Sendable {
    let type: String
    let authKey: String
    let collection: String
    let all: Bool
}

private struct DatastorePutRequest: Encodable, Sendable {
    let type: String
    let authKey: String
    let collection: String
    let changes: [DatastorePutChange]
}

private struct DatastorePutChange: Encodable, Sendable {
    let id: String
    let ctime: String
    let mtime: String
    let type: String
    let name: String
    let posterShape: String
    let removed: Bool
    let temp: Bool
    let state: DatastorePutState
    let behaviorHints: [String: String]

    enum CodingKeys: String, CodingKey {
        case id = "_id"
        case ctime = "_ctime"
        case mtime = "_mtime"
        case type
        case name
        case posterShape
        case removed
        case temp
        case state
        case behaviorHints
    }
}

private struct DatastorePutState: Encodable, Sendable {
    let timeWatched: Int64
    let timeOffset: Int64
    let overallTimeWatched: Int64
    let timesWatched: Int
    let flaggedWatched: Int
    let duration: Int64
    let videoId: String?
    let noNotif: Bool

    enum CodingKeys: String, CodingKey {
        case timeWatched
        case timeOffset
        case overallTimeWatched
        case timesWatched
        case flaggedWatched
        case duration
        case videoId = "video_id"
        case noNotif
    }
}

private struct DatastorePutResult: Decodable, Sendable {
    let success: Bool
}

private struct APIErrorPayload: Decodable, Sendable {
    let message: String?
    let code: Int?
}

private enum APIErrorField: Decodable, Sendable {
    case object(APIErrorPayload)
    case string(String)

    init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if let payload = try? container.decode(APIErrorPayload.self) {
            self = .object(payload)
        } else if let text = try? container.decode(String.self) {
            self = .string(text)
        } else {
            self = .object(APIErrorPayload(message: nil, code: nil))
        }
    }

    var rawMessage: String? {
        switch self {
        case .object(let payload):
            return payload.message
        case .string(let text):
            return text
        }
    }

    var code: Int? {
        switch self {
        case .object(let payload):
            return payload.code
        case .string:
            return nil
        }
    }
}

private struct APIEnvelope<T: Decodable & Sendable>: Decodable, Sendable {
    let result: T?
    let error: APIErrorField?
}

private struct APIErrorOnlyEnvelope: Decodable, Sendable {
    let error: APIErrorField?
}

private struct CreateLinkCodeResult: Decodable, Sendable {
    let code: String
    let link: String
    let qrcode: String?
}

private struct ReadLinkUser: Decodable, Sendable {
    let email: String?
}

private struct ReadLinkCodeResult: Decodable, Sendable {
    let authKey: String?
    let user: ReadLinkUser?
}

private struct LoginResult: Decodable, Sendable {
    let authKey: String
}

private struct AddonCollectionResult: Decodable, Sendable {
    let addons: [RemoteAddonDescriptor]
}

private struct RemoteAddonDescriptor: Decodable, Sendable {
    let transportUrl: String?
}

private enum StringOrInt: Decodable, Sendable {
    case string(String)
    case int(Int)

    init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if let intVal = try? container.decode(Int.self) {
            self = .int(intVal)
        } else if let strVal = try? container.decode(String.self) {
            self = .string(strVal)
        } else {
            throw DecodingError.typeMismatch(
                StringOrInt.self,
                DecodingError.Context(
                    codingPath: decoder.codingPath,
                    debugDescription: "Expected String or Int"
                )
            )
        }
    }

    var textValue: String? {
        switch self {
        case .string(let value):
            let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
            return trimmed.isEmpty ? nil : trimmed
        case .int(let value):
            return String(value)
        }
    }
}

private enum LossyBool: Decodable, Sendable {
    case value(Bool)

    init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .value(false)
        } else if let boolVal = try? container.decode(Bool.self) {
            self = .value(boolVal)
        } else if let intVal = try? container.decode(Int64.self) {
            self = .value(intVal != 0)
        } else if let doubleVal = try? container.decode(Double.self) {
            self = .value(doubleVal.isFinite && doubleVal != 0)
        } else {
            self = .value(false)
        }
    }

    var boolValue: Bool {
        switch self {
        case .value(let flag):
            return flag
        }
    }
}

private enum LossyOptionalString: Decodable, Sendable {
    case value(String?)

    init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .value(nil)
        } else if let strVal = try? container.decode(String.self) {
            let trimmed = strVal.trimmingCharacters(in: .whitespacesAndNewlines)
            self = .value(trimmed.isEmpty ? nil : trimmed)
        } else {
            self = .value(nil)
        }
    }

    var textValue: String? {
        switch self {
        case .value(let text):
            return text
        }
    }
}

private enum LossyMilliseconds: Decodable, Sendable {
    case value(UInt64)

    init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .value(0)
        } else if let uintVal = try? container.decode(UInt64.self) {
            self = .value(uintVal)
        } else if let intVal = try? container.decode(Int64.self) {
            self = .value(intVal > 0 ? UInt64(intVal) : 0)
        } else if let doubleVal = try? container.decode(Double.self) {
            self = .value(Self.clampDouble(doubleVal))
        } else if let strVal = try? container.decode(String.self),
                  let parsed = Double(strVal.trimmingCharacters(in: .whitespacesAndNewlines))
        {
            self = .value(Self.clampDouble(parsed))
        } else {
            self = .value(0)
        }
    }

    private static func clampDouble(_ value: Double) -> UInt64 {
        guard value.isFinite, value >= 0 else {
            return 0
        }
        let rounded = value.rounded()
        if rounded >= Double(UInt64.max) {
            return UInt64.max
        }
        return UInt64(rounded)
    }

    var milliseconds: UInt64 {
        switch self {
        case .value(let ms):
            return ms
        }
    }
}

private enum LossyInt: Decodable, Sendable {
    case value(Int)

    init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .value(0)
        } else if let boolVal = try? container.decode(Bool.self) {
            self = .value(boolVal ? 1 : 0)
        } else if let intVal = try? container.decode(Int.self) {
            self = .value(max(0, intVal))
        } else if let doubleVal = try? container.decode(Double.self) {
            self = .value(Self.clampDouble(doubleVal))
        } else if let strVal = try? container.decode(String.self),
                  let parsed = Double(strVal.trimmingCharacters(in: .whitespacesAndNewlines))
        {
            self = .value(Self.clampDouble(parsed))
        } else {
            self = .value(0)
        }
    }

    private static func clampDouble(_ value: Double) -> Int {
        guard value.isFinite, value >= 0 else {
            return 0
        }
        let rounded = value.rounded()
        if rounded >= Double(Int.max) {
            return Int.max
        }
        return Int(rounded)
    }

    var intValue: Int {
        switch self {
        case .value(let count):
            return count
        }
    }
}

private enum LossyTimestampMs: Decodable, Sendable {
    case value(Int64?)

    private static let iso8601Fractional = Date.ISO8601FormatStyle(includingFractionalSeconds: true)
    private static let iso8601Standard = Date.ISO8601FormatStyle(includingFractionalSeconds: false)

    init(from decoder: any Decoder) throws {
        let container = try decoder.singleValueContainer()
        if container.decodeNil() {
            self = .value(nil)
        } else if let intVal = try? container.decode(Int64.self) {
            self = .value(intVal)
        } else if let doubleVal = try? container.decode(Double.self), doubleVal.isFinite {
            let rounded = doubleVal.rounded()
            if rounded >= Double(Int64.min), rounded < Double(Int64.max) {
                self = .value(Int64(rounded))
            } else {
                self = .value(nil)
            }
        } else if let strVal = try? container.decode(String.self) {
            let trimmed = strVal.trimmingCharacters(in: .whitespacesAndNewlines)
            if let date = try? Self.iso8601Fractional.parse(trimmed) {
                self = .value(Int64((date.timeIntervalSince1970 * 1000.0).rounded()))
            } else if let date = try? Self.iso8601Standard.parse(trimmed) {
                self = .value(Int64((date.timeIntervalSince1970 * 1000.0).rounded()))
            } else {
                self = .value(nil)
            }
        } else {
            self = .value(nil)
        }
    }

    var epochMilliseconds: Int64? {
        switch self {
        case .value(let ms):
            return ms
        }
    }
}

private struct LibraryItemStateDTO: Decodable, Sendable {
    let timeOffset: LossyMilliseconds?
    let duration: LossyMilliseconds?
    let flaggedWatched: LossyInt?
    let videoId: LossyOptionalString?
    let timesWatched: LossyInt?

    enum CodingKeys: String, CodingKey {
        case timeOffset
        case duration
        case flaggedWatched
        case videoId = "video_id"
        case timesWatched
    }
}

private struct LibraryItemDTO: Decodable, Sendable {
    let id: String?
    let name: String?
    let type: String?
    let poster: String?
    let year: StringOrInt?
    let removed: LossyBool?
    let temp: LossyBool?
    let mtime: LossyTimestampMs?
    let state: LibraryItemStateDTO?

    enum CodingKeys: String, CodingKey {
        case id = "_id"
        case name
        case type
        case poster
        case year
        case removed
        case temp
        case mtime = "_mtime"
        case state
    }
}
