import SwiftUI
import UIKit

@MainActor
public enum LumenfinTheme {
    private static var activeTheme: AppThemeId {
        AppThemeState.currentTheme
    }

    private static var palette: AppThemePalette {
        AppThemeState.currentPalette
    }

    public static var isLight: Bool {
        activeTheme.isLight
    }

    public static var preferredColorScheme: ColorScheme {
        isLight ? .light : .dark
    }

    public static var bgPrimary: Color {
        Color(hex: palette.bgPrimary)
    }

    public static var bgElevated: Color {
        Color(hex: palette.bgElevated)
    }

    public static var cardBg: Color {
        Color(hex: palette.cardBg)
    }

    public static let pureBlack = Color(hex: 0x000000)

    public static var surface: Color {
        Color(rgbaHex: palette.surface)
    }

    public static var surfaceHover: Color {
        Color(rgbaHex: palette.surfaceHover)
    }

    public static var surfaceStrong: Color {
        Color(rgbaHex: palette.surfaceStrong)
    }

    public static var borderSubtle: Color {
        Color(rgbaHex: palette.borderSubtle)
    }

    public static var borderMedium: Color {
        Color(rgbaHex: palette.borderMedium)
    }

    public static var borderGlass: Color {
        Color(rgbaHex: palette.borderGlass)
    }

    public static var borderActive: Color {
        Color(rgbaHex: palette.borderActive)
    }

    public static var overlayPanel: Color {
        Color(rgbaHex: palette.overlayPanel)
    }

    public static var overlayBadge: Color {
        Color(rgbaHex: palette.overlayBadge)
    }

    public static let thumbScrim = Color(hex: 0x000000, alpha: 0.40)

    public static var cellEmptyBg: Color {
        Color(rgbaHex: palette.cellEmptyBg)
    }

    public static var progressTrack: Color {
        Color(rgbaHex: palette.progressTrack)
    }

    public static var fgPrimary: Color {
        Color(rgbaHex: palette.fgPrimary)
    }

    public static var fgSecondary: Color {
        Color(rgbaHex: palette.fgSecondary)
    }

    public static var fgTertiary: Color {
        Color(rgbaHex: palette.fgTertiary)
    }

    public static var fgMuted: Color {
        Color(rgbaHex: palette.fgMuted)
    }

    public static var accent: Color {
        Color(hex: palette.accent)
    }

    public static var accentHover: Color {
        Color(hex: palette.accentHover)
    }

    public static var accentSoft: Color {
        Color(rgbaHex: palette.accentSoft)
    }

    public static var accentBorder: Color {
        Color(rgbaHex: palette.accentBorder)
    }

    public static let action = Color(hex: 0x22B365)
    public static let actionSoft = Color(hex: 0x22B365, alpha: 0.16)
    public static let actionBorder = Color(hex: 0x22B365, alpha: 0.40)

    public static let notice = Color(hex: 0xF6C700)
    public static let noticeFg = Color(hex: 0x0B0B0B)
    public static let imdbGold = Color(hex: 0xF5C518)
    public static let warning = Color(hex: 0xDC9718)
    public static let warningSoft = Color(hex: 0xDC9718, alpha: 0.14)
    public static let warningBorder = Color(hex: 0xDC9718, alpha: 0.40)
    public static let danger = Color(hex: 0xDC2626)
    public static let dangerSoft = Color(hex: 0xDC2626, alpha: 0.15)
    public static let dangerBorder = Color(hex: 0xDC2626, alpha: 0.40)

    public static var pageBackgroundGradient: LinearGradient {
        let current = palette
        return LinearGradient(
            colors: [Color(hex: current.bgPrimary), Color(hex: current.bgElevated)],
            startPoint: .topLeading,
            endPoint: .bottomTrailing
        )
    }

    public static var heroTopScrim: LinearGradient {
        let base = palette.scrimRgb
        return LinearGradient(
            colors: [Color(hex: base, alpha: 0.70), Color(hex: base, alpha: 0.0)],
            startPoint: .top,
            endPoint: .bottom
        )
    }

    public static let cardBottomScrim = LinearGradient(
        stops: [
            .init(color: Color.black.opacity(0.0), location: 0.32),
            .init(color: Color.black.opacity(0.92), location: 1.0)
        ],
        startPoint: .top,
        endPoint: .bottom
    )

