import AVKit
import Foundation
import Observation
import SwiftUI
import UIKit

@MainActor
@Observable
public final class UnifiedPlayerController {
    public private(set) var activeEngine: InternalPlayerEngine
    public let ksController = KSPlayerController()

    public init(engine: InternalPlayerEngine = .ksPlayer) {
        self.activeEngine = engine
    }

    // MARK: - Forwarded Observable Playback State

    public var isPlaying: Bool { ksController.isPlaying }
    public var isBuffering: Bool { ksController.isBuffering }
    public var isPausedForCache: Bool { ksController.isPausedForCache }
    public var hasError: Bool { ksController.hasError }
    public var errorMessage: String? { ksController.errorMessage }
    public var didEndPlayback: Bool { ksController.didEndPlayback }
    public var currentTime: Double { ksController.currentTime }
    public var duration: Double { ksController.duration }
    public var bufferedTime: Double { ksController.bufferedTime }
    public var playbackRate: Float { ksController.playbackRate }
    public var isBoostedSpeed: Bool { ksController.isBoostedSpeed }
    public var audioTracks: [PlayerTrack] { ksController.audioTracks }
    public var subtitleTracks: [PlayerTrack] { ksController.subtitleTracks }
    public var selectedAudioTrackId: Int? { ksController.selectedAudioTrackId }
    public var selectedSubtitleTrackId: Int? { ksController.selectedSubtitleTrackId }
    public var subtitleDelay: Double { ksController.subtitleDelay }
    public var subtitleScale: Double { ksController.subtitleScale }
    public var subtitleOffset: Int { ksController.subtitleOffset }
    public var fillMode: VideoFillMode { ksController.fillMode }
    public var audioLeveler: AudioLeveler { ksController.audioLeveler }
    public var hdrMode: HDRMode { ksController.hdrMode }
    public var telemetry: PlayerTelemetry { ksController.telemetry }

    // MARK: - Native KSPlayer Capabilities

    public var isPipSupported: Bool { ksController.isPipSupported }
    public var isPipActive: Bool { ksController.isPipActive }
    public var activeSubtitleLines: [String] { ksController.activeSubtitleLines }
    public var activeSubtitleImage: UIImage? { ksController.activeSubtitleImage }

    // MARK: - Session & Engine Switching

    public func load(
        session: PlaybackSession,
        engine: InternalPlayerEngine,
        hdrMode: HDRMode,
        fillMode: VideoFillMode,
        audioLeveler: AudioLeveler,
        subtitleScale: Double = 1.0,
        subtitleOffset: Int = 95,
        onProgress: @escaping @MainActor (Double, Double, Bool) -> Void
    ) {
        activeEngine = engine
        ksController.load(
            session: session,
            engine: engine,
            hdrMode: hdrMode,
            fillMode: fillMode,
            audioLeveler: audioLeveler,
            subtitleScale: subtitleScale,
            subtitleOffset: subtitleOffset,
            onProgress: onProgress
        )
    }

    public func switchEngine(to newEngine: InternalPlayerEngine) {
        guard newEngine != activeEngine else { return }
        activeEngine = newEngine
        ksController.setEngine(newEngine)
    }

    // MARK: - Playback Controls

    public func togglePlayPause() { ksController.togglePlayPause() }
    public func play() { ksController.play() }
    public func pause() { ksController.pause() }
    public func stop() { ksController.stop() }
    public func seek(to seconds: Double) { ksController.seek(to: seconds) }
    public func seek(by deltaSeconds: Double) { ksController.seek(by: deltaSeconds) }
    public func setRate(_ rate: Float) { ksController.setRate(rate) }
    public func setTemporaryBoostRate(_ active: Bool) { ksController.setTemporaryBoostRate(active) }
    public func selectAudioTrack(id: Int) { ksController.selectAudioTrack(id: id) }
    public func selectSubtitleTrack(id: Int?) { ksController.selectSubtitleTrack(id: id) }

    public func addExternalSubtitle(url: URL, title: String? = nil, lang: String? = nil) {
        ksController.addExternalSubtitle(url: url, title: title, lang: lang)
    }

    public func setSubtitleDelay(_ seconds: Double) { ksController.setSubtitleDelay(seconds) }
    public func setSubtitleScale(_ scale: Double) { ksController.setSubtitleScale(scale) }
    public func setSubtitleOffset(_ offset: Int) { ksController.setSubtitleOffset(offset) }
    public func setFillMode(_ mode: VideoFillMode) { ksController.setFillMode(mode) }
    public func setAudioLeveler(_ leveler: AudioLeveler) { ksController.setAudioLeveler(leveler) }
    public func setHDRMode(_ mode: HDRMode) { ksController.setHDRMode(mode) }
    public func togglePictureInPicture() { ksController.togglePictureInPicture() }
}

// MARK: - Unified Video Surface

public struct PlayerVideoSurface: View {
    private let controller: UnifiedPlayerController

    public init(controller: UnifiedPlayerController) {
        self.controller = controller
    }

    public var body: some View {
        KSPlayerSurfaceView(controller: controller.ksController)
            .allowsHitTesting(false)
    }
}

// MARK: - Native iOS AirPlay Route Picker

public struct AirPlayRoutePickerButton: UIViewRepresentable {
    public init() {}

    public func makeUIView(context: Context) -> AVRoutePickerView {
        let picker = AVRoutePickerView(frame: .zero)
        picker.backgroundColor = .clear
        picker.tintColor = .white
        picker.activeTintColor = UIColor(LumenfinTheme.accent)
        picker.prioritizesVideoDevices = true
        return picker
    }

    public func updateUIView(_ uiView: AVRoutePickerView, context: Context) {
        uiView.tintColor = .white
        uiView.activeTintColor = UIColor(LumenfinTheme.accent)
        uiView.prioritizesVideoDevices = true
    }
}
