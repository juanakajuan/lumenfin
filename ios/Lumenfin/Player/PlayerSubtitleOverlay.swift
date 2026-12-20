import SwiftUI
import UIKit

public struct PlayerSubtitleOverlay: View {
    private let cueLines: [SubtitleCueLine]
    private let image: UIImage?
    private let appearance: SubtitleAppearance
    private let backgroundColor: SubtitleBackgroundColor
    private let outlineColor: SubtitleOutlineColor
    private let assStyling: Bool
    private let isHUDVisible: Bool
    private let trailingObstruction: CGFloat

    public init(
        cueLines: [SubtitleCueLine],
        image: UIImage? = nil,
        appearance: SubtitleAppearance,
        backgroundColor: SubtitleBackgroundColor = .none,
        outlineColor: SubtitleOutlineColor = .black,
        assStyling: Bool = true,
        isHUDVisible: Bool = false,
        trailingObstruction: CGFloat = 0
    ) {
        self.cueLines = cueLines
        self.image = image
        self.appearance = appearance
        self.backgroundColor = backgroundColor
        self.outlineColor = outlineColor
        self.assStyling = assStyling
        self.isHUDVisible = isHUDVisible
        self.trailingObstruction = trailingObstruction
    }

    /// Convenience initializer for plain string lines.
    public init(
        lines: [String],
        image: UIImage? = nil,
        appearance: SubtitleAppearance,
        backgroundColor: SubtitleBackgroundColor = .none,
        outlineColor: SubtitleOutlineColor = .black,
        assStyling: Bool = true,
        isHUDVisible: Bool = false,
        trailingObstruction: CGFloat = 0
    ) {
        let mapped = lines
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .map { SubtitleCueLine(plainText: $0) }
        self.init(
            cueLines: mapped,
            image: image,
            appearance: appearance,
            backgroundColor: backgroundColor,
            outlineColor: outlineColor,
            assStyling: assStyling,
            isHUDVisible: isHUDVisible,
            trailingObstruction: trailingObstruction
        )
    }

    private var nonEmptyCueLines: [SubtitleCueLine] {
        cueLines.filter { !$0.plainText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }
    }

