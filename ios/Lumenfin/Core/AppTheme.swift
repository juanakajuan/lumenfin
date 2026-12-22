import Foundation
import Observation

public struct AppThemePalette: Equatable, Sendable {
    public let bgPrimary: UInt32
    public let bgElevated: UInt32
    public let cardBg: UInt32
    public let surface: UInt32
    public let surfaceHover: UInt32
    public let surfaceStrong: UInt32
    public let borderSubtle: UInt32
    public let borderMedium: UInt32
    public let borderGlass: UInt32
    public let borderActive: UInt32
    public let overlayPanel: UInt32
    public let overlayBadge: UInt32
    public let overlayPlay: UInt32
    public let overlayScrim: UInt32
    public let cellEmptyBg: UInt32
    public let progressTrack: UInt32
    public let fgPrimary: UInt32
    public let fgSecondary: UInt32
    public let fgTertiary: UInt32
    public let fgMuted: UInt32
    public let accent: UInt32
    public let accentHover: UInt32
    public let accentSoft: UInt32
    public let accentBorder: UInt32
    public let pageBgStart: UInt32
    public let pageBgEnd: UInt32
    public let scrimRgb: UInt32

    public init(
        bgPrimary: UInt32,
        bgElevated: UInt32,
        cardBg: UInt32,
        surface: UInt32,
        surfaceHover: UInt32,
        surfaceStrong: UInt32,
        borderSubtle: UInt32,
        borderMedium: UInt32,
        borderGlass: UInt32,
        borderActive: UInt32,
        overlayPanel: UInt32,
        overlayBadge: UInt32,
        overlayPlay: UInt32,
        overlayScrim: UInt32,
        cellEmptyBg: UInt32,
        progressTrack: UInt32,
        fgPrimary: UInt32,
        fgSecondary: UInt32,
        fgTertiary: UInt32,
        fgMuted: UInt32,
        accent: UInt32,
        accentHover: UInt32,
        accentSoft: UInt32,
        accentBorder: UInt32,
        pageBgStart: UInt32,
        pageBgEnd: UInt32,
        scrimRgb: UInt32
    ) {
        self.bgPrimary = bgPrimary
        self.bgElevated = bgElevated
        self.cardBg = cardBg
        self.surface = surface
        self.surfaceHover = surfaceHover
        self.surfaceStrong = surfaceStrong
        self.borderSubtle = borderSubtle
        self.borderMedium = borderMedium
        self.borderGlass = borderGlass
        self.borderActive = borderActive
        self.overlayPanel = overlayPanel
        self.overlayBadge = overlayBadge
        self.overlayPlay = overlayPlay
        self.overlayScrim = overlayScrim
        self.cellEmptyBg = cellEmptyBg
        self.progressTrack = progressTrack
        self.fgPrimary = fgPrimary
        self.fgSecondary = fgSecondary
        self.fgTertiary = fgTertiary
        self.fgMuted = fgMuted
        self.accent = accent
        self.accentHover = accentHover
        self.accentSoft = accentSoft
        self.accentBorder = accentBorder
        self.pageBgStart = pageBgStart
        self.pageBgEnd = pageBgEnd
        self.scrimRgb = scrimRgb
    }
}

public enum AppThemeId: String, CaseIterable, Codable, Hashable, Identifiable, Sendable {
    case monochrome
    case blueberry
    case night
    case ocean
    case lime
    case vulcano
    case paper

    public var id: String {
        rawValue
    }

    public var label: String {
        switch self {
        case .monochrome: return "Monochrome"
        case .blueberry: return "Blueberry"
        case .night: return "Night"
        case .ocean: return "Ocean"
        case .lime: return "Lime"
        case .vulcano: return "Vulcano"
        case .paper: return "Paper"
        }
    }

    public var swatchHex: UInt32 {
        switch self {
        case .monochrome: return 0x1A1A1A
        case .blueberry: return 0x261D4A
        case .night: return 0x111827
        case .ocean: return 0x0E2F44
        case .lime: return 0x1C311E
        case .vulcano: return 0x3B1818
        case .paper: return 0xD4D4D8
        }
    }

    public var isLight: Bool {
        self == .paper
    }

