import Foundation

public extension Array where Element: Sendable {
    func concurrentCompactMap<T: Sendable>(
        maxConcurrency: Int,
        _ transform: @escaping @Sendable (Element) async -> T?
    ) async -> [T] {
        guard !isEmpty else { return [] }
        let limit = Swift.max(1, Swift.min(maxConcurrency, count))
        var results: [(index: Int, value: T)] = []
        results.reserveCapacity(count)

        await withTaskGroup(of: (Int, T?).self) { group in
            var nextIndex = 0
            while nextIndex < limit {
                let index = nextIndex
                let element = self[index]
                nextIndex += 1
                group.addTask {
                    (index, await transform(element))
                }
            }

            for await (index, value) in group {
                if let value {
                    results.append((index, value))
                }
                if !Task.isCancelled, nextIndex < count {
                    let upcomingIndex = nextIndex
                    let element = self[upcomingIndex]
                    nextIndex += 1
                    group.addTask {
                        (upcomingIndex, await transform(element))
                    }
                }
            }
        }

        results.sort { $0.index < $1.index }
        return results.map(\.value)
    }
}

public enum NetworkSecurity: Sendable {
    public static func isLoopback(host rawHost: String?) -> Bool {
        guard let rawHost else { return false }
        let trimmed = rawHost.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !trimmed.isEmpty else { return false }
        let host = trimmed.trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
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
}

public extension URL {
    var isLoopbackHost: Bool {
        NetworkSecurity.isLoopback(host: host)
    }

    var isHTTPOrHTTPS: Bool {
        guard let scheme = scheme?.lowercased() else { return false }
        return scheme == "http" || scheme == "https"
    }
}
