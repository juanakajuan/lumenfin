import ImageIO
import SwiftUI
import UIKit

private enum ImageFetchOutcome: Sendable {
    case loaded(UIImage)
    case notFound
    case failed
}

private enum ImageFetchDataOutcome: Sendable {
    case data(Data)
    case notFound
    case failed
}

private final class ImageSessionDelegate: NSObject, URLSessionDataDelegate, @unchecked Sendable {
    func urlSession(
        _ session: URLSession,
        dataTask: URLSessionDataTask,
        willCacheResponse proposedResponse: CachedURLResponse,
        completionHandler: @escaping (CachedURLResponse?) -> Void
    ) {
        if let http = proposedResponse.response as? HTTPURLResponse,
           !(200...299).contains(http.statusCode)
        {
            completionHandler(nil)
            return
        }
        completionHandler(proposedResponse)
    }
}

private actor ImageFetchCoalescer {
    private var inFlight: [String: Task<ImageFetchOutcome, Never>] = [:]
    private var failureCooldownUntil: [String: Date] = [:]

    func isInCooldown(urlKey: String, now: Date) -> Bool {
        guard let retryAfter = failureCooldownUntil[urlKey] else {
            return false
        }
        if retryAfter > now {
            return true
        }
        failureCooldownUntil.removeValue(forKey: urlKey)
        return false
    }

    func load(
        key: String,
        urlKey: String,
        notFoundCooldown: TimeInterval,
        transientCooldown: TimeInterval,
        clock: @escaping @Sendable () -> Date,
        operation: @escaping @Sendable () async -> ImageFetchOutcome
    ) async -> UIImage? {
        if let existing = inFlight[key] {
            if case .loaded(let image) = await existing.value {
                return image
            }
            return nil
        }
        if isInCooldown(urlKey: urlKey, now: clock()) {
            return nil
        }
        let task = Task<ImageFetchOutcome, Never> {
            await operation()
        }
        inFlight[key] = task
        let outcome = await task.value
        inFlight.removeValue(forKey: key)
        switch outcome {
        case .loaded(let image):
            failureCooldownUntil.removeValue(forKey: urlKey)
            return image
        case .notFound:
            failureCooldownUntil[urlKey] = clock().addingTimeInterval(notFoundCooldown)
            return nil
        case .failed:
            failureCooldownUntil[urlKey] = clock().addingTimeInterval(transientCooldown)
            return nil
        }
    }
}

public final class ImagePipeline: @unchecked Sendable {
    public static let shared = ImagePipeline()

    public static let metahubStale404MinAgeSeconds: Int = 1800
    public static let metahubCacheBustBucketSeconds: Int = 6 * 3600
    public static let transientFailureCooldownSeconds: TimeInterval = 30
    public static let notFoundFailureCooldownSeconds: TimeInterval = 10 * 60

    private let cache: NSCache<NSString, UIImage>
    private let urlCache: URLCache
    private let session: URLSession
    private let sessionDelegate: ImageSessionDelegate
    private let coalescer = ImageFetchCoalescer()
    private let clock: @Sendable () -> Date
    private var memoryWarningObserver: NSObjectProtocol?

    public init(
        configuration: URLSessionConfiguration? = nil,
        urlCache: URLCache = .shared,
        clock: @escaping @Sendable () -> Date = Date.init
    ) {
        let cache = NSCache<NSString, UIImage>()
        cache.totalCostLimit = 80 * 1024 * 1024
        cache.countLimit = 400
        self.cache = cache

        let resolvedConfig: URLSessionConfiguration
        if let configuration {
            resolvedConfig = configuration
        } else {
            let config = URLSessionConfiguration.default
            config.requestCachePolicy = .returnCacheDataElseLoad
            config.timeoutIntervalForRequest = 15
            config.timeoutIntervalForResource = 30
            config.httpMaximumConnectionsPerHost = 8
            resolvedConfig = config
        }
        resolvedConfig.urlCache = urlCache
        self.urlCache = urlCache
        self.clock = clock
        self.sessionDelegate = ImageSessionDelegate()
        self.session = URLSession(
            configuration: resolvedConfig,
            delegate: self.sessionDelegate,
            delegateQueue: nil
        )

        self.memoryWarningObserver = NotificationCenter.default.addObserver(
            forName: UIApplication.didReceiveMemoryWarningNotification,
            object: nil,
            queue: nil
        ) { [weak self] _ in
            self?.clearMemoryCache()
        }
    }