    public static let posterProgressScrim = LinearGradient(
        colors: [.clear, Color.black.opacity(0.65)],
        startPoint: .top,
        endPoint: .bottom
    )
}

public extension Color {
    init(hex: UInt32, alpha: Double = 1.0) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: alpha)
    }

    init(rgbaHex: UInt32) {
        let r = Double((rgbaHex >> 24) & 0xFF) / 255.0
        let g = Double((rgbaHex >> 16) & 0xFF) / 255.0
        let b = Double((rgbaHex >> 8) & 0xFF) / 255.0
        let a = Double(rgbaHex & 0xFF) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: a)
    }
}

public extension ProfileAvatarColor {
    var swiftUIColor: Color {
        Color(hex: hexValue)
    }
}

private struct LumenfinBrandShape: Shape {
    func path(in rect: CGRect) -> Path {
        let sx = rect.width / 24.0
        let sy = rect.height / 24.0
        func pt(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: rect.minX + x * sx, y: rect.minY + y * sy)
        }

        var path = Path()
        path.move(to: pt(15.6, 3.6))
        path.addCurve(to: pt(4.0, 18.7), control1: pt(9.5, 5.3), control2: pt(5.2, 10.6))
        path.addCurve(to: pt(4.9, 19.8), control1: pt(3.9, 19.3), control2: pt(4.3, 19.8))
        path.addLine(to: pt(10.2, 19.8))
        path.addCurve(to: pt(15.6, 3.6), control1: pt(10.8, 13.5), control2: pt(12.7, 8.2))
        path.closeSubpath()

        path.move(to: pt(17.3, 4.5))
        path.addCurve(to: pt(12.5, 19.8), control1: pt(14.7, 9.2), control2: pt(13.1, 14.2))
        path.addLine(to: pt(19.4, 19.8))
        path.addCurve(to: pt(20.0, 18.7), control1: pt(20.0, 19.8), control2: pt(20.3, 19.2))
        path.addCurve(to: pt(17.3, 4.5), control1: pt(17.0, 14.7), control2: pt(16.3, 9.6))
        path.closeSubpath()

        return path
    }
}

public struct LumenfinBrandMark: View {
    public let size: CGFloat

    public init(size: CGFloat = 22) {
        self.size = size
    }

    public var body: some View {
        LumenfinBrandShape()
            .fill(LumenfinTheme.accent)
            .frame(width: size, height: size)
            .accessibilityLabel("Lumenfin")
    }
}

public struct IMDbBadge: View {
    public let rating: String

    public init(rating: String) {
        self.rating = rating
    }

    public var body: some View {
        HStack(spacing: 8) {
            Text(rating)
                .font(.system(size: 14, weight: .semibold).monospacedDigit())
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("IMDb")
                .font(.system(size: 11, weight: .heavy))
                .foregroundStyle(LumenfinTheme.pureBlack)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(
                    RoundedRectangle(cornerRadius: 4, style: .continuous)
                        .fill(LumenfinTheme.imdbGold)
                )
        }
    }
}

public enum LumenfinButtonVariant: Sendable {
    case primary
    case secondary
    case destructive
    case destructiveProminent
}

public enum LumenfinButtonSize: Sendable {
    case small
    case regular
    case large

    var controlSize: ControlSize {
        switch self {
        case .small: return .small
        case .regular: return .regular
        case .large: return .large
        }
    }

    var font: Font {
        switch self {
        case .small: return .caption.weight(.semibold)
        case .regular: return .subheadline.weight(.semibold)
        case .large: return .headline.weight(.semibold)
        }
    }
}

public enum LumenfinColorSwatch {
    @MainActor
    private static var cache: [UInt64: Image] = [:]

