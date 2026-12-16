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

public actor StremioAccountClient {
    private static let loginURL = URL(string: "https://api.strem.io/api/login")!
    private static let addonCollectionURL = URL(string: "https://api.strem.io/api/addonCollectionGet")!
    private static let datastoreGetURL = URL(string: "https://api.strem.io/api/datastoreGet")!

    private let session: URLSession
    private let encoder = JSONEncoder()
    private let decoder = JSONDecoder()

    public init(session: URLSession? = nil) {
        if let session {
            self.session = session
        } else {
            let config = URLSessionConfiguration.default
            config.timeoutIntervalForRequest = 15
            config.timeoutIntervalForResource = 30
            config.httpAdditionalHeaders = [
                "User-Agent": "Lumenfin-iOS/1.0",
                "Accept": "application/json",
            ]
            self.session = URLSession(configuration: config)
        }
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

    public func fetchLibrary(authKey: String) async throws -> [MediaMeta] {
        let payload = DatastoreGetRequest(
            type: "DatastoreGet",
            authKey: authKey,
            collection: "libraryItem",
            all: true
        )
        let items: [LibraryItemDTO] = try await post(to: Self.datastoreGetURL, body: payload)
        return items.compactMap { item in
            if item.removed == true || item.temp == true {
                return nil
            }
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
            return MediaMeta(
                id: id,
                kind: kind,
                name: name,
                poster: posterURL,
                year: item.year?.textValue
            )
        }
    }

    // MARK: - Typed Request / Response Models

    private func post<RequestBody: Encodable & Sendable, ResultPayload: Decodable & Sendable>(
        to url: URL,
        body: RequestBody
    ) async throws -> ResultPayload {
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.httpBody = try encoder.encode(body)

        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: request)
        } catch let error as URLError where error.code == .timedOut {
            throw StremioAccountError.networkFailure("Stremio API request timed out.")
        } catch {
            throw StremioAccountError.networkFailure("Could not reach Stremio API: \(error.localizedDescription)")
        }

        guard let http = response as? HTTPURLResponse else {
            throw StremioAccountError.invalidResponse
        }
        guard (200...299).contains(http.statusCode) else {
            throw StremioAccountError.httpStatus(http.statusCode)
        }

        let envelope: APIEnvelope<ResultPayload>
        do {
            envelope = try decoder.decode(APIEnvelope<ResultPayload>.self, from: data)
        } catch {
            throw StremioAccountError.invalidResponse
        }

        if let apiError = envelope.error {
            let message = apiError.message?.trimmingCharacters(in: .whitespacesAndNewlines)
            throw StremioAccountError.apiError(message?.isEmpty == false ? message! : "Stremio API error.")
        }

        guard let result = envelope.result else {
            throw StremioAccountError.invalidResponse
        }
        return result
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

private struct APIErrorPayload: Decodable, Sendable {
    let message: String?
    let code: Int?
}

private struct APIEnvelope<T: Decodable & Sendable>: Decodable, Sendable {
    let result: T?
    let error: APIErrorPayload?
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

private struct LibraryItemDTO: Decodable, Sendable {
    let id: String?
    let name: String?
    let type: String?
    let poster: String?
    let year: StringOrInt?
    let removed: Bool?
    let temp: Bool?

    enum CodingKeys: String, CodingKey {
        case id = "_id"
        case name
        case type
        case poster
        case year
        case removed
        case temp
    }
}