    deinit {
        if let memoryWarningObserver {
            NotificationCenter.default.removeObserver(memoryWarningObserver)
        }
        session.invalidateAndCancel()
    }

    public func clearMemoryCache() {
        cache.removeAllObjects()
    }

    public static func isMetahubURL(_ url: URL) -> Bool {
        guard url.scheme?.lowercased() == "https",
              let host = url.host?.lowercased()
        else {
            return false
        }
        return host == "episodes.metahub.space" || host == "images.metahub.space"
    }

    public static func metahubStale404RetryURL(
        for url: URL,
        statusCode: Int,
        cfCacheStatus: String?,
        ageSeconds: Int?,
        nowUnixSeconds: Int
    ) -> URL? {
        guard statusCode == 404 else { return nil }
        guard let cfCacheStatus,
              cfCacheStatus
                  .trimmingCharacters(in: .whitespacesAndNewlines)
                  .caseInsensitiveCompare("HIT") == .orderedSame
        else {
            return nil
        }
        guard let ageSeconds, ageSeconds >= metahubStale404MinAgeSeconds else {
            return nil
        }
        guard isMetahubURL(url), url.query == nil else {
            return nil
        }
        let bucket = max(0, nowUnixSeconds) / metahubCacheBustBucketSeconds
        var components = URLComponents(url: url, resolvingAgainstBaseURL: false)
        components?.query = "r=\(bucket)"
        return components?.url
    }

    private static func cfCacheStatus(from response: HTTPURLResponse) -> String? {
        response.value(forHTTPHeaderField: "cf-cache-status")
    }