    public var body: some View {
        let activeLines = nonEmptyCueLines
        if !activeLines.isEmpty || image != nil {
            GeometryReader { proxy in
                let baseHorizontalInset = max(proxy.safeAreaInsets.leading, proxy.safeAreaInsets.trailing, 24)
                let leadingInset = baseHorizontalInset
                let trailingInset = trailingObstruction > 0
                    ? trailingObstruction + 16
                    : baseHorizontalInset
                let availableWidth = max(proxy.size.width - leadingInset - trailingInset, 180)
                let bottomPadding = resolvedBottomPadding(for: proxy)

                VStack(spacing: 6) {
                    Spacer(minLength: 0)

                    if let image {
                        Image(uiImage: image)
                            .resizable()
                            .scaledToFit()
                            .frame(
                                maxWidth: min(availableWidth * 0.94, 760),
                                maxHeight: max(proxy.size.height * 0.34, 80)
                            )
                            .shadow(color: Color.black.opacity(0.75), radius: 3, x: 0, y: 1.5)
                    }

                    if !activeLines.isEmpty {
                        SubtitleRenderView(
                            cueLines: activeLines,
                            appearance: appearance,
                            backgroundColor: backgroundColor,
                            outlineColor: outlineColor,
                            assStyling: assStyling,
                            fontScale: 1.0,
                            maxWidth: min(availableWidth * 0.92, 740)
                        )
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
                .padding(.leading, leadingInset)
                .padding(.trailing, trailingInset)
                .padding(.bottom, bottomPadding)
                .animation(.easeInOut(duration: 0.22), value: isHUDVisible)
                .animation(.spring(response: 0.28, dampingFraction: 0.88), value: trailingObstruction)
            }
            .allowsHitTesting(false)
        }
    }

    private func resolvedBottomPadding(for proxy: GeometryProxy) -> CGFloat {
        let baseMargin = appearance.verticalMargin.isFinite
            ? min(max(appearance.verticalMargin, SubtitleAppearance.verticalMarginRange.lowerBound), SubtitleAppearance.verticalMarginRange.upperBound)
            : 28.0
        let desiredBottom = CGFloat(baseMargin)
        let hudClearance: CGFloat = isHUDVisible ? max(desiredBottom, 114) : desiredBottom
        let maxLift = max(proxy.size.height * 0.46, 120)
        return min(hudClearance, maxLift)
    }
}

// MARK: - Shared Cinema-Grade Subtitle Text Renderer

public struct SubtitleRenderView: View {
    public let cueLines: [SubtitleCueLine]
    public let appearance: SubtitleAppearance
    public let backgroundColor: SubtitleBackgroundColor
    public let outlineColor: SubtitleOutlineColor
    public let assStyling: Bool
    public let fontScale: CGFloat
    public let maxWidth: CGFloat?

    public init(
        cueLines: [SubtitleCueLine],
        appearance: SubtitleAppearance,
        backgroundColor: SubtitleBackgroundColor,
        outlineColor: SubtitleOutlineColor,
        assStyling: Bool = true,
        fontScale: CGFloat = 1.0,
        maxWidth: CGFloat? = nil
    ) {
        self.cueLines = cueLines
        self.appearance = appearance
        self.backgroundColor = backgroundColor
        self.outlineColor = outlineColor
        self.assStyling = assStyling
        self.fontScale = fontScale
        self.maxWidth = maxWidth
    }

    private var baseFontSize: CGFloat {
        let clamped = appearance.fontSize.isFinite
            ? min(max(appearance.fontSize, SubtitleAppearance.fontSizeRange.lowerBound), SubtitleAppearance.fontSizeRange.upperBound)
            : 24.0
        return CGFloat(clamped) * fontScale
    }

    private var clampedBackgroundOpacity: Double {
        appearance.backgroundOpacity.isFinite
            ? min(max(appearance.backgroundOpacity, 0.0), 0.95)
            : 0.0
    }

    private var resolvedBackgroundFill: Color? {
        guard backgroundColor != .none, clampedBackgroundOpacity > 0.01 else { return nil }
        return Color(hex: backgroundColor.rgbHex, alpha: clampedBackgroundOpacity)
    }

    private var resolvedOutlineColor: Color? {
        guard outlineColor != .none, appearance.outlineThickness != .none else { return nil }
        let alpha = Double(outlineColor.hexRGBA & 0xFF) / 255.0
        guard alpha > 0.01 else { return nil }
        return Color(hex: outlineColor.hexRGBA >> 8, alpha: alpha)
    }

    private var strokeRadius: CGFloat {
        guard resolvedOutlineColor != nil else { return 0 }
        return CGFloat(appearance.outlineThickness.strokeRadius) * fontScale
    }

    public var body: some View {
        let bgFill = resolvedBackgroundFill
        let hasBackdrop = bgFill != nil

        strokedTextContent
            .multilineTextAlignment(.center)
            .lineSpacing(3 * fontScale)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, hasBackdrop ? 13 * fontScale : 6 * fontScale)
            .padding(.vertical, hasBackdrop ? 6 * fontScale : 2 * fontScale)
            .background {
                if let bgFill {
                    RoundedRectangle(cornerRadius: 8 * fontScale, style: .continuous)
                        .fill(bgFill)
                }
            }
            .frame(maxWidth: maxWidth)
    }

    @ViewBuilder
    private var strokedTextContent: some View {
        let foregroundAttr = buildAttributedString(overrideColor: nil)

        if let resolvedOutline = resolvedOutlineColor, strokeRadius > 0.1 {
            let outlineAttr = buildAttributedString(overrideColor: resolvedOutline)
            let offsets = Self.strokeOffsets(radius: strokeRadius)

            ZStack {
                ZStack {
                    ForEach(Array(offsets.enumerated()), id: \.offset) { _, offset in
                        Text(outlineAttr)
                            .offset(x: offset.width, y: offset.height)
                    }
                }
                .accessibilityHidden(true)
                .shadow(
                    color: appearance.dropShadow ? Color.black.opacity(0.74) : .clear,
                    radius: appearance.dropShadow ? 4.2 * fontScale : 0,
                    x: 0,
                    y: appearance.dropShadow ? 2.0 * fontScale : 0
                )

                Text(foregroundAttr)
            }
        } else {
            Text(foregroundAttr)
                .shadow(
                    color: appearance.dropShadow ? Color.black.opacity(0.92) : .clear,
                    radius: appearance.dropShadow ? 2.2 * fontScale : 0,
                    x: 0,
                    y: appearance.dropShadow ? 1.4 * fontScale : 0
                )
                .shadow(
                    color: appearance.dropShadow ? Color.black.opacity(0.62) : .clear,
                    radius: appearance.dropShadow ? 6.0 * fontScale : 0,
                    x: 0,
                    y: appearance.dropShadow ? 2.5 * fontScale : 0
                )
        }
    }

    private func buildAttributedString(overrideColor: Color?) -> AttributedString {
        let defaultColor = Color(hex: appearance.color.hexRGB)
        let design = fontDesign(for: appearance.fontFamily)

        var combined = AttributedString()
        for (lineIndex, line) in cueLines.enumerated() {
            if lineIndex > 0 {
                combined.append(AttributedString("\n"))
            }
            for span in line.spans {
                guard !span.text.isEmpty else { continue }
                var segment = AttributedString(span.text)
                let scale = assStyling ? (span.relativeSizeScale ?? 1.0) : 1.0
                let clampedScale = min(max(scale, 0.72), 1.45)
                let spanSize = max(10, baseFontSize * CGFloat(clampedScale))

                let weight: Font.Weight
                if appearance.isBold && span.isBold {
                    weight = .heavy
                } else if appearance.isBold || span.isBold {
                    weight = .bold
                } else {
                    weight = .medium
                }

                var font = Font.system(size: spanSize, weight: weight, design: design)
                if span.isItalic {
                    font = font.italic()
                }
                segment.font = font

                if let overrideColor {
                    segment.foregroundColor = overrideColor
                } else if assStyling, let customHex = span.customColorHex {
                    segment.foregroundColor = Color(hex: customHex)
                } else {
                    segment.foregroundColor = defaultColor
                }

                if span.isUnderline {
                    segment.underlineStyle = .single
                }
                if span.isStrikethrough {
                    segment.strikethroughStyle = .single
                }

                combined.append(segment)
            }
        }
        return combined
    }

    private func fontDesign(for family: SubtitleFontFamily) -> Font.Design {
        switch family {
        case .system: return .default
        case .rounded: return .rounded
        case .serif: return .serif
        case .monospaced: return .monospaced
        }
    }

    private static func strokeOffsets(radius: CGFloat) -> [CGSize] {
        var points: [CGSize] = []
        let outerCount = 12
        for index in 0..<outerCount {
            let angle = (Double(index) / Double(outerCount)) * (2.0 * .pi)
            points.append(CGSize(
                width: CGFloat(cos(angle)) * radius,
                height: CGFloat(sin(angle)) * radius
            ))
        }
        if radius > 1.5 {
            let innerRadius = radius * 0.55
            let innerCount = 6
            for index in 0..<innerCount {
                let angle = (Double(index) / Double(innerCount)) * (2.0 * .pi)
                points.append(CGSize(
                    width: CGFloat(cos(angle)) * innerRadius,
                    height: CGFloat(sin(angle)) * innerRadius
                ))
            }
        }
        return points
    }
}
