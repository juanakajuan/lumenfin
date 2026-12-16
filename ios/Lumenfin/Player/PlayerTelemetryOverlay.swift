import SwiftUI

public struct PlayerTelemetryOverlay: View {
    private let telemetry: PlayerTelemetry

    public init(telemetry: PlayerTelemetry) {
        self.telemetry = telemetry
    }

    private enum HealthStatus {
        case smooth
        case dropping
        case stuttering

        var label: String {
            switch self {
            case .smooth: return "SMOOTH"
            case .dropping: return "DROPPING"
            case .stuttering: return "STUTTERING"
            }
        }

        var color: Color {
            switch self {
            case .smooth: return LumenfinTheme.action
            case .dropping: return LumenfinTheme.warning
            case .stuttering: return LumenfinTheme.danger
            }
        }

        var background: Color {
            switch self {
            case .smooth: return LumenfinTheme.actionSoft
            case .dropping: return LumenfinTheme.warning.opacity(0.16)
            case .stuttering: return LumenfinTheme.dangerSoft
            }
        }
    }

    private var healthStatus: HealthStatus {
        if telemetry.droppedFrames >= 15 {
            return .stuttering
        }
        if telemetry.droppedFrames > 0 {
            return .dropping
        }
        return .smooth
    }

    private var dropsColor: Color {
        switch telemetry.droppedFrames {
        case ...0:
            return LumenfinTheme.action
        case 1...14:
            return LumenfinTheme.warning
        default:
            return LumenfinTheme.danger
        }
    }

    private var dropsBackground: Color {
        switch telemetry.droppedFrames {
        case ...0:
            return LumenfinTheme.surface
        case 1...14:
            return LumenfinTheme.warning.opacity(0.16)
        default:
            return LumenfinTheme.dangerSoft
        }
    }

    private var videoPipelineLabel: String {
        let rawCodec = telemetry.videoCodec.trimmingCharacters(in: .whitespacesAndNewlines)
        let upperCodec = rawCodec.uppercased()
        let codecText: String
        if upperCodec.isEmpty {
            codecText = "—"
        } else if upperCodec.contains("H.265") || upperCodec.contains("HEVC") {
            codecText = "HEVC"
        } else if upperCodec.contains("H.264") || upperCodec.contains("AVC") {
            codecText = "H.264"
        } else if upperCodec.contains("AV1") {
            codecText = "AV1"
        } else if upperCodec.contains("VP9") {
            codecText = "VP9"
        } else {
            codecText = rawCodec.split(separator: " ").first.map(String.init)?.uppercased() ?? upperCodec
        }

        let hw = telemetry.hwdec.trimmingCharacters(in: .whitespacesAndNewlines)
        let hwLower = hw.lowercased()
        let decodeText = (hwLower.isEmpty || hwLower == "no") ? "SW" : hw
        return "\(codecText) · \(decodeText)"
    }

    private var isHardwareDecoded: Bool {
        let hw = telemetry.hwdec.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return !hw.isEmpty && hw != "no" && hw != "software"
    }

    private var fpsText: String {
        guard telemetry.fps.isFinite, telemetry.fps > 0 else { return "—" }
        return String(format: "%.2f", telemetry.fps)
    }

    private var cacheText: String {
        guard telemetry.cacheSeconds.isFinite, telemetry.cacheSeconds > 0 else { return "0.0s" }
        return String(format: "%.1fs", telemetry.cacheSeconds)
    }