    private static func ageSeconds(from response: HTTPURLResponse) -> Int? {
        guard let raw = response.value(forHTTPHeaderField: "Age") else {
            return nil
        }
        return Int(raw.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    private static func cacheKey(url: URL, maxPixelSize: Int, blur: Bool) -> String {
        "\(url.absoluteString)#\(maxPixelSize)#\(blur ? 1 : 0)"
    }

    public func cachedImage(for url: URL, maxPixelSize: Int, blur: Bool = false) -> UIImage? {
        let key = Self.cacheKey(url: url, maxPixelSize: maxPixelSize, blur: blur) as NSString
        return cache.object(forKey: key)
    }

    public func image(for url: URL, maxPixelSize: Int, blur: Bool = false) async -> UIImage? {
        let resolvedPixels = blur ? min(maxPixelSize, 28) : max(maxPixelSize, 32)
        let key = Self.cacheKey(url: url, maxPixelSize: maxPixelSize, blur: blur)
        if let hit = cache.object(forKey: key as NSString) {
            return hit
        }

        return await coalescer.load(
            key: key,
            urlKey: url.absoluteString,
            notFoundCooldown: Self.notFoundFailureCooldownSeconds,
            transientCooldown: Self.transientFailureCooldownSeconds,
            clock: clock
        ) { [self] in
            if let hit = self.cache.object(forKey: key as NSString) {
                return .loaded(hit)
            }
            switch await self.fetchImageData(for: url) {
            case .data(let data):
                guard let decoded = Self.downsample(data: data, maxPixelSize: resolvedPixels) else {
                    return .failed
                }
                let cost = Self.estimatedBitmapCost(for: decoded)
                self.cache.setObject(decoded, forKey: key as NSString, cost: cost)
                return .loaded(decoded)
            case .notFound:
                return .notFound
            case .failed:
                return .failed
            }
        }
    }

    private func fetchImageData(for url: URL) async -> ImageFetchDataOutcome {
        var request = URLRequest(url: url)
        request.cachePolicy = .returnCacheDataElseLoad

        let cachedHTTP = urlCache.cachedResponse(for: request)?.response as? HTTPURLResponse
        let hadCached404 = cachedHTTP?.statusCode == 404
        let isMetahub = Self.isMetahubURL(url)

        if hadCached404 && isMetahub {
            urlCache.removeCachedResponse(for: request)
            if let cachedHTTP,
               let retryURL = Self.metahubStale404RetryURL(
                   for: url,
                   statusCode: cachedHTTP.statusCode,
                   cfCacheStatus: Self.cfCacheStatus(from: cachedHTTP),
                   ageSeconds: Self.ageSeconds(from: cachedHTTP),
                   nowUnixSeconds: Int(clock().timeIntervalSince1970)
               )
            {
                return await fetchFreshOnce(url: retryURL)
            }
            return await fetchFreshWithMetahubRetry(url: url)
        }

        if hadCached404 {
            urlCache.removeCachedResponse(for: request)
            request.cachePolicy = .reloadIgnoringLocalCacheData
        }

        guard let (data, response) = try? await session.data(for: request) else {
            return .failed
        }
        guard let http = response as? HTTPURLResponse else {
            return data.isEmpty ? .failed : .data(data)
        }
        if http.statusCode == 404 {
            urlCache.removeCachedResponse(for: request)
            if isMetahub,
               let retryURL = Self.metahubStale404RetryURL(
                   for: url,
                   statusCode: http.statusCode,
                   cfCacheStatus: Self.cfCacheStatus(from: http),
                   ageSeconds: Self.ageSeconds(from: http),
                   nowUnixSeconds: Int(clock().timeIntervalSince1970)
               )
            {
                return await fetchFreshOnce(url: retryURL)
            }
            return .notFound
        }
        guard (200...299).contains(http.statusCode), !data.isEmpty else {
            return .failed
        }
        return .data(data)
    }

    private func fetchFreshWithMetahubRetry(url: URL) async -> ImageFetchDataOutcome {
        var request = URLRequest(url: url)
        request.cachePolicy = .reloadIgnoringLocalCacheData
        guard let (data, response) = try? await session.data(for: request) else {
            return .failed
        }
        guard let http = response as? HTTPURLResponse else {
            return data.isEmpty ? .failed : .data(data)
        }
        if http.statusCode == 404 {
            urlCache.removeCachedResponse(for: request)
            if let retryURL = Self.metahubStale404RetryURL(
                for: url,
                statusCode: http.statusCode,
                cfCacheStatus: Self.cfCacheStatus(from: http),
                ageSeconds: Self.ageSeconds(from: http),
                nowUnixSeconds: Int(clock().timeIntervalSince1970)
            ) {
                return await fetchFreshOnce(url: retryURL)
            }
            return .notFound
        }
        guard (200...299).contains(http.statusCode), !data.isEmpty else {
            return .failed
        }
        return .data(data)
    }

    private func fetchFreshOnce(url: URL) async -> ImageFetchDataOutcome {
        var request = URLRequest(url: url)
        request.cachePolicy = .reloadIgnoringLocalCacheData
        guard let (data, response) = try? await session.data(for: request) else {
            return .failed
        }
        guard let http = response as? HTTPURLResponse else {
            return data.isEmpty ? .failed : .data(data)
        }
        if http.statusCode == 404 {
            urlCache.removeCachedResponse(for: request)
            return .notFound
        }
        guard (200...299).contains(http.statusCode), !data.isEmpty else {
            return .failed
        }
        return .data(data)
    }

    private static func downsample(data: Data, maxPixelSize: Int) -> UIImage? {
        let sourceOptions: [CFString: Any] = [
            kCGImageSourceShouldCache: false,
        ]
        guard let source = CGImageSourceCreateWithData(data as CFData, sourceOptions as CFDictionary) else {
            return UIImage(data: data)
        }
        let thumbOptions: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
        ]
        if let cgImage = CGImageSourceCreateThumbnailAtIndex(source, 0, thumbOptions as CFDictionary) {
            return UIImage(cgImage: cgImage)
        }
        return UIImage(data: data)
    }

    private static func estimatedBitmapCost(for image: UIImage) -> Int {
        if let cgImage = image.cgImage {
            return cgImage.bytesPerRow * cgImage.height
        }
        let pixels = Int(image.size.width * image.scale) * Int(image.size.height * image.scale)
        return max(1, pixels * 4)
    }
}

public struct CachedAsyncImage<Content: View, Placeholder: View>: View {
    private let urls: [URL]
    private let maxPixelSize: Int
    private let blur: Bool
    private let content: (Image) -> Content
    private let placeholder: () -> Placeholder

