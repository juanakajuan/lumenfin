import UIKit
import XCTest

final class SubtitleCueParserTests: XCTestCase {
    func testIgnoresKSPlayerForcedFontAndFFmpegDefaultWhiteOnSRT() {
        // Simulates FFmpeg decoding an embedded MKV SRT track through AssParse
        // + KSPlayer's SubtitleModel stamping SubtitleModel.textFont (16pt system font).
        let attrs: [NSAttributedString.Key: Any] = [
            .font: UIFont.systemFont(ofSize: 16),
            .foregroundColor: UIColor.white,
            .strokeWidth: -1.0,
            .strokeColor: UIColor.black,
        ]
        let input = NSAttributedString(string: "Hello world", attributes: attrs)

        let lines = SubtitleCueParser.parse(
            attributedText: input,
            isASSTrack: false,
            preserveASSStyling: true
        )

        XCTAssertEqual(lines.count, 1)
        XCTAssertEqual(lines[0].spans.count, 1)
        let span = lines[0].spans[0]
        XCTAssertEqual(span.text, "Hello world")
        XCTAssertFalse(span.isBold)
        XCTAssertFalse(span.isItalic)
        XCTAssertNil(span.customColorHex, "Default white must not override user Text Color")
        XCTAssertNil(span.relativeSizeScale, "Default 16pt font must not override user Font Size")
    }

    func testParsesInlineHTMLFormattingInSRT() {
        let input = NSAttributedString(string: "The spice must <i>flow</i>.<br/><b>Now!</b>")
        let lines = SubtitleCueParser.parse(
            attributedText: input,
            isASSTrack: false,
            preserveASSStyling: true
        )

        XCTAssertEqual(lines.count, 2)
        XCTAssertEqual(lines[0].plainText, "The spice must flow.")
        XCTAssertEqual(lines[0].spans.count, 3)
        XCTAssertFalse(lines[0].spans[0].isItalic)
        XCTAssertTrue(lines[0].spans[1].isItalic)
        XCTAssertEqual(lines[0].spans[1].text, "flow")

        XCTAssertEqual(lines[1].plainText, "Now!")
        XCTAssertTrue(lines[1].spans[0].isBold)
    }

    func testPreservesCustomASSColorOnlyWhenEnabledOnASSTracks() {
        let accentYellow = UIColor(red: 1.0, green: 0.85, blue: 0.2, alpha: 1.0)
        let input = NSAttributedString(
            string: "Sign text",
            attributes: [
                .foregroundColor: accentYellow,
                .obliqueness: 1.0,
            ]
        )

        let styledASS = SubtitleCueParser.parse(
            attributedText: input,
            isASSTrack: true,
            preserveASSStyling: true
        )
        XCTAssertNotNil(styledASS.first?.spans.first?.customColorHex)
        XCTAssertEqual(styledASS.first?.spans.first?.isItalic, true)

        let strippedASS = SubtitleCueParser.parse(
            attributedText: input,
            isASSTrack: true,
            preserveASSStyling: false
        )
        XCTAssertNil(strippedASS.first?.spans.first?.customColorHex)
        XCTAssertEqual(strippedASS.first?.spans.first?.isItalic, true)

        let nonASS = SubtitleCueParser.parse(
            attributedText: input,
            isASSTrack: false,
            preserveASSStyling: true
        )
        XCTAssertNil(nonASS.first?.spans.first?.customColorHex)
    }

    func testStripsRawASSTagsAndDecodesLineBreaks() {
        let input = NSAttributedString(string: "{\\an8\\be1}First line\\NSecond line")
        let lines = SubtitleCueParser.parse(
            attributedText: input,
            isASSTrack: false,
            preserveASSStyling: false
        )

        XCTAssertEqual(lines.map(\.plainText), ["First line", "Second line"])
    }

    func testLegacySubtitleAppearanceJSONDecodesWithCleanDefaults() throws {
        let legacyJSON = """
        {
          "fontSize": 28.0,
          "isBold": true,
          "color": "yellow",
          "backgroundOpacity": 0.45,
          "verticalMargin": 36.0
        }
        """.data(using: .utf8)!

        let decoded = try JSONDecoder().decode(SubtitleAppearance.self, from: legacyJSON)
        XCTAssertEqual(decoded.fontSize, 28.0)
        XCTAssertTrue(decoded.isBold)
        XCTAssertEqual(decoded.color, .yellow)
        XCTAssertEqual(decoded.backgroundOpacity, 0.45)
        XCTAssertEqual(decoded.verticalMargin, 36.0)
        XCTAssertEqual(decoded.fontFamily, .system)
        XCTAssertEqual(decoded.outlineThickness, .medium)
        XCTAssertTrue(decoded.dropShadow)
    }
}
