import Foundation
import SwiftUI
import XCTest

final class ThemeAndI18nTests: XCTestCase {
    func testAllSevenThemesRoundTripAndMatchLightMode() {
        XCTAssertEqual(AppThemeId.allCases.count, 7)

        let expectedSwatches: [AppThemeId: UInt32] = [
            .monochrome: 0x1A1A1A,
            .blueberry: 0x261D4A,
            .night: 0x111827,
            .ocean: 0x0E2F44,
            .lime: 0x1C311E,
            .vulcano: 0x3B1818,
            .paper: 0xD4D4D8,
        ]

        var seenBgPrimaries: Set<UInt32> = []
        for theme in AppThemeId.allCases {
            XCTAssertEqual(AppThemeId.fromId(theme.id), theme)
            XCTAssertEqual(AppThemeId.fromId("  \(theme.rawValue.uppercased()) \n"), theme)
            XCTAssertFalse(theme.label.isEmpty)
            XCTAssertEqual(theme.swatchHex, expectedSwatches[theme])
            XCTAssertEqual(theme.isLight, theme == .paper)
            XCTAssertEqual(theme.palette.scrimRgb, theme.palette.bgPrimary)
            seenBgPrimaries.insert(theme.palette.bgPrimary)
        }

        XCTAssertEqual(seenBgPrimaries.count, 7)
        XCTAssertEqual(AppThemeId.fromId("unknown-theme"), .monochrome)
        XCTAssertEqual(AppThemeId.fromId(""), .monochrome)
    }

    @MainActor
    func testAppThemeStateAppliesThemesAndExposesPalette() {
        let state = AppThemeState.shared
        let previous = state.activeTheme
        defer { state.activeTheme = previous }

        state.apply(themeId: "paper")
        XCTAssertEqual(state.activeTheme, .paper)
        XCTAssertTrue(state.activeTheme.isLight)
        XCTAssertEqual(state.palette, AppThemeId.paper.palette)
        XCTAssertEqual(AppThemeState.currentTheme, .paper)
        XCTAssertEqual(AppThemeState.currentPalette.bgPrimary, 0xF1F1F4)

        state.apply(themeId: "  OCEAN ")
        XCTAssertEqual(state.activeTheme, .ocean)
        XCTAssertFalse(state.activeTheme.isLight)
        XCTAssertEqual(state.palette.accent, 0x14B8A6)

        state.apply(themeId: "nonexistent")
        XCTAssertEqual(state.activeTheme, .monochrome)
    }

    @MainActor
    func testPaperThemeUsesLightPreferredColorSchemeAndDarkThemesUseDark() {
        let state = AppThemeState.shared
        let previous = state.activeTheme
        defer { state.activeTheme = previous }

        state.activeTheme = .paper
        XCTAssertTrue(LumenfinTheme.isLight)
        XCTAssertEqual(LumenfinTheme.preferredColorScheme, .light)

        for theme in AppThemeId.allCases where theme != .paper {
            state.activeTheme = theme
            XCTAssertFalse(LumenfinTheme.isLight)
            XCTAssertEqual(LumenfinTheme.preferredColorScheme, .dark)
        }
    }

    func testInterfaceLanguageCodesRoundTrip() {
        XCTAssertEqual(InterfaceLanguage.allCases.count, 6)

        for lang in InterfaceLanguage.allCases {
            XCTAssertEqual(InterfaceLanguage.fromCode(lang.code), lang)
            XCTAssertEqual(InterfaceLanguage.fromCode(" \(lang.code.uppercased()) "), lang)
            XCTAssertEqual(lang.id, lang.rawValue)
            XCTAssertFalse(lang.label.isEmpty)
        }

        XCTAssertEqual(InterfaceLanguage.fromCode("spa"), .es)
        XCTAssertEqual(InterfaceLanguage.fromCode("fra"), .fr)
        XCTAssertEqual(InterfaceLanguage.fromCode("fre"), .fr)
        XCTAssertEqual(InterfaceLanguage.fromCode("deu"), .de)
        XCTAssertEqual(InterfaceLanguage.fromCode("ger"), .de)
        XCTAssertEqual(InterfaceLanguage.fromCode("por"), .pt)
        XCTAssertEqual(InterfaceLanguage.fromCode("jpn"), .ja)
        XCTAssertEqual(InterfaceLanguage.fromCode("eng"), .en)
        XCTAssertEqual(InterfaceLanguage.fromCode("unknown"), .en)
        XCTAssertEqual(InterfaceLanguage.fromCode(""), .en)
    }

    func testAllL10nKeysHaveNonEmptyTranslationsAcrossAllSixLanguages() {
        XCTAssertFalse(L10nKey.allCases.isEmpty)

        for language in InterfaceLanguage.allCases {
            for key in L10nKey.allCases {
                let value = L10n.tr(key, language: language)
                XCTAssertFalse(
                    value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                    "Missing translation for \(key) in \(language.code)"
                )
            }
        }

        XCTAssertEqual(L10n.tr(.navLibrary, language: .en), "Watchlist")
        XCTAssertEqual(L10n.tr(.navLibrary, language: .es), "Por ver")
        XCTAssertEqual(L10n.tr(.downloadsOpenLibrary, language: .en), "Open Watchlist")
        XCTAssertEqual(L10n.tr(.navSettings, language: .ja), "設定")
        XCTAssertEqual(L10n.tr(.settingsTheme, language: .de), "Design")
        XCTAssertEqual(L10n.tr(.downloadsCompleted, language: .fr), "Téléchargés")
        XCTAssertEqual(L10n.tr(.playerDownloadVideo, language: .pt), "Baixar vídeo")
    }

    @MainActor
    func testAppLanguageStateDrivesActiveL10nLookup() {
        let state = AppLanguageState.shared
        let previous = state.activeLanguage
        defer { state.activeLanguage = previous }

        state.apply(languageCode: "es")
        XCTAssertEqual(state.activeLanguage, .es)
        XCTAssertEqual(L10n.tr(.navDiscover), "Explorar")

        state.apply(languageCode: "jpn")
        XCTAssertEqual(state.activeLanguage, .ja)
        XCTAssertEqual(L10n.tr(.navSettings), "設定")

        state.apply(languageCode: "invalid")
        XCTAssertEqual(state.activeLanguage, .en)
        XCTAssertEqual(L10n.tr(.navDiscover), "Discover")
    }
}