    @State private var loadedImage: UIImage?
    @State private var loadedKey: String?

    public init(
        url: URL?,
        maxPixelSize: CGFloat = 420,
        blur: Bool = false,
        @ViewBuilder content: @escaping (Image) -> Content,
        @ViewBuilder placeholder: @escaping () -> Placeholder
    ) {
        self.urls = url.map { [$0] } ?? []
        self.maxPixelSize = max(32, Int(maxPixelSize.rounded()))
        self.blur = blur
        self.content = content
        self.placeholder = placeholder
    }

    public init(
        urls: [URL],
        maxPixelSize: CGFloat = 420,
        blur: Bool = false,
        @ViewBuilder content: @escaping (Image) -> Content,
        @ViewBuilder placeholder: @escaping () -> Placeholder
    ) {
        var deduplicated: [URL] = []
        deduplicated.reserveCapacity(urls.count)
        for url in urls where !deduplicated.contains(url) {
            deduplicated.append(url)
        }
        self.urls = deduplicated
        self.maxPixelSize = max(32, Int(maxPixelSize.rounded()))
        self.blur = blur
        self.content = content
        self.placeholder = placeholder
    }

    private var requestKey: String {
        guard !urls.isEmpty else { return "" }
        let joined = urls.map(\.absoluteString).joined(separator: "|")
        return "\(joined)#\(maxPixelSize)#\(blur ? 1 : 0)"
    }

    private func firstCachedImage() -> UIImage? {
        for url in urls {
            if let cached = ImagePipeline.shared.cachedImage(for: url, maxPixelSize: maxPixelSize, blur: blur) {
                return cached
            }
        }
        return nil
    }

    public var body: some View {
        let key = requestKey
        let resolvedImage: UIImage? = {
            if let primary = urls.first,
               let cached = ImagePipeline.shared.cachedImage(for: primary, maxPixelSize: maxPixelSize, blur: blur)
            {
                return cached
            }
            if loadedKey == key, let loadedImage {
                return loadedImage
            }
            if let fallbackCached = firstCachedImage() {
                return fallbackCached
            }
            return nil
        }()

        Group {
            if let resolvedImage {
                content(Image(uiImage: resolvedImage))
            } else {
                placeholder()
            }
        }
        .task(id: key) {
            guard !urls.isEmpty else {
                loadedImage = nil
                loadedKey = nil
                return
            }
            if let primary = urls.first,
               let cached = ImagePipeline.shared.cachedImage(for: primary, maxPixelSize: maxPixelSize, blur: blur)
            {
                if loadedKey != key || loadedImage !== cached {
                    loadedImage = cached
                    loadedKey = key
                }
                return
            }
            for url in urls {
                guard !Task.isCancelled else { return }
                if let fetched = await ImagePipeline.shared.image(for: url, maxPixelSize: maxPixelSize, blur: blur) {
                    guard !Task.isCancelled else { return }
                    loadedImage = fetched
                    loadedKey = key
                    return
                }
            }
        }
    }
}