    public static func fromId(_ raw: String) -> AppThemeId {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "blueberry": return .blueberry
        case "night": return .night
        case "ocean": return .ocean
        case "lime": return .lime
        case "vulcano": return .vulcano
        case "paper": return .paper
        default: return .monochrome
        }
    }

    public var palette: AppThemePalette {
        switch self {
        case .monochrome:
            return AppThemePalette(
                bgPrimary: 0x0B0B0B,
                bgElevated: 0x131317,
                cardBg: 0x161616,
                surface: 0xFFFFFF12,
                surfaceHover: 0xFFFFFF21,
                surfaceStrong: 0xFFFFFF30,
                borderSubtle: 0xFFFFFF1A,
                borderMedium: 0xFFFFFF2C,
                borderGlass: 0xFFFFFF33,
                borderActive: 0xFFFFFFE6,
                overlayPanel: 0x101014BF,
                overlayBadge: 0x0B0B0BA8,
                overlayPlay: 0x0B0B0B80,
                overlayScrim: 0x0B0B0BD6,
                cellEmptyBg: 0xFFFFFF06,
                progressTrack: 0xFFFFFF4D,
                fgPrimary: 0xFFFFFFEB,
                fgSecondary: 0xFFFFFFA6,
                fgTertiary: 0xFFFFFF73,
                fgMuted: 0xFFFFFF4D,
                accent: 0x7B5BF5,
                accentHover: 0x8F74F8,
                accentSoft: 0x7B5BF52E,
                accentBorder: 0x7B5BF566,
                pageBgStart: 0x0B0B0BD6,
                pageBgEnd: 0x131317DE,
                scrimRgb: 0x0B0B0B
            )
        case .blueberry:
            return AppThemePalette(
                bgPrimary: 0x100D21,
                bgElevated: 0x1C153A,
                cardBg: 0x1A1536,
                surface: 0xD9CCFF14,
                surfaceHover: 0xD9CCFF24,
                surfaceStrong: 0xD9CCFF36,
                borderSubtle: 0xD9CCFF1F,
                borderMedium: 0xD9CCFF33,
                borderGlass: 0xD9CCFF3B,
                borderActive: 0xF4F0FFE6,
                overlayPanel: 0x15102CC4,
                overlayBadge: 0x100D21B0,
                overlayPlay: 0x100D2188,
                overlayScrim: 0x100D21D8,
                cellEmptyBg: 0xD9CCFF08,
                progressTrack: 0xD9CCFF4D,
                fgPrimary: 0xF5F2FFEB,
                fgSecondary: 0xE2DBFFA8,
                fgTertiary: 0xC9BEFF78,
                fgMuted: 0xB6A8FF52,
                accent: 0x9B7BFF,
                accentHover: 0xB096FF,
                accentSoft: 0x9B7BFF30,
                accentBorder: 0x9B7BFF6E,
                pageBgStart: 0x100D21D8,
                pageBgEnd: 0x1C153AE0,
                scrimRgb: 0x100D21
            )
        case .night:
            return AppThemePalette(
                bgPrimary: 0x0B1120,
                bgElevated: 0x131E36,
                cardBg: 0x131D33,
                surface: 0xC8DCFF14,
                surfaceHover: 0xC8DCFF24,
                surfaceStrong: 0xC8DCFF34,
                borderSubtle: 0xC8DCFF1C,
                borderMedium: 0xC8DCFF30,
                borderGlass: 0xC8DCFF38,
                borderActive: 0xEEF5FFE6,
                overlayPanel: 0x0F172AC4,
                overlayBadge: 0x0B1120B0,
                overlayPlay: 0x0B112088,
                overlayScrim: 0x0B1120D8,
                cellEmptyBg: 0xC8DCFF08,
                progressTrack: 0xC8DCFF4D,
                fgPrimary: 0xF1F5F9EB,
                fgSecondary: 0xCBD5E1AD,
                fgTertiary: 0x94A3B885,
                fgMuted: 0x64748B66,
                accent: 0x3B82F6,
                accentHover: 0x60A5FA,
                accentSoft: 0x3B82F62E,
                accentBorder: 0x3B82F66B,
                pageBgStart: 0x0B1120D8,
                pageBgEnd: 0x131E36E0,
                scrimRgb: 0x0B1120
            )
        case .ocean:
            return AppThemePalette(
                bgPrimary: 0x071923,
                bgElevated: 0x0E2A3B,
                cardBg: 0x0E2736,
                surface: 0xBAF2FF14,
                surfaceHover: 0xBAF2FF24,
                surfaceStrong: 0xBAF2FF34,
                borderSubtle: 0xBAF2FF1C,
                borderMedium: 0xBAF2FF30,
                borderGlass: 0xBAF2FF38,
                borderActive: 0xEBFCFFE6,
                overlayPanel: 0x0A202DC4,
                overlayBadge: 0x071923B0,
                overlayPlay: 0x07192388,
                overlayScrim: 0x071923D8,
                cellEmptyBg: 0xBAF2FF08,
                progressTrack: 0xBAF2FF4D,
                fgPrimary: 0xECFEFFEB,
                fgSecondary: 0xBBE8F2A8,
                fgTertiary: 0x8AD0DF78,
                fgMuted: 0x63AFC252,
                accent: 0x14B8A6,
                accentHover: 0x2DD4BF,
                accentSoft: 0x14B8A62E,
                accentBorder: 0x14B8A66B,
                pageBgStart: 0x071923D8,
                pageBgEnd: 0x0E2A3BE0,
                scrimRgb: 0x071923
            )
        case .lime:
            return AppThemePalette(
                bgPrimary: 0x0B160D,
                bgElevated: 0x142918,
                cardBg: 0x142417,
                surface: 0xCFFFD614,
                surfaceHover: 0xCFFFD624,
                surfaceStrong: 0xCFFFD634,
                borderSubtle: 0xCFFFD61C,
                borderMedium: 0xCFFFD630,
                borderGlass: 0xCFFFD638,
                borderActive: 0xF2FFF4E6,
                overlayPanel: 0x101F13C4,
                overlayBadge: 0x0B160DB0,
                overlayPlay: 0x0B160D88,
                overlayScrim: 0x0B160DD8,
                cellEmptyBg: 0xCFFFD608,
                progressTrack: 0xCFFFD64D,
                fgPrimary: 0xF2FDF4EB,
                fgSecondary: 0xC4E8CBA8,
                fgTertiary: 0x94C99E7A,
                fgMuted: 0x6CA37754,
                accent: 0x65A30D,
                accentHover: 0x84CC16,
                accentSoft: 0x65A30D30,
                accentBorder: 0x65A30D6B,
                pageBgStart: 0x0B160DD8,
                pageBgEnd: 0x142918E0,
                scrimRgb: 0x0B160D
            )
        case .vulcano:
            return AppThemePalette(
                bgPrimary: 0x180B0B,
                bgElevated: 0x2B1414,
                cardBg: 0x281313,
                surface: 0xFFD1C914,
                surfaceHover: 0xFFD1C924,
                surfaceStrong: 0xFFD1C934,
                borderSubtle: 0xFFD1C91C,
                borderMedium: 0xFFD1C930,
                borderGlass: 0xFFD1C938,
                borderActive: 0xFFF3F0E6,
                overlayPanel: 0x221010C4,
                overlayBadge: 0x180B0BB0,
                overlayPlay: 0x180B0B88,
                overlayScrim: 0x180B0BD8,
                cellEmptyBg: 0xFFD1C908,
                progressTrack: 0xFFD1C94D,
                fgPrimary: 0xFFF5F3EB,
                fgSecondary: 0xF2C8C2A8,
                fgTertiary: 0xDBA0987A,
                fgMuted: 0xB57A7254,
                accent: 0xEA580C,
                accentHover: 0xF97316,
                accentSoft: 0xEA580C30,
                accentBorder: 0xEA580C6E,
                pageBgStart: 0x180B0BD8,
                pageBgEnd: 0x2B1414E0,
                scrimRgb: 0x180B0B
            )
        case .paper:
            return AppThemePalette(
                bgPrimary: 0xF1F1F4,
                bgElevated: 0xE9E9EF,
                cardBg: 0xFFFFFF,
                surface: 0x1414180F,
                surfaceHover: 0x1414181A,
                surfaceStrong: 0x14141828,
                borderSubtle: 0x14141818,
                borderMedium: 0x1414182B,
                borderGlass: 0x14141826,
                borderActive: 0x141418D9,
                overlayPanel: 0xF6F6F9E8,
                overlayBadge: 0x141418BD,
                overlayPlay: 0x1414188C,
                overlayScrim: 0xF1F1F4E0,
                cellEmptyBg: 0x14141808,
                progressTrack: 0x14141838,
                fgPrimary: 0x141418EB,
                fgSecondary: 0x141418A8,
                fgTertiary: 0x14141878,
                fgMuted: 0x14141852,
                accent: 0x6246EA,
                accentHover: 0x745AF2,
                accentSoft: 0x6246EA24,
                accentBorder: 0x6246EA5C,
                pageBgStart: 0xF3F3F6EB,
                pageBgEnd: 0xE9E9EFF0,
                scrimRgb: 0xF1F1F4
            )
        }
    }
}

