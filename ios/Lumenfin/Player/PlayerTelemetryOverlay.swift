import SwiftUI
import UIKit

public struct PlayerTelemetrySnapshot: Equatable, Sendable {
    public var videoBitrateKbps: Double?
    public var audioBitrateKbps: Double?
    public var avSyncMs: Double?
    public var frameTimeMs: Double?
    public var isPaused: Bool
    public var playbackElapsedSeconds: Double
    public var recentDropRatePerSecond: Double

    public init(
        videoBitrateKbps: Double? = nil,
        audioBitrateKbps: Double? = nil,
        avSyncMs: Double? = nil,
        frameTimeMs: Double? = nil,
        isPaused: Bool = false,
        playbackElapsedSeconds: Double = 0,
        recentDropRatePerSecond: Double = 0
    ) {
        self.videoBitrateKbps = videoBitrateKbps
        self.audioBitrateKbps = audioBitrateKbps
        self.avSyncMs = avSyncMs
        self.frameTimeMs = frameTimeMs
        self.isPaused = isPaused
        self.playbackElapsedSeconds = playbackElapsedSeconds
        self.recentDropRatePerSecond = recentDropRatePerSecond
    }
}

public struct PlayerTelemetryOverlay: View {
    private let telemetry: PlayerTelemetry
    private let snapshot: PlayerTelemetrySnapshot
    private let engineTitle: String
    private let streamLabel: String?
    private let allowCopyButton: Bool

    @State private var copiedReport = false
    @State private var resetCopyTask: Task<Void, Never>?

    public init(
        telemetry: PlayerTelemetry,
        snapshot: PlayerTelemetrySnapshot = PlayerTelemetrySnapshot(),
        engineTitle: String = "KSPlayer",
        streamLabel: String? = nil,
        allowCopyButton: Bool = true
    ) {
        self.telemetry = telemetry
        self.snapshot = snapshot
        self.engineTitle = engineTitle
        self.streamLabel = streamLabel
        self.allowCopyButton = allowCopyButton
    }

    private enum HealthStatus {
        case paused
        case measuring
        case smooth
        case dropping
        case stuttering

        var label: String {
            switch self {
            case .paused: return "PAUSED"
            case .measuring: return "MEASURING"
            case .smooth: return "SMOOTH"
            case .dropping: return "DROPPING"
            case .stuttering: return "STUTTERING"
            }
        }

        var color: Color {
            switch self {
            case .paused: return LumenfinTheme.fgSecondary
            case .measuring: return LumenfinTheme.accent
            case .smooth: return LumenfinTheme.action
            case .dropping: return LumenfinTheme.warning
            case .stuttering: return LumenfinTheme.danger
            }
        }

        var background: Color {
            switch self {
            case .paused: return LumenfinTheme.surfaceStrong
            case .measuring: return LumenfinTheme.accentSoft
            case .smooth: return LumenfinTheme.actionSoft
            case .dropping: return LumenfinTheme.warning.opacity(0.16)
            case .stuttering: return LumenfinTheme.dangerSoft
            }
        }
    }

    private var healthStatus: HealthStatus {
        if snapshot.isPaused {
            return .paused
        }
        if snapshot.playbackElapsedSeconds < 2.0 {
            return .measuring
        }
        if snapshot.recentDropRatePerSecond >= 2.0 {
            return .stuttering
        }
        if snapshot.recentDropRatePerSecond >= 0.2 {
            return .dropping
        }
        return .smooth
    }

    private var dropsColor: Color {
        if snapshot.recentDropRatePerSecond >= 2.0 {
            return LumenfinTheme.danger
        }
        if snapshot.recentDropRatePerSecond >= 0.2 || telemetry.droppedFrames > 0 {
            return LumenfinTheme.warning
        }
        return LumenfinTheme.action
    }

    private var dropsBackground: Color {
        if snapshot.recentDropRatePerSecond >= 2.0 {
            return LumenfinTheme.dangerSoft
        }
        if snapshot.recentDropRatePerSecond >= 0.2 {
            return LumenfinTheme.warning.opacity(0.16)
        }
        return LumenfinTheme.surface
    }

