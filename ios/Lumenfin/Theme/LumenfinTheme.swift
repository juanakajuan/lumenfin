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
    public static let progressTrack = Color.white.opacity(0.30)

    // Foreground monochrome text hierarchy
    public static let fgPrimary = Color.white.opacity(0.92)
    public static let fgSecondary = Color.white.opacity(0.65)
    public static let fgTertiary = Color.white.opacity(0.45)
    public static let fgMuted = Color.white.opacity(0.30)

    // Authentic Stremio accent & semantic colors
    public static let accent = Color(hex: 0x7B5BF5)
    public static let accentSoft = Color(hex: 0x7B5BF5, alpha: 0.18)
    public static let accentBorder = Color(hex: 0x7B5BF5, alpha: 0.40)

    public static let action = Color(hex: 0x22B365)
    public static let actionSoft = Color(hex: 0x22B365, alpha: 0.16)
    public static let actionBorder = Color(hex: 0x22B365, alpha: 0.40)

    public static let notice = Color(hex: 0xF6C700)
    public static let imdbGold = Color(hex: 0xF5C518)
    public static let warning = Color(hex: 0xDC9718)
    public static let danger = Color(hex: 0xDC2626)
    public static let dangerSoft = Color(hex: 0xDC2626, alpha: 0.15)

    // Gradients
    public static let pageBackground = LinearGradient(
        colors: [Color(hex: 0x0B0B0B), Color(hex: 0x111115)],
        startPoint: .topLeading,
        endPoint: .bottomTrailing
    )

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
        colors: [Color.black.opacity(0.0), Color.black.opacity(0.92)],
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
                            .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                    )
            )
    }
}

public extension View {
    func lumenfinGlassCard(cornerRadius: CGFloat = 16) -> some View {
        modifier(GlassCardModifier(cornerRadius: cornerRadius))
    }
}
