import SwiftUI
import UIKit

public struct PlayerSubtitleOverlay: View {
    private let lines: [String]
    private let image: UIImage?
    private let appearance: SubtitleAppearance
    private let subtitleScale: Double
    private let subtitleOffset: Int
    private let isHUDVisible: Bool

    public init(
        lines: [String],
        image: UIImage? = nil,
        appearance: SubtitleAppearance,
        subtitleScale: Double = 1.0,
        subtitleOffset: Int = 95,
        isHUDVisible: Bool = false
    ) {
        self.lines = lines
        self.image = image
        self.appearance = appearance
        self.subtitleScale = subtitleScale
        self.subtitleOffset = subtitleOffset
        self.isHUDVisible = isHUDVisible
    }

    private var sanitizedLines: [String] {
        lines
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
    }

    private var effectiveFontSize: CGFloat {
        let clampedScale = subtitleScale.isFinite ? min(max(subtitleScale, 0.5), 2.5) : 1.0
        let scaled = appearance.fontSize * clampedScale
        return CGFloat(min(max(scaled, 11.0), 54.0))
    }

    private var textColor: Color {
        Color(hex: appearance.color.hexRGB)
    }

    private var clampedBackgroundOpacity: Double {
        appearance.backgroundOpacity.isFinite
            ? min(max(appearance.backgroundOpacity, 0.0), 1.0)
            : 0.45
    }

    public var body: some View {
        let activeLines = sanitizedLines
        if !activeLines.isEmpty || image != nil {
            GeometryReader { proxy in
                let hInset = max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing, 24)
                let bottomPadding = resolvedBottomPadding(for: proxy)

                VStack(spacing: 6) {
                    Spacer(minLength: 0)

                    if let image {
                        Image(uiImage: image)
                            .resizable()
                            .scaledToFit()
                            .frame(
                                maxWidth: min(proxy.size.width * 0.85, 760),
                                maxHeight: max(proxy.size.height * 0.34, 80)
                            )
                            .shadow(color: Color.black.opacity(0.75), radius: 3, x: 0, y: 1.5)
                    }

                    if !activeLines.isEmpty {
                        subtitleTextBlock(activeLines, maxWidth: min(proxy.size.width * 0.84, 720))
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
                .padding(.horizontal, hInset)
                .padding(.bottom, bottomPadding)
                .animation(.easeInOut(duration: 0.22), value: isHUDVisible)
            }
            .allowsHitTesting(false)
        }
    }

    private func subtitleTextBlock(_ activeLines: [String], maxWidth: CGFloat) -> some View {
        let combinedText = activeLines.joined(separator: "\n")
        let hasBackdrop = clampedBackgroundOpacity > 0.01

        return Text(combinedText)
            .font(.system(size: effectiveFontSize, weight: appearance.isBold ? .bold : .medium))
            .foregroundStyle(textColor)
            .multilineTextAlignment(.center)
            .lineSpacing(3)
            .fixedSize(horizontal: false, vertical: true)
            .shadow(color: Color.black.opacity(0.92), radius: 2, x: 0, y: 1.5)
            .shadow(color: Color.black.opacity(0.72), radius: 5, x: 0, y: 0)
            .padding(.horizontal, hasBackdrop ? 14 : 6)
            .padding(.vertical, hasBackdrop ? 6 : 2)
            .background {
                if hasBackdrop {
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(Color.black.opacity(clampedBackgroundOpacity))
                }
            }
            .frame(maxWidth: maxWidth)
    }

    private func resolvedBottomPadding(for proxy: GeometryProxy) -> CGFloat {
        let baseMargin = appearance.verticalMargin.isFinite
            ? max(appearance.verticalMargin, 8.0)
            : 28.0
        let clampedOffset = min(max(subtitleOffset, 50), 100)
        let offsetLift = Double(max(0, 95 - clampedOffset)) * 2.5
        let desiredBottom = CGFloat(baseMargin + offsetLift)

        // Lift clear of the bottom scrub bar + quick pills when the HUD is visible.
        let hudClearance: CGFloat = isHUDVisible ? max(desiredBottom + 16, 120) : desiredBottom
        let maxLift = max(proxy.size.height * 0.44, 120)
        return min(hudClearance, maxLift)
    }
}
