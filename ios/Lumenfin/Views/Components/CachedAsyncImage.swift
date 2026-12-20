import ImageIO
import SwiftUI
import UIKit

private actor ImageFetchCoalescer {
    private var inFlight: [String: Task<UIImage?, Never>] = [:]

    func load(
        key: String,
        operation: @escaping @Sendable () async -> UIImage?
    ) async -> UIImage? {
        if let existing = inFlight[key] {
            return await existing.value
        }
        let task = Task<UIImage?, Never> {
            await operation()
        }
        inFlight[key] = task
        let result = await task.value
        inFlight.removeValue(forKey: key)
        return result
    }
}

public final class ImagePipeline: @unchecked Sendable {
    public static let shared = ImagePipeline()

    private let cache: NSCache<NSString, UIImage>
    private let session: URLSession
    private let coalescer = ImageFetchCoalescer()

    private init() {
        let cache = NSCache<NSString, UIImage>()
        cache.totalCostLimit = 80 * 1024 * 1024
        cache.countLimit = 400
        self.cache = cache

        let config = URLSessionConfiguration.default
        config.urlCache = URLCache.shared
        config.requestCachePolicy = .returnCacheDataElseLoad
        config.timeoutIntervalForRequest = 15
        config.timeoutIntervalForResource = 30
        config.httpMaximumConnectionsPerHost = 8
        self.session = URLSession(configuration: config)

        NotificationCenter.default.addObserver(
            forName: UIApplication.didReceiveMemoryWarningNotification,
            object: nil,
            queue: nil
        ) { [weak self] _ in
            self?.clearMemoryCache()
        }
    }

    public func clearMemoryCache() {
        cache.removeAllObjects()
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

        return await coalescer.load(key: key) { [self] in
            if let hit = self.cache.object(forKey: key as NSString) {
                return hit
            }
            var request = URLRequest(url: url)
            request.cachePolicy = .returnCacheDataElseLoad
            guard let (data, response) = try? await self.session.data(for: request) else {
                return nil
            }
            if let http = response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
                return nil
            }
            guard !data.isEmpty else { return nil }

            guard let decoded = Self.downsample(data: data, maxPixelSize: resolvedPixels) else {
                return nil
            }
            let cost = Self.estimatedBitmapCost(for: decoded)
            self.cache.setObject(decoded, forKey: key as NSString, cost: cost)
            return decoded
        }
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
        self.urls = urls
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
