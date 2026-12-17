import SwiftUI
import UIKit

public struct PlayerSubtitleOverlay: View {
    private let lines: [String]
    private let attributedLines: [AttributedString]
    private let image: UIImage?
    private let appearance: SubtitleAppearance
    private let backgroundColor: SubtitleBackgroundColor
    private let outlineColor: SubtitleOutlineColor
    private let assStyling: Bool
    private let subtitleScale: Double
    private let subtitleOffset: Int
    private let isHUDVisible: Bool

    public init(
        lines: [String],
        attributedLines: [AttributedString] = [],
        image: UIImage? = nil,
        appearance: SubtitleAppearance,
        backgroundColor: SubtitleBackgroundColor = .translucentBlack,
        outlineColor: SubtitleOutlineColor = .black,
        assStyling: Bool = true,
        subtitleScale: Double = 1.0,
        subtitleOffset: Int = 95,
        isHUDVisible: Bool = false
    ) {
        self.lines = lines
        self.attributedLines = attributedLines
        self.image = image
        self.appearance = appearance
        self.backgroundColor = backgroundColor
        self.outlineColor = outlineColor
        self.assStyling = assStyling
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

    private var resolvedBackgroundFill: Color? {
        guard backgroundColor != .none, clampedBackgroundOpacity > 0.01 else { return nil }
        let rgb = backgroundColor.hexRGBA >> 8
        let presetAlpha = Double(backgroundColor.hexRGBA & 0xFF) / 255.0
        guard presetAlpha > 0.01 else { return nil }
        let combinedAlpha = min(max(presetAlpha * (clampedBackgroundOpacity / 0.70), 0.0), 0.96)
        return Color(hex: rgb, alpha: combinedAlpha)
    }

    private var resolvedOutlineColor: Color? {
        guard outlineColor != .none else { return nil }
        let rgb = outlineColor.hexRGBA >> 8
        let alpha = Double(outlineColor.hexRGBA & 0xFF) / 255.0
        guard alpha > 0.01 else { return nil }
        return Color(hex: rgb, alpha: alpha)
    }

    public var body: some View {
        let activeLines = sanitizedLines
        let hasAttributed = assStyling && !attributedLines.isEmpty
        if !activeLines.isEmpty || hasAttributed || image != nil {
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

                    if !activeLines.isEmpty || hasAttributed {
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

    @ViewBuilder
    private func subtitleTextBlock(_ activeLines: [String], maxWidth: CGFloat) -> some View {
        let bgFill = resolvedBackgroundFill
        let hasBackdrop = bgFill != nil

        subtitleTextView(activeLines)
            .font(.system(size: effectiveFontSize, weight: appearance.isBold ? .bold : .medium))
            .foregroundStyle(textColor)
            .multilineTextAlignment(.center)
            .lineSpacing(3)
            .fixedSize(horizontal: false, vertical: true)
            .modifier(SubtitleOutlineModifier(outlineColor: resolvedOutlineColor))
            .padding(.horizontal, hasBackdrop ? 14 : 6)
            .padding(.vertical, hasBackdrop ? 6 : 2)
            .background {
                if let bgFill {
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(bgFill)
                }
            }
            .frame(maxWidth: maxWidth)
    }

    private func subtitleTextView(_ activeLines: [String]) -> Text {
        if assStyling, !attributedLines.isEmpty {
            var combined = AttributedString()
            for (index, line) in attributedLines.enumerated() {
                if index > 0 {
                    combined.append(AttributedString("\n"))
                }
                combined.append(line)
            }
            return Text(combined)
        }
        return Text(activeLines.joined(separator: "\n"))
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

private struct SubtitleOutlineModifier: ViewModifier {
    let outlineColor: Color?

    func body(content: Content) -> some View {
        if let outlineColor {
            content
                .shadow(color: outlineColor.opacity(0.95), radius: 0.8, x: -1, y: 0)
                .shadow(color: outlineColor.opacity(0.95), radius: 0.8, x: 1, y: 0)
                .shadow(color: outlineColor.opacity(0.95), radius: 0.8, x: 0, y: -1)
                .shadow(color: outlineColor.opacity(0.95), radius: 0.8, x: 0, y: 1)
                .shadow(color: outlineColor.opacity(0.82), radius: 3.5, x: 0, y: 1.5)
        } else {
            content
        }
    }
}
