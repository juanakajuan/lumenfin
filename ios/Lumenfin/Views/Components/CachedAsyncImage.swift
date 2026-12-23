import SwiftUI
import UIKit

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