private final class AppThemeSnapshotStore: @unchecked Sendable {
    static let shared = AppThemeSnapshotStore()
    private let lock = NSLock()
    private var theme: AppThemeId = .monochrome

    func read() -> AppThemeId {
        lock.lock()
        defer { lock.unlock() }
        return theme
    }

    func write(_ value: AppThemeId) {
        lock.lock()
        theme = value
        lock.unlock()
    }
}

@MainActor
@Observable
public final class AppThemeState {
    public static let shared = AppThemeState(activeTheme: .monochrome, isSharedInstance: true)

    @ObservationIgnored
    private let isSharedInstance: Bool

    public var activeTheme: AppThemeId = .monochrome {
        didSet {
            if isSharedInstance {
                AppThemeSnapshotStore.shared.write(activeTheme)
            }
        }
    }

    public init(activeTheme: AppThemeId = .monochrome) {
        self.isSharedInstance = false
        self.activeTheme = activeTheme
    }

    private init(activeTheme: AppThemeId, isSharedInstance: Bool) {
        self.isSharedInstance = isSharedInstance
        self.activeTheme = activeTheme
        if isSharedInstance {
            AppThemeSnapshotStore.shared.write(activeTheme)
        }
    }

    public func apply(themeId: String) {
        activeTheme = AppThemeId.fromId(themeId)
    }

    public var palette: AppThemePalette {
        activeTheme.palette
    }

    public nonisolated static var currentTheme: AppThemeId {
        if Thread.isMainThread {
            return MainActor.assumeIsolated { shared.activeTheme }
        }
        return AppThemeSnapshotStore.shared.read()
    }

    public nonisolated static var currentPalette: AppThemePalette {
        currentTheme.palette
    }
}
