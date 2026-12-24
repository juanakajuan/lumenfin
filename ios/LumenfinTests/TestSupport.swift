import Foundation

final class LockedBox<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var storage: Value

    init(_ value: Value) {
        self.storage = value
    }

    var value: Value {
        get { withLock { $0 } }
        set { withLock { $0 = newValue } }
    }

    func withLock<R>(_ body: (inout Value) throws -> R) rethrows -> R {
        lock.lock()
        defer { lock.unlock() }
        return try body(&storage)
    }
}

final class StubURLProtocol: URLProtocol, @unchecked Sendable {
    enum Outcome: Sendable {
        case respond(HTTPURLResponse, Data)
        case hang
    }

    typealias Handler = @Sendable (URLRequest) throws -> Outcome

    private struct Stub: Sendable {
        let cachePolicy: URLCache.StoragePolicy
        let handler: Handler
    }

    private static let sessionHeader = "X-Lumenfin-Stub-Session"
    private static let stubs = LockedBox<[String: Stub]>([:])

    static func configuration(
        cachePolicy: URLCache.StoragePolicy = .notAllowed,
        handler: @escaping Handler
    ) -> URLSessionConfiguration {
        let sessionID = UUID().uuidString
        stubs.withLock { $0[sessionID] = Stub(cachePolicy: cachePolicy, handler: handler) }
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [StubURLProtocol.self]
        configuration.httpAdditionalHeaders = [sessionHeader: sessionID]
        return configuration
    }

    static func jsonSession(
        handler: @escaping @Sendable (URLRequest) -> (Int, Data)
    ) -> URLSession {
        URLSession(configuration: configuration { request in
            let (status, data) = handler(request)
            return try .respond(
                status: status,
                data: data,
                headers: ["Content-Type": "application/json"],
                to: request
            )
        })
    }

    override class func canInit(with request: URLRequest) -> Bool {
        true
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        guard let sessionID = request.value(forHTTPHeaderField: Self.sessionHeader),
              let stub = Self.stubs.withLock({ $0[sessionID] })
        else {
            client?.urlProtocol(self, didFailWithError: URLError(.resourceUnavailable))
            return
        }
        do {
            switch try stub.handler(request) {
            case .respond(let response, let data):
                client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: stub.cachePolicy)
                client?.urlProtocol(self, didLoad: data)
                client?.urlProtocolDidFinishLoading(self)
            case .hang:
                break
            }
        } catch {
            client?.urlProtocol(self, didFailWithError: error)
        }
    }

    override func stopLoading() {}
}

extension StubURLProtocol.Outcome {
    static func respond(
        status: Int,
        data: Data,
        headers: [String: String] = [:],
        to request: URLRequest
    ) throws -> Self {
        guard let url = request.url,
              let response = HTTPURLResponse(
                  url: url,
                  statusCode: status,
                  httpVersion: "HTTP/1.1",
                  headerFields: headers
              )
        else {
            throw URLError(.badURL)
        }
        return .respond(response, data)
    }
}

extension URLRequest {
    func readBody() -> Data {
        if let httpBody {
            return httpBody
        }
        guard let stream = httpBodyStream else {
            return Data()
        }
        stream.open()
        defer { stream.close() }
        var data = Data()
        var buffer = [UInt8](repeating: 0, count: 4096)
        while stream.hasBytesAvailable {
            let count = stream.read(&buffer, maxLength: buffer.count)
            guard count > 0 else { break }
            data.append(buffer, count: count)
        }
        return data
    }
}