    private var colorDetailText: String {
        if telemetry.hdrActive && telemetry.edrHeadroom.isFinite && telemetry.edrHeadroom > 1.05 {
            return String(format: "%@ (%.1f×)", telemetry.colorSpaceSummary, telemetry.edrHeadroom)
        }
        return telemetry.colorSpaceSummary
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 9) {
            headerRow

            HStack(spacing: 6) {
                metricTile(
                    label: "FPS",
                    value: fpsText,
                    valueColor: telemetry.fps > 0 ? LumenfinTheme.fgPrimary : LumenfinTheme.fgTertiary,
                    background: LumenfinTheme.surface
                )
                metricTile(
                    label: "DROPS",
                    value: "\(max(telemetry.droppedFrames, 0))",
                    valueColor: dropsColor,
                    background: dropsBackground
                )
                metricTile(
                    label: "BUFFER",
                    value: cacheText,
                    valueColor: telemetry.cacheSeconds >= 2 ? LumenfinTheme.action : LumenfinTheme.fgPrimary,
                    background: LumenfinTheme.surface
                )
            }

            VStack(spacing: 5) {
                kvRow(
                    label: "Decode",
                    value: videoPipelineLabel,
                    valueColor: isHardwareDecoded ? LumenfinTheme.action : LumenfinTheme.fgPrimary
                )

                kvRow(
                    label: "Color",
                    value: colorDetailText,
                    valueColor: telemetry.hdrActive
                        ? LumenfinTheme.accent
                        : (telemetry.isHDRSource ? LumenfinTheme.fgPrimary : LumenfinTheme.fgSecondary)
                )

                if !telemetry.pixelFormat.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    kvRow(
                        label: "Pixel",
                        value: telemetry.pixelFormat,
                        valueColor: LumenfinTheme.fgSecondary
                    )
                }

                if !telemetry.audioCodec.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    kvRow(
                        label: "Audio",
                        value: telemetry.audioCodec.uppercased(),
                        valueColor: LumenfinTheme.fgSecondary
                    )
                }
            }
        }
        .padding(10)
        .frame(width: 230, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(.ultraThinMaterial)
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(LumenfinTheme.overlayPanel)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.5), radius: 14, y: 6)
        )
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private var headerRow: some View {
        HStack(spacing: 6) {
            Text(telemetry.resolutionLabel)
                .font(.system(size: 12, weight: .bold, design: .monospaced))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)

            if let badge = telemetry.qualityBadge, badge == "4K" {
                badgePill(
                    badge,
                    fg: LumenfinTheme.accent,
                    bg: LumenfinTheme.accentSoft,
                    border: LumenfinTheme.accentBorder
                )
            }

            if telemetry.hdrActive {
                badgePill(
                    "EDR",
                    fg: LumenfinTheme.action,
                    bg: LumenfinTheme.actionSoft,
                    border: LumenfinTheme.actionBorder
                )
            } else if telemetry.isHDRSource {
                badgePill(
                    "HDR",
                    fg: LumenfinTheme.accent,
                    bg: LumenfinTheme.accentSoft,
                    border: LumenfinTheme.accentBorder
                )
            }

            Spacer(minLength: 4)

            HStack(spacing: 4) {
                Circle()
                    .fill(healthStatus.color)
                    .frame(width: 6, height: 6)
                Text(healthStatus.label)
                    .font(.system(size: 9, weight: .bold))
                    .foregroundStyle(healthStatus.color)
                    .lineLimit(1)
                    .fixedSize(horizontal: true, vertical: false)
            }
            .fixedSize(horizontal: true, vertical: false)
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(
                Capsule(style: .continuous)
                    .fill(healthStatus.background)
            )
        }
    }

    private func badgePill(_ text: String, fg: Color, bg: Color, border: Color) -> some View {
        Text(text)
            .font(.system(size: 9, weight: .bold))
            .foregroundStyle(fg)
            .fixedSize()
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(
                Capsule(style: .continuous)
                    .fill(bg)
                    .overlay(
                        Capsule(style: .continuous)
                            .strokeBorder(border, lineWidth: 1)
                    )
            )
    }

    private func metricTile(
        label: String,
        value: String,
        valueColor: Color,
        background: Color
    ) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(label)
                .font(.system(size: 9, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgTertiary)
                .lineLimit(1)

            Text(value)
                .font(.system(size: 12, weight: .semibold, design: .monospaced))
                .foregroundStyle(valueColor)
                .lineLimit(1)
                .minimumScaleFactor(0.8)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(background)
                .overlay(
                    RoundedRectangle(cornerRadius: 8, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private func kvRow(label: String, value: String, valueColor: Color) -> some View {
        HStack(spacing: 8) {
            Text(label)
                .font(.system(size: 10, weight: .medium))
                .foregroundStyle(LumenfinTheme.fgTertiary)
                .fixedSize()

            Spacer(minLength: 4)

            Text(value)
                .font(.system(size: 10, weight: .semibold, design: .monospaced))
                .foregroundStyle(valueColor)
                .lineLimit(1)
                .truncationMode(.middle)
        }
    }
}
