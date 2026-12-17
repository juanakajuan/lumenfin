import SwiftUI

public enum LumenfinTheme {
    // Pure monochrome dark background and surface tokens (exact match to desktop theme.rs)
    public static let bgPrimary = Color(hex: 0x0B0B0B)
    public static let bgElevated = Color(hex: 0x131317)
    public static let cardBg = Color(hex: 0x161616)
    public static let pureBlack = Color(hex: 0x000000)

    // Translucent monochrome overlays and borders
    public static let surface = Color.white.opacity(0.07)
    public static let surfaceHover = Color.white.opacity(0.13)
    public static let surfaceStrong = Color.white.opacity(0.19)
    public static let borderSubtle = Color.white.opacity(0.10)
    public static let borderMedium = Color.white.opacity(0.17)
    public static let borderGlass = Color.white.opacity(0.20)
    public static let borderActive = Color.white.opacity(0.90)
    public static let overlayPanel = Color(hex: 0x101014, alpha: 0.78)
    public static let overlayBadge = Color(hex: 0x0B0B0B, alpha: 0.68)
    public static let overlayPlay = Color(hex: 0x0B0B0B, alpha: 0.50)
    public static let overlayScrim = Color(hex: 0x0B0B0B, alpha: 0.84)
    public static let thumbScrim = Color(hex: 0x000000, alpha: 0.40)
    public static let cellEmptyBg = Color.white.opacity(0.025)
    public static let progressTrack = Color.white.opacity(0.30)
    public static let modalBackdrop = Color.black.opacity(0.50)

    // Foreground monochrome text hierarchy
    public static let fgPrimary = Color.white.opacity(0.92)
    public static let fgSecondary = Color.white.opacity(0.65)
    public static let fgTertiary = Color.white.opacity(0.45)
    public static let fgMuted = Color.white.opacity(0.30)

    // Authentic Stremio accent & semantic colors
    public static let accent = Color(hex: 0x7B5BF5)
    public static let accentHover = Color(hex: 0x8F74F8)
    public static let accentSoft = Color(hex: 0x7B5BF5, alpha: 0.18)
    public static let accentBorder = Color(hex: 0x7B5BF5, alpha: 0.40)

    public static let action = Color(hex: 0x22B365)
    public static let actionHover = Color(hex: 0x2BC773)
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

    // Gradients (41 deg linear gradient matching desktop page_bg)
    public static let pageBackgroundGradient = LinearGradient(
        colors: [Color(hex: 0x0B0B0B), Color(hex: 0x131317)],
        startPoint: UnitPoint(x: 0.172, y: 0.123),
        endPoint: UnitPoint(x: 0.828, y: 0.877)
    )

    public static let pageBackground = pageBackgroundGradient

    public static let glassNavGradient = LinearGradient(
        colors: [Color(hex: 0x24242A, alpha: 0.86), Color(hex: 0x131317, alpha: 0.82)],
        startPoint: .top,
        endPoint: .bottom
    )

    public static let glassPanelGradient = LinearGradient(
        colors: [Color(hex: 0x1E1E24, alpha: 0.88), Color(hex: 0x101014, alpha: 0.84)],
        startPoint: .top,
        endPoint: .bottom
    )

    public static let glassModalGradient = LinearGradient(
        colors: [Color(hex: 0x202026, alpha: 0.92), Color(hex: 0x131317, alpha: 0.90)],
        startPoint: .top,
        endPoint: .bottom
    )

    public static let scrimLeft = LinearGradient(
        stops: [
            .init(color: Color(hex: 0x0B0B0B, alpha: 0.90), location: 0.0),
            .init(color: Color(hex: 0x0B0B0B, alpha: 0.0), location: 0.72)
        ],
        startPoint: .leading,
        endPoint: .trailing
    )