    private var bitrateSummaryText: String? {
        var parts: [String] = []
        if let v = snapshot.videoBitrateKbps, v.isFinite, v > 0 {
            parts.append("V \(formatBitrate(v))")
        }
        if let a = snapshot.audioBitrateKbps, a.isFinite, a > 0 {
            parts.append("A \(formatBitrate(a))")
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private var timingSummaryText: String? {
        var parts: [String] = []
        if let frameTime = snapshot.frameTimeMs, frameTime.isFinite, frameTime > 0 {
            parts.append(String(format: "%.1fms", frameTime))
        }
        if let avSync = snapshot.avSyncMs, avSync.isFinite {
            parts.append(String(format: "A/V %+.1fms", avSync))
        }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private func formatBitrate(_ kbps: Double) -> String {
        if kbps >= 1000 {
            return String(format: "%.1f Mbps", kbps / 1000.0)
        }
        return String(format: "%.0f kbps", kbps)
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

                if let bitrateSummaryText {
                    kvRow(
                        label: "Bitrate",
                        value: bitrateSummaryText,
                        valueColor: LumenfinTheme.fgSecondary
                    )
                }

                if let timingSummaryText {
                    kvRow(
                        label: "Timing",
                        value: timingSummaryText,
                        valueColor: LumenfinTheme.fgSecondary
                    )
                }
            }

            if allowCopyButton {
                Button {
                    copyDebugReport()
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: copiedReport ? "checkmark.circle.fill" : "doc.on.doc")
                            .font(.system(size: 10, weight: .semibold))
                        Text(copiedReport ? "Copied" : "Copy Debug Report")
                            .font(.system(size: 10, weight: .semibold))
                            .lineLimit(1)
                    }
                    .foregroundStyle(copiedReport ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 5.5)
                    .background(
                        RoundedRectangle(cornerRadius: 7, style: .continuous)
                            .fill(copiedReport ? LumenfinTheme.actionSoft : LumenfinTheme.surface)
                            .overlay(
                                RoundedRectangle(cornerRadius: 7, style: .continuous)
                                    .strokeBorder(
                                        copiedReport ? LumenfinTheme.actionBorder : LumenfinTheme.borderSubtle,
                                        lineWidth: 1
                                    )
                            )
                    )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(10)
        .frame(width: 244, alignment: .leading)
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
        .allowsHitTesting(allowCopyButton)
        .onDisappear {
            resetCopyTask?.cancel()
            resetCopyTask = nil
        }
    }

    private func copyDebugReport() {
        var lines: [String] = [
            "Lumenfin iOS Player Debug Report",
            "Engine: \(engineTitle)",
            "Health: \(healthStatus.label)",
            "Resolution: \(telemetry.resolutionLabel)",
            "Decode: \(videoPipelineLabel)",
            "Color: \(colorDetailText)",
            "FPS: \(fpsText)",
            "Dropped Frames: \(max(telemetry.droppedFrames, 0)) (\(String(format: "%.2f", snapshot.recentDropRatePerSecond))/s)",
            "Buffer: \(cacheText)"
        ]
        if !telemetry.pixelFormat.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            lines.append("Pixel Format: \(telemetry.pixelFormat)")
        }
        if !telemetry.audioCodec.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            lines.append("Audio Codec: \(telemetry.audioCodec.uppercased())")
        }
        if let v = snapshot.videoBitrateKbps, v.isFinite, v > 0 {
            lines.append("Video Bitrate: \(formatBitrate(v))")
        }
        if let a = snapshot.audioBitrateKbps, a.isFinite, a > 0 {
            lines.append("Audio Bitrate: \(formatBitrate(a))")
        }
        if let frameTime = snapshot.frameTimeMs, frameTime.isFinite, frameTime > 0 {
            lines.append(String(format: "Frame Time: %.2f ms", frameTime))
        }
        if let avSync = snapshot.avSyncMs, avSync.isFinite {
            lines.append(String(format: "A/V Sync: %+.2f ms", avSync))
        }
        if let streamLabel, !streamLabel.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            lines.append("Stream: \(streamLabel)")
        }

        UIPasteboard.general.string = lines.joined(separator: "\n")
        withAnimation(.easeInOut(duration: 0.16)) {
            copiedReport = true
        }
        resetCopyTask?.cancel()
        resetCopyTask = Task { @MainActor in
            try? await Task.sleep(for: .seconds(2))
            guard !Task.isCancelled else { return }
            withAnimation(.easeInOut(duration: 0.16)) {
                copiedReport = false
            }
        }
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