    @MainActor
    public static func circleImage(hex: UInt32, diameter: CGFloat = 14) -> Image {
        let scaledDiameter = UInt64((diameter * 10).rounded())
        let cacheKey = (UInt64(hex) << 16) | (scaledDiameter & 0xFFFF)
        if let cached = cache[cacheKey] {
            return cached
        }
        let size = CGSize(width: diameter, height: diameter)
        let renderer = UIGraphicsImageRenderer(size: size)
        let uiImage = renderer.image { _ in
            let rect = CGRect(origin: .zero, size: size).insetBy(dx: 0.75, dy: 0.75)
            let r = CGFloat((hex >> 16) & 0xFF) / 255.0
            let g = CGFloat((hex >> 8) & 0xFF) / 255.0
            let b = CGFloat(hex & 0xFF) / 255.0
            UIColor(red: r, green: g, blue: b, alpha: 1.0).setFill()
            UIBezierPath(ovalIn: rect).fill()
            UIColor.white.withAlphaComponent(0.28).setStroke()
            let strokePath = UIBezierPath(ovalIn: rect)
            strokePath.lineWidth = 1.0
            strokePath.stroke()
        }
        let image = Image(uiImage: uiImage.withRenderingMode(.alwaysOriginal))
        cache[cacheKey] = image
        return image
    }
}

private struct LumenfinButtonModifier: ViewModifier {
    let variant: LumenfinButtonVariant
    let size: LumenfinButtonSize

    private var foregroundColor: Color {
        switch variant {
        case .primary, .destructiveProminent:
            return .white
        case .secondary:
            return LumenfinTheme.fgPrimary
        case .destructive:
            return LumenfinTheme.danger
        }
    }

    private var isProminent: Bool {
        switch variant {
        case .primary, .destructiveProminent:
            return true
        case .secondary, .destructive:
            return false
        }
    }

    private var resolvedTint: Color {
        switch variant {
        case .primary:
            return LumenfinTheme.accent
        case .secondary:
            return LumenfinTheme.fgPrimary
        case .destructive, .destructiveProminent:
            return LumenfinTheme.danger
        }
    }

    func body(content: Content) -> some View {
        content
            .font(size.font)
            .foregroundStyle(foregroundColor)
            .controlSize(size.controlSize)
            .buttonBorderShape(.capsule)
            .nativeGlassButton(prominent: isProminent)
            .tint(resolvedTint)
    }
}

private struct LumenfinIconButtonModifier: ViewModifier {
    let size: LumenfinButtonSize
    let foreground: Color?

    func body(content: Content) -> some View {
        let resolvedForeground = foreground ?? LumenfinTheme.fgPrimary
        content
            .labelStyle(.iconOnly)
            .foregroundStyle(resolvedForeground)
            .controlSize(size.controlSize)
            .buttonBorderShape(.circle)
            .nativeGlassButton()
            .tint(resolvedForeground)
    }
}

extension View {
    func lumenfinButton(
        _ variant: LumenfinButtonVariant = .secondary,
        size: LumenfinButtonSize = .regular
    ) -> some View {
        modifier(LumenfinButtonModifier(variant: variant, size: size))
    }

    func lumenfinIconButton(
        size: LumenfinButtonSize = .regular,
        foreground: Color? = nil
    ) -> some View {
        modifier(LumenfinIconButtonModifier(size: size, foreground: foreground))
    }

    @ViewBuilder
    func nativeGlassButton(prominent: Bool = false) -> some View {
        if #available(iOS 26, *) {
            if prominent {
                buttonStyle(.glassProminent)
            } else {
                buttonStyle(.glass)
            }
        } else if prominent {
            buttonStyle(.borderedProminent)
        } else {
            buttonStyle(.bordered)
        }
    }

    @ViewBuilder
    func nativeGlassSurface(in shape: some Shape) -> some View {
        if #available(iOS 26, *) {
            glassEffect(.regular, in: shape)
        } else {
            background(.regularMaterial, in: shape)
        }
    }

    func groupedCard(cornerRadius: CGFloat = 16) -> some View {
        background(
            RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                .fill(LumenfinTheme.cardBg)
        )
        .overlay(
            RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 0.75)
        )
    }

    func lumenfinSheetColorScheme() -> some View {
        preferredColorScheme(LumenfinTheme.preferredColorScheme)
            .toolbarColorScheme(LumenfinTheme.preferredColorScheme, for: .navigationBar)
    }

    func lumenfinSheetChrome(title: String) -> some View {
        navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(LumenfinTheme.preferredColorScheme, for: .navigationBar)
    }
}
