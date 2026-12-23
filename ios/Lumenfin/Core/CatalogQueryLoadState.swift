import Foundation

public enum CatalogQueryLoadAction: Equatable, Sendable {
    case skipAlreadyLoaded
    case load(resetScrollToTop: Bool)
}

public struct CatalogQueryLoadState<Key: Equatable & Sendable>: Equatable, Sendable {
    public private(set) var loadedKey: Key?
    private var lastRequestedKey: Key?

    public init(seededKey: Key? = nil) {
        self.loadedKey = seededKey
        self.lastRequestedKey = seededKey
    }

    public func action(for key: Key) -> CatalogQueryLoadAction {
        if loadedKey == key {
            return .skipAlreadyLoaded
        }
        let shouldResetScroll = lastRequestedKey != nil && lastRequestedKey != key
        return .load(resetScrollToTop: shouldResetScroll)
    }

    public mutating func beginLoad(for key: Key, clearsExistingItems: Bool) {
        lastRequestedKey = key
        if clearsExistingItems || loadedKey != key {
            loadedKey = nil
        }
    }

    public mutating func markLoaded(_ key: Key) {
        lastRequestedKey = key
        loadedKey = key
    }

    public mutating func reset() {
        loadedKey = nil
        lastRequestedKey = nil
    }
}
