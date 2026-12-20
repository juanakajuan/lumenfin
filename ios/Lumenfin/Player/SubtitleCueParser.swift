import Foundation
import UIKit

/// Converts KSPlayer subtitle output (which may contain KSPlayer's forced default font,
/// FFmpeg's synthetic ASS wrapper on SRT tracks, or raw HTML tags like `<i>`/`<b>`)
/// into clean semantic `SubtitleCueLine` values so user appearance settings always work.
public enum SubtitleCueParser {
    public static func isNativeASSTrack(codec: String, isExternal: Bool) -> Bool {
        let normalized = codec.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if normalized == "ass" || normalized == "ssa" {
            return true
        }
        _ = isExternal
        return false
    }

    /// Parses an `NSAttributedString` produced by KSPlayer into semantic cue lines.
    /// Deliberately ignores KSPlayer's `SubtitleModel.textFont` and FFmpeg's default
    /// synthetic `Arial 16pt` / white color so user font size, weight, color, and outline
    /// settings always take immediate visual effect.
    public static func parse(
        attributedText: NSAttributedString,
        isASSTrack: Bool,
        preserveASSStyling: Bool
    ) -> [SubtitleCueLine] {
        let fullLength = attributedText.length
        guard fullLength > 0 else { return [] }

        var rawSpans: [SubtitleCueSpan] = []

        attributedText.enumerateAttributes(
            in: NSRange(location: 0, length: fullLength),
            options: []
        ) { attrs, range, _ in
            let substring = (attributedText.string as NSString).substring(with: range)
            guard !substring.isEmpty else { return }

            let cleaned = stripASSTags(from: substring)
            guard !cleaned.isEmpty else { return }

            var attrItalic = false
            var attrBold = false
            var attrUnderline = false
            var attrStrike = false
            var attrCustomColor: UInt32? = nil

            if let obliqueness = attrs[.obliqueness] as? NSNumber, obliqueness.doubleValue > 0.01 {
                attrItalic = true
            }
            if let expansion = attrs[.expansion] as? NSNumber, expansion.doubleValue > 0.01 {
                attrBold = true
            }
            if let font = attrs[.font] as? UIFont {
                let traits = font.fontDescriptor.symbolicTraits
                if traits.contains(.traitItalic) {
                    attrItalic = true
                }
                if traits.contains(.traitBold) {
                    attrBold = true
                }
            }
            if let underline = attrs[.underlineStyle] as? NSNumber, underline.intValue != 0 {
                attrUnderline = true
            }
            if let strike = attrs[.strikethroughStyle] as? NSNumber, strike.intValue != 0 {
                attrStrike = true
            }

            if isASSTrack && preserveASSStyling,
               let uiColor = attrs[.foregroundColor] as? UIColor,
               let hex = nonDefaultAccentColorHex(from: uiColor)
            {
                attrCustomColor = hex
            }

            let htmlSpans = parseInlineHTML(
                cleaned,
                baseItalic: attrItalic,
                baseBold: attrBold,
                baseUnderline: attrUnderline,
                baseStrike: attrStrike,
                baseColorHex: attrCustomColor,
                allowColorTags: preserveASSStyling
            )
            rawSpans.append(contentsOf: htmlSpans)
        }

        return splitIntoTrimmedLines(rawSpans)
    }

    public static func stripASSTags(from text: String) -> String {
        var result = ""
        result.reserveCapacity(text.count)
        var inBrace = false
        for char in text {
            if char == "{" {
                inBrace = true
            } else if char == "}" {
                inBrace = false
            } else if !inBrace {
                result.append(char)
            }
        }
        return result
            .replacingOccurrences(of: "\\N", with: "\n")
            .replacingOccurrences(of: "\\n", with: "\n")
            .replacingOccurrences(of: "\\h", with: " ")
            .replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
    }