    public static let heroBottomScrim = LinearGradient(
        stops: [
            .init(color: Color(hex: 0x0B0B0B, alpha: 0.0), location: 0.0),
            .init(color: Color(hex: 0x0B0B0B, alpha: 0.35), location: 0.45),
            .init(color: Color(hex: 0x0B0B0B, alpha: 0.88), location: 0.78),
            .init(color: Color(hex: 0x0B0B0B, alpha: 1.0), location: 1.0)
        ],
        startPoint: .top,
        endPoint: .bottom
    )

    public static let heroTopScrim = LinearGradient(
        colors: [Color(hex: 0x0B0B0B, alpha: 0.70), Color(hex: 0x0B0B0B, alpha: 0.0)],
        startPoint: .top,
        endPoint: .bottom
    )

    public static let cardBottomScrim = LinearGradient(
        stops: [
            .init(color: Color.black.opacity(0.0), location: 0.32),
            .init(color: Color.black.opacity(0.92), location: 1.0)
        ],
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
        // Outer rounded diamond prism (from desktop icons::BRAND)
        path.move(to: pt(12.0, 2.2))
        path.addCurve(to: pt(13.65, 2.9), control1: pt(12.6, 2.2), control2: pt(13.2, 2.45))
        path.addLine(to: pt(21.1, 10.35))
        path.addCurve(to: pt(21.1, 13.65), control1: pt(22.0, 11.25), control2: pt(22.0, 12.75))
        path.addLine(to: pt(13.65, 21.1))
        path.addCurve(to: pt(10.35, 21.1), control1: pt(12.75, 22.0), control2: pt(11.25, 22.0))
        path.addLine(to: pt(2.9, 13.65))
        path.addCurve(to: pt(2.9, 10.35), control1: pt(2.0, 12.75), control2: pt(2.0, 11.25))
        path.addLine(to: pt(10.35, 2.9))
        path.addCurve(to: pt(12.0, 2.2), control1: pt(10.8, 2.45), control2: pt(11.4, 2.2))
        path.closeSubpath()

        // Inner play-fin cutout (even-odd fill rule)
        path.move(to: pt(10.1, 8.4))
        path.addCurve(to: pt(8.85, 9.1), control1: pt(9.55, 8.05), control2: pt(8.85, 8.45))
        path.addLine(to: pt(8.85, 14.9))
        path.addCurve(to: pt(10.1, 15.6), control1: pt(8.85, 15.55), control2: pt(9.55, 15.95))
        path.addLine(to: pt(14.7, 12.7))
        path.addCurve(to: pt(14.7, 11.3), control1: pt(15.2, 12.38), control2: pt(15.2, 11.62))
        path.addLine(to: pt(10.1, 8.4))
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
            .fill(LumenfinTheme.accent, style: FillStyle(eoFill: true))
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

public struct GlassCardModifier: ViewModifier {
    public let cornerRadius: CGFloat

    public init(cornerRadius: CGFloat = 16) {
        self.cornerRadius = cornerRadius
    }

    public func body(content: Content) -> some View {
        content
            .background(
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .fill(LumenfinTheme.glassPanelGradient)
                    .overlay(
                        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                            .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                    )
                    .shadow(color: Color.black.opacity(0.40), radius: 14, y: 8)
                    .shadow(color: Color.black.opacity(0.25), radius: 4, y: 2)
            )
    }
}

public struct GlassModalModifier: ViewModifier {
    public let cornerRadius: CGFloat

    public init(cornerRadius: CGFloat = 20) {
        self.cornerRadius = cornerRadius
    }

    public func body(content: Content) -> some View {
        content
            .background(
                RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                    .fill(LumenfinTheme.glassModalGradient)
                    .overlay(
                        RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
                            .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                    )
                    .shadow(color: Color.black.opacity(0.50), radius: 22, y: 14)
                    .shadow(color: Color.black.opacity(0.30), radius: 6, y: 4)
            )
    }
}

public extension View {
    func lumenfinGlassCard(cornerRadius: CGFloat = 16) -> some View {
        modifier(GlassCardModifier(cornerRadius: cornerRadius))
    }

    func lumenfinGlassModal(cornerRadius: CGFloat = 20) -> some View {
        modifier(GlassModalModifier(cornerRadius: cornerRadius))
    }
}