    /// Parses common SRT/VTT HTML inline tags (`<i>`, `<b>`, `<u>`, `<s>`, `<font color="...">`)
    /// while stripping unrecognized tags cleanly.
    public static func parseInlineHTML(
        _ input: String,
        baseItalic: Bool = false,
        baseBold: Bool = false,
        baseUnderline: Bool = false,
        baseStrike: Bool = false,
        baseColorHex: UInt32? = nil,
        allowColorTags: Bool = true
    ) -> [SubtitleCueSpan] {
        guard input.contains("<") else {
            return [SubtitleCueSpan(
                text: decodeBasicEntities(input),
                isItalic: baseItalic,
                isBold: baseBold,
                isUnderline: baseUnderline,
                isStrikethrough: baseStrike,
                customColorHex: baseColorHex
            )]
        }

        var spans: [SubtitleCueSpan] = []
        var italicDepth = baseItalic ? 1 : 0
        var boldDepth = baseBold ? 1 : 0
        var underlineDepth = baseUnderline ? 1 : 0
        var strikeDepth = baseStrike ? 1 : 0
        var colorStack: [UInt32] = baseColorHex.map { [$0] } ?? []

        var buffer = ""
        var index = input.startIndex

        func flushBuffer() {
            guard !buffer.isEmpty else { return }
            spans.append(SubtitleCueSpan(
                text: decodeBasicEntities(buffer),
                isItalic: italicDepth > 0,
                isBold: boldDepth > 0,
                isUnderline: underlineDepth > 0,
                isStrikethrough: strikeDepth > 0,
                customColorHex: colorStack.last
            ))
            buffer.removeAll(keepingCapacity: true)
        }

        while index < input.endIndex {
            let ch = input[index]
            if ch == "<", let closeIndex = input[index...].firstIndex(of: ">") {
                let rawTag = String(input[input.index(after: index)..<closeIndex])
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                let lowerTag = rawTag.lowercased()

                let isRecognizedTag =
                    lowerTag == "i" || lowerTag == "/i" ||
                    lowerTag == "b" || lowerTag == "/b" ||
                    lowerTag == "u" || lowerTag == "/u" ||
                    lowerTag == "s" || lowerTag == "/s" ||
                    lowerTag == "br" || lowerTag == "br/" || lowerTag == "br /" ||
                    lowerTag == "/font" || lowerTag.hasPrefix("font ") || lowerTag == "font" ||
                    lowerTag.hasPrefix("c.") || lowerTag == "/c" || lowerTag == "c"

                if isRecognizedTag {
                    flushBuffer()
                    switch lowerTag {
                    case "i":
                        italicDepth += 1
                    case "/i":
                        italicDepth = max(baseItalic ? 1 : 0, italicDepth - 1)
                    case "b":
                        boldDepth += 1
                    case "/b":
                        boldDepth = max(baseBold ? 1 : 0, boldDepth - 1)
                    case "u":
                        underlineDepth += 1
                    case "/u":
                        underlineDepth = max(baseUnderline ? 1 : 0, underlineDepth - 1)
                    case "s":
                        strikeDepth += 1
                    case "/s":
                        strikeDepth = max(baseStrike ? 1 : 0, strikeDepth - 1)
                    case "br", "br/", "br /":
                        buffer.append("\n")
                    case "/font":
                        let minCount = baseColorHex == nil ? 0 : 1
                        if colorStack.count > minCount {
                            colorStack.removeLast()
                        }
                    default:
                        if lowerTag.hasPrefix("font"), allowColorTags,
                           let hex = extractHTMLColorHex(from: rawTag)
                        {
                            colorStack.append(hex)
                        }
                    }
                    index = input.index(after: closeIndex)
                    continue
                }
            }

            buffer.append(ch)
            index = input.index(after: index)
        }

        flushBuffer()
        return spans
    }

    private static func splitIntoTrimmedLines(_ spans: [SubtitleCueSpan]) -> [SubtitleCueLine] {
        var lines: [[SubtitleCueSpan]] = [[]]
        for span in spans {
            let parts = span.text.split(separator: "\n", omittingEmptySubsequences: false)
            for (idx, part) in parts.enumerated() {
                if idx > 0 {
                    lines.append([])
                }
                let text = String(part)
                if !text.isEmpty {
                    lines[lines.count - 1].append(SubtitleCueSpan(
                        text: text,
                        isItalic: span.isItalic,
                        isBold: span.isBold,
                        isUnderline: span.isUnderline,
                        isStrikethrough: span.isStrikethrough,
                        customColorHex: span.customColorHex,
                        relativeSizeScale: span.relativeSizeScale
                    ))
                }
            }
        }

        return lines.compactMap { rawLineSpans in
            let trimmed = trimEdgeWhitespace(rawLineSpans)
            let plain = trimmed.map(\.text).joined()
            guard !plain.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                return nil
            }
            return SubtitleCueLine(spans: trimmed)
        }
    }

    private static func trimEdgeWhitespace(_ spans: [SubtitleCueSpan]) -> [SubtitleCueSpan] {
        var result = spans
        while let first = result.first {
            let trimmed = String(first.text.drop(while: { $0.isWhitespace }))
            if trimmed.isEmpty {
                result.removeFirst()
            } else if trimmed != first.text {
                result[0] = SubtitleCueSpan(
                    text: trimmed,
                    isItalic: first.isItalic,
                    isBold: first.isBold,
                    isUnderline: first.isUnderline,
                    isStrikethrough: first.isStrikethrough,
                    customColorHex: first.customColorHex,
                    relativeSizeScale: first.relativeSizeScale
                )
                break
            } else {
                break
            }
        }
        while let last = result.last {
            var chars = last.text
            while let c = chars.last, c.isWhitespace {
                chars.removeLast()
            }
            if chars.isEmpty {
                result.removeLast()
            } else if chars != last.text {
                result[result.count - 1] = SubtitleCueSpan(
                    text: chars,
                    isItalic: last.isItalic,
                    isBold: last.isBold,
                    isUnderline: last.isUnderline,
                    isStrikethrough: last.isStrikethrough,
                    customColorHex: last.customColorHex,
                    relativeSizeScale: last.relativeSizeScale
                )
                break
            } else {
                break
            }
        }
        return result
    }

    private static func decodeBasicEntities(_ text: String) -> String {
        guard text.contains("&") else { return text }
        return text
            .replacingOccurrences(of: "&amp;", with: "&")
            .replacingOccurrences(of: "&lt;", with: "<")
            .replacingOccurrences(of: "&gt;", with: ">")
            .replacingOccurrences(of: "&quot;", with: "\"")
            .replacingOccurrences(of: "&#39;", with: "'")
            .replacingOccurrences(of: "&apos;", with: "'")
            .replacingOccurrences(of: "&nbsp;", with: " ")
    }

    /// Returns a 24-bit RGB hex value ONLY for deliberate non-default accent colors
    /// (ignoring default pure white / near-white / near-black so user Text Color always works).
    private static func nonDefaultAccentColorHex(from color: UIColor) -> UInt32? {
        var r: CGFloat = 0
        var g: CGFloat = 0
        var b: CGFloat = 0
        var a: CGFloat = 0
        guard color.getRed(&r, green: &g, blue: &b, alpha: &a), a > 0.1 else {
            return nil
        }
        // Ignore pure/near white (FFmpeg's default ASS PrimaryColour is &HFFFFFF) and near-black.
        if r > 0.94 && g > 0.94 && b > 0.94 {
            return nil
        }
        if r < 0.08 && g < 0.08 && b < 0.08 {
            return nil
        }
        let ri = UInt32(round(min(max(r, 0), 1) * 255))
        let gi = UInt32(round(min(max(g, 0), 1) * 255))
        let bi = UInt32(round(min(max(b, 0), 1) * 255))
        return (ri << 16) | (gi << 8) | bi
    }

    private static func extractHTMLColorHex(from rawTag: String) -> UInt32? {
        guard let range = rawTag.range(of: "color=", options: .caseInsensitive) else {
            return nil
        }
        var value = String(rawTag[range.upperBound...])
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if value.hasPrefix("\"") || value.hasPrefix("'") {
            let quote = value.removeFirst()
            if let end = value.firstIndex(of: quote) {
                value = String(value[..<end])
            }
        } else if let space = value.firstIndex(where: \.isWhitespace) {
            value = String(value[..<space])
        }
        let lower = value.lowercased()
        switch lower {
        case "yellow": return 0xF6D32D
        case "cyan", "aqua": return 0x5CE1E6
        case "green", "lime": return 0x57E389
        case "red": return 0xF87171
        case "orange": return 0xFB923C
        case "white": return nil
        default:
            let cleaned = lower.hasPrefix("#") ? String(lower.dropFirst()) : lower
            guard cleaned.count == 6, let parsed = UInt32(cleaned, radix: 16) else {
                return nil
            }
            if parsed == 0xFFFFFF || parsed == 0x000000 {
                return nil
            }
            return parsed
        }
    }
}
