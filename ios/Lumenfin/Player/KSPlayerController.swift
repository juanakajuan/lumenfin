import AVFoundation
import AVKit
import CoreMedia
import CoreVideo
import Foundation
@preconcurrency import KSPlayer
import MediaPlayer
import Observation
import os
import SwiftUI
import UIKit

@MainActor
@Observable
public final class KSPlayerController {
    public private(set) var isPlaying: Bool = false
    public private(set) var isBuffering: Bool = true
    public private(set) var isPausedForCache: Bool = false
    public private(set) var hasError: Bool = false
    public private(set) var errorMessage: String?
    public private(set) var didEndPlayback: Bool = false
    public private(set) var currentTime: Double = 0
    public private(set) var duration: Double = 0
    public private(set) var bufferedTime: Double = 0
    public private(set) var playbackRate: Float = 1.0
    public private(set) var isBoostedSpeed: Bool = false
    public private(set) var audioTracks: [PlayerTrack] = []
    public private(set) var subtitleTracks: [PlayerTrack] = []
    public private(set) var chapters: [MediaChapter] = []
    public private(set) var selectedAudioTrackId: Int? = nil
    public private(set) var selectedSubtitleTrackId: Int? = nil
    public private(set) var subtitleDelay: Double = 0
    public private(set) var subtitleScale: Double = 1.0
    public private(set) var subtitleOffset: Int = 95
    public private(set) var fillMode: VideoFillMode = .fit
    public private(set) var audioChannels: AudioChannels = .auto
    public private(set) var assStyling: Bool = true
    public private(set) var backgroundPlayEnabled: Bool = true
    public private(set) var hdrMode: HDRMode = .auto
    public private(set) var telemetry: PlayerTelemetry = PlayerTelemetry()
    public private(set) var telemetrySnapshot: PlayerTelemetrySnapshot = PlayerTelemetrySnapshot()
    public private(set) var isPipSupported: Bool = false
    public private(set) var isPipActive: Bool = false
    public private(set) var isPipStopping: Bool = false
    public private(set) var activeSubtitleLines: [String] = []
    public private(set) var activeSubtitleCues: [SubtitleCueLine] = []
    public private(set) var activeSubtitleImage: UIImage? = nil

    @ObservationIgnored private weak var hostView: UIView?
    @ObservationIgnored private var playerLayer: KSPlayerLayer?
    @ObservationIgnored private var currentOptions: PacedPlayerOptions?
    @ObservationIgnored private var delegateProxy: KSPlayerDelegateProxy?
    @ObservationIgnored private var pipController: AVPictureInPictureController?
    @ObservationIgnored private var pipDelegateProxy: KSPictureInPictureDelegateProxy?
    @ObservationIgnored private var pipPossibleObservation: NSKeyValueObservation?
    @ObservationIgnored private var pipActiveObservation: NSKeyValueObservation?
    @ObservationIgnored private weak var pipDisplayLayer: AVSampleBufferDisplayLayer?
    @ObservationIgnored private var isPipStarting: Bool = false
    @ObservationIgnored private var didStartPipManually: Bool = false
    @ObservationIgnored private var didRequestPipRestoreUI: Bool = false
    @ObservationIgnored private var didTriggerPipStopFromApp: Bool = false
    @ObservationIgnored private var shouldStopPipWhenStarted: Bool = false
    @ObservationIgnored private var appDidEnterBackground: Bool = false
    @ObservationIgnored private var didActivateAudioSession: Bool = false
    @ObservationIgnored private var backgroundTransitionTask: Task<Void, Never>?
    @ObservationIgnored private var isAudioOnlyBackground: Bool = false
    @ObservationIgnored private var suspendedVideoTracks: [any MediaPlayerTrack] = []
    @ObservationIgnored private var subtitleModel: SubtitleModel = SubtitleModel()

    @ObservationIgnored private var activeSession: PlaybackSession?
    @ObservationIgnored private var onProgressCallback: (@MainActor (Double, Double, Bool) -> Void)?
    @ObservationIgnored private var sessionGeneration: UInt64 = 0

    @ObservationIgnored private var isReadyToPlay: Bool = false
    @ObservationIgnored private var userPaused: Bool = false
    @ObservationIgnored private var baseRate: Float = 1.0
    @ObservationIgnored private var didReportCompletion: Bool = false
    @ObservationIgnored private var userClearedSubtitles: Bool = false
    @ObservationIgnored private var lastProgressReportDate: Date = .distantPast
    @ObservationIgnored private var lastTelemetrySyncDate: Date = .distantPast

    @ObservationIgnored private var audioTrackMap: [Int: any MediaPlayerTrack] = [:]
    @ObservationIgnored private var subtitleInfoById: [Int: any SubtitleInfo] = [:]
    @ObservationIgnored private var subtitleIdByKey: [String: Int] = [:]
    @ObservationIgnored private var subtitleMetadataById: [Int: SubtitleTrackMetadata] = [:]
    @ObservationIgnored private var nextSubtitleTrackId: Int = 1

    @ObservationIgnored private var delayedSubtitleRefreshTask: Task<Void, Never>?
    @ObservationIgnored private var externalSubtitlePollTask: Task<Void, Never>?
    @ObservationIgnored private var pendingPreferredAudioTrackId: Int?
    @ObservationIgnored private var preferredAudioLanguages: [String] = []
    @ObservationIgnored private var preferredSubtitleLanguages: [String] = []
    @ObservationIgnored private var initialPlaybackRate: Float = 1.0
    @ObservationIgnored private var didAutoSelectAudio: Bool = false
    @ObservationIgnored private var playbackStartDate: Date?
    @ObservationIgnored private var dropHistory: [(date: Date, drops: Int)] = []
    @ObservationIgnored private var routeObserverToken = KSSystemHooksToken()
    @ObservationIgnored public var isLiveTelemetryEnabled: Bool = false {
        didSet {
            if isLiveTelemetryEnabled && !oldValue, let layer = playerLayer {
                lastTelemetrySyncDate = .distantPast
                refreshTelemetry(from: layer)
            }
        }
    }
    @ObservationIgnored private var isAudioSessionActive: Bool = false

    @ObservationIgnored private static var didConfigureGlobalDefaults: Bool = false
    private static let audioSessionQueue = DispatchQueue(label: "com.juanix.lumenfin.audio-session", qos: .userInitiated)
    @ObservationIgnored private static let pipLogger = Logger(subsystem: "com.juanix.lumenfin", category: "PictureInPicture")

    private static let progressReportIntervalSeconds: TimeInterval = 8.0
    private static let telemetrySyncIntervalSeconds: TimeInterval = 0.5
    private static let boostRate: Float = 2.0

    public init() {}

    public func configurePreferences(
        audioChannels: AudioChannels,
        playbackRate: Float,
        preferredAudioLanguages: [String],
        preferredSubtitleLanguages: [String],
        assStyling: Bool,
        backgroundPlayEnabled: Bool = true
    ) {
        self.audioChannels = audioChannels
        self.initialPlaybackRate = Self.clampRate(playbackRate)
        self.preferredAudioLanguages = Self.normalizedLanguagePreferences(preferredAudioLanguages)
        self.preferredSubtitleLanguages = Self.normalizedLanguagePreferences(preferredSubtitleLanguages)
        self.assStyling = assStyling
        setBackgroundPlayEnabled(backgroundPlayEnabled)
    }

    public func setBackgroundPlayEnabled(_ enabled: Bool) {
        backgroundPlayEnabled = enabled
        pipDelegateProxy?.updateBackgroundPlayEnabled(enabled)
    }

    public func setAssStyling(_ enabled: Bool) {
        guard assStyling != enabled else { return }
        assStyling = enabled
        evaluateSubtitles(at: currentTime, forceRefresh: true)
    }

    public func setAudioChannels(_ channels: AudioChannels) {
        guard audioChannels != channels else { return }
        audioChannels = channels
        reloadCurrentSessionPreservingPosition()
    }

    public func attachHostView(_ view: UIView) {
        if hostView === view, playerLayer?.player.view?.superview === view { return }
        view.backgroundColor = .black
        view.isOpaque = true
        view.clipsToBounds = true
        view.isUserInteractionEnabled = false

        hostView = view

        if let layer = playerLayer {
            mountPlayerView(from: layer, into: view)
        }
    }

    public func load(
        session: PlaybackSession,
        hdrMode: HDRMode,
        fillMode: VideoFillMode,
        subtitleScale: Double = 1.0,
        subtitleOffset: Int = 95,
        onProgress: @escaping @MainActor (Double, Double, Bool) -> Void
    ) {
        if activeSession != nil, !didEndPlayback, duration > 1, currentTime > 0 {
            reportProgressNow(completed: false)
        }

        teardownActiveLayer(clearHostSubviews: true)
        cancelSubtitleTasks()

        self.hdrMode = hdrMode
        self.fillMode = fillMode
        self.subtitleScale = Self.clampSubtitleScale(subtitleScale)
        self.subtitleOffset = Self.clampSubtitleOffset(subtitleOffset)

        resetSessionState(keepBuffering: true)
        activeSession = session
        onProgressCallback = onProgress

        startLayer(
            for: session,
            startPlayTime: session.resumeSeconds > 1 ? session.resumeSeconds : 0,
            autoPlay: true,
            preserveSubtitleRegistry: false
        )
    }

    public func togglePlayPause() {
        if isPlaying {
            pause()
        } else {
            play()
        }
    }

    public func play() {
        guard let layer = playerLayer, activeSession != nil, !hasError else { return }
        configureAudioSession()
        userPaused = false

        if didEndPlayback {
            didEndPlayback = false
            didReportCompletion = false
            currentTime = 0
        }

        layer.player.playbackRate = isBoostedSpeed ? Self.boostRate : playbackRate
        layer.play()
        isPlaying = isReadyToPlay || layer.state.isPlaying
        isBuffering = !isReadyToPlay || layer.state == .buffering
        isPausedForCache = layer.state == .buffering && isReadyToPlay
        telemetrySnapshot.isPaused = false
        UIApplication.shared.isIdleTimerDisabled = true
        syncPictureInPictureState(forceTimebase: true)
        updateNowPlayingMetadata()
    }

    public func pause() {
        guard let layer = playerLayer, activeSession != nil else { return }
        userPaused = true
        layer.pause()
        isPlaying = false
        isBuffering = false
        isPausedForCache = false
        telemetrySnapshot.isPaused = true
        UIApplication.shared.isIdleTimerDisabled = false
        syncPictureInPictureState(forceTimebase: true)
        updateNowPlayingMetadata()

        if !didEndPlayback {
            reportProgressNow(completed: false)
        }
    }

    public func stop() {
        if activeSession != nil, !didEndPlayback, duration > 1, currentTime > 0 {
            reportProgressNow(completed: false)
        }

        sessionGeneration &+= 1
        cancelSubtitleTasks()
        teardownActiveLayer(clearHostSubviews: true)
        teardownSystemObservers()

        activeSession = nil
        onProgressCallback = nil
        resetSessionState(keepBuffering: false)

        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        didActivateAudioSession = false
        deactivateAudioSessionAsync()
        UIApplication.shared.isIdleTimerDisabled = false
    }

    public func seek(to seconds: Double) {
        seek(to: seconds, completion: nil)
    }

    private func seek(to seconds: Double, completion: (@MainActor () -> Void)?) {
        guard seconds.isFinite, let layer = playerLayer, activeSession != nil else {
            completion?()
            return
        }
        let clamped = duration > 0 ? min(max(seconds, 0), duration) : max(seconds, 0)
        currentTime = clamped
        didEndPlayback = false
        didReportCompletion = false
        evaluateSubtitles(at: clamped, forceRefresh: true)
        syncPictureInPictureState(forceTimebase: true)

        let shouldAutoPlay = !userPaused
        let generation = sessionGeneration
        if isReadyToPlay {
            isBuffering = true
        }

        layer.seek(time: clamped, autoPlay: shouldAutoPlay) { [weak self] _ in
            Task { @MainActor [weak self] in
                guard let self else {
                    completion?()
                    return
                }
                guard self.sessionGeneration == generation else {
                    completion?()
                    return
                }
                if let activeLayer = self.playerLayer {
                    self.isBuffering = activeLayer.state == .buffering || activeLayer.state == .preparing
                    self.isPausedForCache = activeLayer.state == .buffering && self.isReadyToPlay
                }
                self.evaluateSubtitles(at: self.currentTime, forceRefresh: true)
                self.syncPictureInPictureState(forceTimebase: true)
                self.updateNowPlayingMetadata()
                completion?()
            }
        }

        if duration > 1 {
            reportProgressNow(completed: false)
        }
    }

    public func seek(by deltaSeconds: Double) {
        guard deltaSeconds.isFinite else { return }
        seek(to: currentTime + deltaSeconds)
    }

    public func setRate(_ rate: Float) {
        let clamped = Self.clampRate(rate)
        initialPlaybackRate = clamped
        baseRate = clamped
        isBoostedSpeed = false
        playbackRate = clamped
        playerLayer?.player.playbackRate = clamped
        syncPictureInPictureState(forceTimebase: true)
        updateNowPlayingMetadata()
    }

    public func setPlaybackRate(_ rate: Float) {
        setRate(rate)
    }

    public func setTemporaryBoostRate(_ active: Bool) {
        if active {
            guard !isBoostedSpeed else { return }
            baseRate = playbackRate
            isBoostedSpeed = true
            playbackRate = Self.boostRate
        } else {
            guard isBoostedSpeed else { return }
            isBoostedSpeed = false
            playbackRate = baseRate
        }
        playerLayer?.player.playbackRate = playbackRate
        syncPictureInPictureState(forceTimebase: true)
        updateNowPlayingMetadata()
    }

    public func selectAudioTrack(id: Int) {
        guard let layer = playerLayer else { return }
        let targetTrack = audioTrackMap[id] ?? layer.player.tracks(mediaType: .audio).first { Int($0.trackID) == id }
        guard let targetTrack else { return }

        Self.selectTrack(targetTrack, on: layer.player)
        selectedAudioTrackId = id
        audioTracks = Self.markSelected(audioTracks, id: id)
        refreshTelemetry(from: layer)
    }

    public func selectSubtitleTrack(id: Int?) {
        externalSubtitlePollTask?.cancel()
        externalSubtitlePollTask = nil

        guard let id else {
            userClearedSubtitles = true
            subtitleModel.selectedSubtitleInfo = nil
            selectedSubtitleTrackId = nil
            subtitleTracks = Self.markSelected(subtitleTracks, id: nil)
            activeSubtitleLines = []
            activeSubtitleCues = []
            activeSubtitleImage = nil
            return
        }

        guard let info = subtitleInfoById[id] else { return }
        userClearedSubtitles = false
        selectedSubtitleTrackId = id
        subtitleTracks = Self.markSelected(subtitleTracks, id: id)

        if let ffTrack = info as? FFmpegAssetTrack, let layer = playerLayer {
            Self.selectTrack(ffTrack, on: layer.player)
        }

        subtitleModel.selectedSubtitleInfo = info
        evaluateSubtitles(at: currentTime, forceRefresh: true)

        if let urlInfo = info as? URLSubtitleInfo, urlInfo.parts.isEmpty {
            scheduleExternalSubtitleRefresh(trackId: id)
        }
    }

    public func addExternalSubtitle(url: URL, title: String?, language: String?) {
        let cleanTitle = title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let cleanLang = language?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let formattedLang = PlayerTrack.formatLanguage(cleanLang)
        let displayTitle: String
        if !cleanTitle.isEmpty {
            displayTitle = cleanTitle
        } else if !formattedLang.isEmpty {
            displayTitle = formattedLang
        } else {
            displayTitle = url.lastPathComponent.isEmpty ? "Subtitle" : url.lastPathComponent
        }

        let key = url.absoluteString
        let assignedId: Int
        if let existingId = subtitleIdByKey[key] {
            assignedId = existingId
            subtitleMetadataById[existingId] = SubtitleTrackMetadata(
                title: displayTitle,
                language: cleanLang,
                codec: Self.subtitleFormatName(for: url),
                isExternal: true
            )
        } else {
            let info = URLSubtitleInfo(
                subtitleID: key,
                name: displayTitle,
                url: url,
                userAgent: currentOptions?.userAgent
            )
            info.delay = 0
            subtitleModel.addSubtitle(info: info)

            assignedId = registerSubtitleInfo(
                info,
                metadata: SubtitleTrackMetadata(
                    title: displayTitle,
                    language: cleanLang,
                    codec: Self.subtitleFormatName(for: url),
                    isExternal: true
                )
            )
        }

        rebuildSubtitleTracksList()
        selectSubtitleTrack(id: assignedId)
    }

    public func addExternalSubtitle(url: URL, title: String?, lang: String?) {
        addExternalSubtitle(url: url, title: title, language: lang)
    }

    public func setSubtitleDelay(_ seconds: Double) {
        guard seconds.isFinite else { return }
        let clamped = min(max(seconds, -60.0), 60.0)
        subtitleDelay = clamped
        subtitleModel.subtitleDelay = clamped
        evaluateSubtitles(at: currentTime, forceRefresh: true)
    }

    public func setSubtitleScale(_ scale: Double) {
        subtitleScale = Self.clampSubtitleScale(scale)
    }

    public func setSubtitleOffset(_ offset: Int) {
        subtitleOffset = Self.clampSubtitleOffset(offset)
    }

    public func setFillMode(_ mode: VideoFillMode) {
        fillMode = mode
        if let layer = playerLayer {
            applyContentMode(on: layer)
        }
    }

    public func setHDRMode(_ mode: HDRMode) {
        let previous = hdrMode
        hdrMode = mode

        let targetRange: DynamicRange? = (mode == .toneMapSDR) ? .sdr : nil
        currentOptions?.destinationDynamicRange = targetRange

        let previousRange: DynamicRange? = (previous == .toneMapSDR) ? .sdr : nil
        if let layer = playerLayer {
            refreshTelemetry(from: layer)
            if previousRange != targetRange, isReadyToPlay, activeSession != nil {
                reloadCurrentSessionPreservingPosition()
            }
        }
    }

    public func startPictureInPicture() {
        guard AVPictureInPictureController.isPictureInPictureSupported(),
              let pip = pipController,
              pip.isPictureInPicturePossible,
              !pip.isPictureInPictureActive,
              !isPipStarting else {
            return
        }
        configureAudioSession()
        syncPictureInPictureState(forceTimebase: true)
        didStartPipManually = true
        didRequestPipRestoreUI = false
        didTriggerPipStopFromApp = false
        shouldStopPipWhenStarted = false
        isPipStarting = true
        isPipStopping = false
        Self.pipLogger.info("Starting Picture in Picture manually")
        pip.startPictureInPicture()
    }

    public func stopPictureInPicture() {
        guard let pip = pipController else { return }
        if isPipStarting && !pip.isPictureInPictureActive {
            shouldStopPipWhenStarted = true
            didTriggerPipStopFromApp = true
            Self.pipLogger.info("Deferring PiP stop until PiP finishes starting")
            return
        }
        guard (pip.isPictureInPictureActive || isPipActive), !isPipStopping else { return }
        didTriggerPipStopFromApp = true
        isPipStopping = true
        Self.pipLogger.info("Stopping Picture in Picture from app")
        pip.stopPictureInPicture()
    }

    public func togglePictureInPicture() {
        if isPipActive || isPipStarting || pipController?.isPictureInPictureActive == true {
            stopPictureInPicture()
        } else {
            startPictureInPicture()
        }
    }

    private static func configureGlobalDefaultsIfNeeded() {
        guard !didConfigureGlobalDefaults else { return }
        didConfigureGlobalDefaults = true
        #if DEBUG
        KSOptions.logLevel = .error
        #else
        KSOptions.logLevel = .panic
        #endif
        KSOptions.preferredFrame = false
        KSOptions.videoPlayerType = PacedVideoOutput.self
        KSOptions.firstPlayerType = KSMEPlayer.self
        KSOptions.secondPlayerType = nil
        KSOptions.audioPlayerType = AudioRendererPlayer.self
        KSOptions.hardwareDecode = true
        KSOptions.isAutoPlay = true
        KSOptions.isAccurateSeek = true
        KSOptions.canBackgroundPlay = true
        KSOptions.isPipPopViewController = false
        KSOptions.canStartPictureInPictureAutomaticallyFromInline = false
    }

    private func configureAudioSession() {
        guard !isAudioSessionActive else { return }
        isAudioSessionActive = true
        didActivateAudioSession = true
        Self.audioSessionQueue.async {
            let audioSession = AVAudioSession.sharedInstance()
            do {
                try audioSession.setCategory(.playback, mode: .moviePlayback, policy: .longFormVideo)
            } catch {
                try? audioSession.setCategory(.playback, mode: .moviePlayback, options: [])
            }
            try? audioSession.setActive(true)
        }
    }

    private func deactivateAudioSessionAsync() {
        guard isAudioSessionActive else { return }
        isAudioSessionActive = false
        Self.audioSessionQueue.async {
            try? AVAudioSession.sharedInstance().setActive(false, options: [.notifyOthersOnDeactivation])
        }
    }

    private func makeOptions(for session: PlaybackSession, startPlayTime: TimeInterval) -> PacedPlayerOptions {
        let options = PacedPlayerOptions()
        options.startPlayTime = startPlayTime > 1 ? startPlayTime : 0
        options.hardwareDecode = true
        options.registerRemoteControll = true
        options.canStartPictureInPictureAutomaticallyFromInline = false
        options.isAccurateSeek = true
        options.isSecondOpen = true
        options.preferredForwardBufferDuration = 1.5
        options.maxBufferDuration = 15.0
        options.autoSelectEmbedSubtitle = true
        options.startPlayRate = isBoostedSpeed ? Self.boostRate : playbackRate
        options.destinationDynamicRange = (hdrMode == .toneMapSDR) ? .sdr : nil

        let sanitizedHeaders = Self.sanitizeHeaders(session.stream.headers)
        if !sanitizedHeaders.isEmpty {
            options.appendHeader(sanitizedHeaders)
            if let uaKey = sanitizedHeaders.keys.first(where: { $0.caseInsensitiveCompare("User-Agent") == .orderedSame }),
               let uaValue = sanitizedHeaders[uaKey],
               !uaValue.isEmpty {
                options.userAgent = uaValue
            }
        }

        if let channelFilter = Self.ffmpegChannelFilter(for: audioChannels) {
            options.audioFilters = [channelFilter]
        }

        return options
    }

    private func startLayer(
        for session: PlaybackSession,
        startPlayTime: TimeInterval,
        autoPlay: Bool,
        preserveSubtitleRegistry: Bool
    ) {
        Self.configureGlobalDefaultsIfNeeded()
        configureAudioSession()
        installSystemObservers()

        sessionGeneration &+= 1
        let generation = sessionGeneration

        let options = makeOptions(for: session, startPlayTime: startPlayTime)
        currentOptions = options

        if !preserveSubtitleRegistry {
            resetSubtitleRegistry()
            registerStreamExternalSubtitles(session.stream.subtitles, userAgent: options.userAgent)
            rebuildSubtitleTracksList()
        }

        let proxy = KSPlayerDelegateProxy(owner: self, generation: generation)
        delegateProxy = proxy

        let layer = KSPlayerLayer(
            url: session.stream.url,
            isAutoPlay: autoPlay,
            options: options,
            delegate: proxy
        )
        options.layer = layer
        playerLayer = layer
        currentTime = options.startPlayTime
        userPaused = !autoPlay
        isReadyToPlay = false
        isBuffering = autoPlay
        isPausedForCache = false
        hasError = false
        errorMessage = nil

        detachInternalKSPlayerPiP(from: layer)
        applyContentMode(on: layer)

        if let host = hostView {
            mountPlayerView(from: layer, into: host)
        }
        setupPictureInPicture(for: layer, generation: generation)
        if !autoPlay {
            layer.prepareToPlay()
        }

        updateNowPlayingMetadata()
    }

    private func reloadCurrentSessionPreservingPosition() {
        guard let session = activeSession else { return }
        let resumeTime = max(currentTime, 0)
        let shouldAutoPlay = !userPaused && !didEndPlayback
        let preservedSubtitleId = selectedSubtitleTrackId
        let preservedAudioId = selectedAudioTrackId

        teardownActiveLayer(clearHostSubviews: true)
        cancelSubtitleTasks()
        pruneEmbeddedSubtitlesForReload()
        pendingPreferredAudioTrackId = preservedAudioId

        startLayer(
            for: session,
            startPlayTime: resumeTime,
            autoPlay: shouldAutoPlay,
            preserveSubtitleRegistry: true
        )

        if let preservedAudioId {
            selectedAudioTrackId = preservedAudioId
        }
        if let preservedSubtitleId {
            selectedSubtitleTrackId = preservedSubtitleId
        }
    }

    private func pruneEmbeddedSubtitlesForReload() {
        subtitleModel = SubtitleModel()
        subtitleModel.subtitleDelay = subtitleDelay

        for (id, info) in subtitleInfoById {
            if info is URLSubtitleInfo {
                subtitleModel.addSubtitle(info: info)
            } else {
                subtitleInfoById.removeValue(forKey: id)
            }
        }
    }

    private func teardownActiveLayer(clearHostSubviews: Bool) {
        teardownPictureInPicture()
        isAudioOnlyBackground = false
        suspendedVideoTracks.removeAll()
        currentOptions?.setAudioOnlyBackground(false)

        subtitleModel.selectedSubtitleInfo = nil
        if let layer = playerLayer {
            layer.delegate = nil
            if let videoOutput = layer.player.view as? PacedVideoOutput {
                videoOutput.onDisplayLayerChanged = nil
            }
            if let pacedView = layer.player.view as? PacedVideoOutput {
                pacedView.pause()
            }
            layer.pause()
            layer.stop()
            layer.player.view?.removeFromSuperview()
        }

        playerLayer = nil
        delegateProxy = nil
        currentOptions = nil
        audioTrackMap.removeAll()
        isPipSupported = false
        isPipActive = false

        if clearHostSubviews, let host = hostView {
            for subview in host.subviews {
                subview.removeFromSuperview()
            }
        }
    }

    private func mountPlayerView(from layer: KSPlayerLayer, into host: UIView) {
        guard let playerView = layer.player.view else { return }

        for subview in host.subviews where subview !== playerView {
            subview.removeFromSuperview()
        }

        if playerView.superview !== host {
            playerView.removeFromSuperview()
            playerView.translatesAutoresizingMaskIntoConstraints = false
            host.addSubview(playerView)
            NSLayoutConstraint.activate([
                playerView.topAnchor.constraint(equalTo: host.topAnchor),
                playerView.bottomAnchor.constraint(equalTo: host.bottomAnchor),
                playerView.leadingAnchor.constraint(equalTo: host.leadingAnchor),
                playerView.trailingAnchor.constraint(equalTo: host.trailingAnchor)
            ])
        }

        Self.disableUserInteractionRecursively(on: playerView)
        applyContentMode(on: layer)
    }

    private func applyContentMode(on layer: KSPlayerLayer) {
        layer.player.contentMode = (fillMode == .fill) ? .scaleAspectFill : .scaleAspectFit
    }

    private func detachInternalKSPlayerPiP(from layer: KSPlayerLayer) {
        if let ksPip = layer.player.pipController {
            ksPip.delegate = nil
            ksPip.canStartPictureInPictureAutomaticallyFromInline = false
            ksPip.contentSource = nil
        }
    }

    private func setupPictureInPicture(for layer: KSPlayerLayer, generation: UInt64) {
        guard AVPictureInPictureController.isPictureInPictureSupported(),
              let videoOutput = layer.player.view as? PacedVideoOutput else {
            teardownPictureInPicture()
            return
        }

        videoOutput.onDisplayLayerChanged = { [weak self] newDisplayLayer in
            guard let self, self.sessionGeneration == generation else { return }
            self.bindPictureInPicture(to: newDisplayLayer, generation: generation)
        }

        bindPictureInPicture(to: videoOutput.displayLayer, generation: generation)
    }

    private func bindPictureInPicture(to displayLayer: AVSampleBufferDisplayLayer, generation: UInt64) {
        guard AVPictureInPictureController.isPictureInPictureSupported() else {
            teardownPictureInPicture()
            return
        }
        if pipDisplayLayer === displayLayer, pipController != nil {
            syncPictureInPictureState(forceTimebase: true)
            return
        }

        teardownPictureInPicture()

        let proxy = KSPictureInPictureDelegateProxy(owner: self, generation: generation)
        let contentSource = AVPictureInPictureController.ContentSource(
            sampleBufferDisplayLayer: displayLayer,
            playbackDelegate: proxy
        )
        let controller = AVPictureInPictureController(contentSource: contentSource)
        controller.delegate = proxy
        controller.canStartPictureInPictureAutomaticallyFromInline = shouldAutoStartPictureInPicture()

        pipDisplayLayer = displayLayer
        pipDelegateProxy = proxy
        pipController = controller

        pipPossibleObservation = controller.observe(\.isPictureInPicturePossible, options: [.initial, .new]) { [weak self] pip, _ in
            let possible = pip.isPictureInPicturePossible
            let pipID = ObjectIdentifier(pip)
            Task { @MainActor [weak self] in
                guard let self,
                      self.sessionGeneration == generation,
                      self.pipController.map(ObjectIdentifier.init) == pipID else { return }
                self.isPipSupported = possible || self.isPipActive
            }
        }

        pipActiveObservation = controller.observe(\.isPictureInPictureActive, options: [.initial, .new]) { [weak self] pip, _ in
            let active = pip.isPictureInPictureActive
            let possible = pip.isPictureInPicturePossible
            let pipID = ObjectIdentifier(pip)
            Task { @MainActor [weak self] in
                guard let self,
                      self.sessionGeneration == generation,
                      self.pipController.map(ObjectIdentifier.init) == pipID else { return }
                if active {
                    self.isPipActive = true
                    self.isPipSupported = true
                } else if !self.isPipStarting {
                    self.isPipActive = false
                    self.isPipSupported = possible
                }
            }
        }

        isPipSupported = controller.isPictureInPicturePossible
        isPipActive = controller.isPictureInPictureActive
        syncPictureInPictureState(forceTimebase: true)
    }

    private func teardownPictureInPicture() {
        backgroundTransitionTask?.cancel()
        backgroundTransitionTask = nil

        pipPossibleObservation?.invalidate()
        pipPossibleObservation = nil
        pipActiveObservation?.invalidate()
        pipActiveObservation = nil

        if let pip = pipController {
            if pip.isPictureInPictureActive {
                didTriggerPipStopFromApp = true
                pip.stopPictureInPicture()
            }
            pip.canStartPictureInPictureAutomaticallyFromInline = false
            pip.delegate = nil
            pip.contentSource = nil
        }

        pipController = nil
        pipDelegateProxy = nil
        pipDisplayLayer = nil
        resetPipTransitionFlags()
        isPipSupported = false
        isPipActive = false
    }

    private func resetPipTransitionFlags() {
        isPipStarting = false
        isPipStopping = false
        didStartPipManually = false
        didRequestPipRestoreUI = false
        didTriggerPipStopFromApp = false
        shouldStopPipWhenStarted = false
    }

    private func shouldAutoStartPictureInPicture() -> Bool {
        activeSession != nil && isReadyToPlay && !userPaused && !didEndPlayback && !hasError
    }

    private func syncPictureInPictureState(forceTimebase: Bool) {
        let playingForPip = isReadyToPlay && !userPaused && !didEndPlayback && !hasError && (isPlaying || isBuffering)
        pipDelegateProxy?.updateSnapshot(
            isPlaying: playingForPip,
            duration: duration,
            backgroundPlayEnabled: backgroundPlayEnabled
        )

        let autoStart = shouldAutoStartPictureInPicture()
        if let pip = pipController {
            if pip.canStartPictureInPictureAutomaticallyFromInline != autoStart {
                pip.canStartPictureInPictureAutomaticallyFromInline = autoStart
            }
        }

        syncDisplayLayerTimebase(force: forceTimebase)

        if forceTimebase {
            pipController?.invalidatePlaybackState()
        }
    }

    private func syncDisplayLayerTimebase(force: Bool) {
        guard let timebase = pipDisplayLayer?.controlTimebase else { return }
        let safeCurrent = currentTime.isFinite ? max(currentTime, 0) : 0
        let activelyAdvancing = isPlaying && !isBuffering && !userPaused && !didEndPlayback && !hasError
        let effectiveRate: Float64 = activelyAdvancing ? Float64(isBoostedSpeed ? Self.boostRate : playbackRate) : 0.0

        let existingSeconds = CMTimebaseGetTime(timebase).seconds
        let needsTimeSync = force || !existingSeconds.isFinite || abs(existingSeconds - safeCurrent) > 0.5
        if needsTimeSync {
            CMTimebaseSetTime(timebase, time: CMTime(seconds: safeCurrent, preferredTimescale: 600))
        }
        if abs(CMTimebaseGetRate(timebase) - effectiveRate) > 0.001 {
            CMTimebaseSetRate(timebase, rate: effectiveRate)
        }
    }

    fileprivate func handlePipWillStart(generation: UInt64) {
        guard generation == sessionGeneration else { return }
        Self.pipLogger.info("PiP will start (manual=\(self.didStartPipManually))")
        backgroundTransitionTask?.cancel()
        backgroundTransitionTask = nil
        exitAudioOnlyBackgroundIfNeeded(seekToSync: true)
        isPipStarting = true
        isPipStopping = false
        isPipActive = true
        isPipSupported = true
        didRequestPipRestoreUI = false
        didTriggerPipStopFromApp = false
        syncPictureInPictureState(forceTimebase: true)
    }

    fileprivate func handlePipDidStart(generation: UInt64) {
        guard generation == sessionGeneration else { return }
        Self.pipLogger.info("PiP did start (shouldStopWhenStarted=\(self.shouldStopPipWhenStarted), mainSceneActive=\(self.isMainApplicationSceneForegroundActive))")
        isPipStarting = false
        isPipActive = true
        isPipSupported = true

        if shouldStopPipWhenStarted || (isMainApplicationSceneForegroundActive && !didStartPipManually && !isPipStopping) {
            shouldStopPipWhenStarted = false
            didTriggerPipStopFromApp = true
            isPipStopping = true
            pipController?.stopPictureInPicture()
        }
    }

    fileprivate func handlePipFailedToStart(error: Error, generation: UInt64) {
        guard generation == sessionGeneration else { return }
        Self.pipLogger.error("PiP failed to start: \(error.localizedDescription)")
        resetPipTransitionFlags()
        isPipActive = false
        isPipSupported = pipController?.isPictureInPicturePossible ?? false
        if isMainApplicationSceneInBackground && isPlaying {
            applyBackgroundPlaybackPolicy()
        }
    }

    fileprivate func handlePipWillStop(generation: UInt64) {
        guard generation == sessionGeneration else { return }
        Self.pipLogger.info("PiP will stop (restoreUI=\(self.didRequestPipRestoreUI), fromApp=\(self.didTriggerPipStopFromApp))")
        isPipStopping = true
    }

    fileprivate func handlePipDidStop(generation: UInt64) {
        guard generation == sessionGeneration else { return }
        let wasRestoring = didRequestPipRestoreUI || didTriggerPipStopFromApp
        Self.pipLogger.info("PiP did stop (wasRestoring=\(wasRestoring), mainSceneActive=\(self.isMainApplicationSceneForegroundActive))")

        resetPipTransitionFlags()
        isPipActive = false
        isPipSupported = pipController?.isPictureInPicturePossible ?? false

        if !wasRestoring {
            if isPlaying {
                pause()
            } else if !didEndPlayback, duration > 1, currentTime > 0 {
                reportProgressNow(completed: false)
            }
        } else {
            syncPictureInPictureState(forceTimebase: true)
            updateNowPlayingMetadata()
        }
    }

    fileprivate func handlePipRestoreUserInterface(
        generation: UInt64,
        completionHandler: @escaping (Bool) -> Void
    ) {
        guard generation == sessionGeneration else {
            completionHandler(false)
            return
        }
        Self.pipLogger.info("PiP restoring user interface")
        didRequestPipRestoreUI = true
        isPipStopping = true
        OrientationManager.shared.lock(.landscape)
        completionHandler(true)
    }

    fileprivate func handlePipSetPlaying(_ playing: Bool, generation: UInt64) {
        guard generation == sessionGeneration else { return }
        Self.pipLogger.info("PiP setPlaying=\(playing)")
        if playing {
            play()
        } else {
            pause()
        }
    }

    fileprivate func handlePipSkip(
        by deltaSeconds: Double,
        generation: UInt64,
        completion: @escaping @MainActor () -> Void
    ) {
        guard generation == sessionGeneration, deltaSeconds.isFinite else {
            completion()
            return
        }
        Self.pipLogger.info("PiP skipByInterval=\(deltaSeconds)")
        seek(to: currentTime + deltaSeconds, completion: completion)
    }

    private var mainApplicationScene: UIWindowScene? {
        if let hostScene = hostView?.window?.windowScene,
           hostScene.session.role == .windowApplication {
            return hostScene
        }
        return UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .first { $0.session.role == .windowApplication }
    }

    private var isMainApplicationSceneForegroundActive: Bool {
        if let scene = mainApplicationScene {
            return scene.activationState == .foregroundActive
        }
        return UIApplication.shared.applicationState == .active
    }

    private var isMainApplicationSceneInBackground: Bool {
        if let scene = mainApplicationScene {
            return scene.activationState == .background
        }
        return UIApplication.shared.applicationState == .background
    }

    private func isTargetApplicationScene(sceneID: ObjectIdentifier?) -> Bool {
        guard let sceneID else { return false }
        if let hostScene = hostView?.window?.windowScene,
           hostScene.session.role == .windowApplication {
            return ObjectIdentifier(hostScene) == sceneID
        }
        return UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .contains { $0.session.role == .windowApplication && ObjectIdentifier($0) == sceneID }
    }

    private var isPipActiveOrStarting: Bool {
        isPipActive || isPipStarting || (pipController?.isPictureInPictureActive ?? false)
    }

    private func hasActiveAudioTrack() -> Bool {
        guard let layer = playerLayer else { return false }
        return !layer.player.tracks(mediaType: .audio).isEmpty
    }

    private func applyBackgroundPlaybackPolicy() {
        let action = BackgroundPlaybackPolicy.actionOnBackground(
            backgroundPlayEnabled: backgroundPlayEnabled,
            isPipActiveOrStarting: isPipActiveOrStarting,
            hasAudioTrack: hasActiveAudioTrack()
        )
        switch action {
        case .keepPictureInPicture:
            return
        case .continueAudioOnly:
            enterAudioOnlyBackgroundIfNeeded()
        case .pause:
            Self.pipLogger.info("Pausing playback in background (backgroundPlayEnabled=\(self.backgroundPlayEnabled))")
            pause()
        }
    }

    private func enterAudioOnlyBackgroundIfNeeded() {
        guard !isAudioOnlyBackground, let layer = playerLayer else { return }
        isAudioOnlyBackground = true
        currentOptions?.setAudioOnlyBackground(true)
        let enabledVideoTracks = layer.player.tracks(mediaType: .video).filter(\.isEnabled)
        for track in enabledVideoTracks {
            track.isEnabled = false
        }
        suspendedVideoTracks = enabledVideoTracks
        if let pacedView = layer.player.view as? PacedVideoOutput {
            pacedView.pause()
        }
        updateNowPlayingMetadata()
        Self.pipLogger.info("Continuing audio-only playback in background")
    }

    private func exitAudioOnlyBackgroundIfNeeded(seekToSync: Bool) {
        guard isAudioOnlyBackground else { return }
        isAudioOnlyBackground = false
        currentOptions?.setAudioOnlyBackground(false)
        for track in suspendedVideoTracks {
            track.isEnabled = true
        }
        suspendedVideoTracks.removeAll()

        guard let layer = playerLayer else { return }
        if let pacedView = layer.player.view as? PacedVideoOutput {
            pacedView.flush()
            if isPlaying {
                pacedView.play()
            }
        }
        if seekToSync, duration > 1, layer.player.seekable, !didEndPlayback {
            let target = min(max(currentTime, 0), max(0, duration - 0.1))
            seek(to: target)
        } else {
            updateNowPlayingMetadata()
        }
        Self.pipLogger.info("Restored video playback after background audio")
    }

    private func handleAppDidEnterBackground() {
        appDidEnterBackground = true
        shouldStopPipWhenStarted = false
        Self.pipLogger.info("Scene/App didEnterBackground (isPipActive=\(self.isPipActive), isPipStarting=\(self.isPipStarting), controllerActive=\(self.pipController?.isPictureInPictureActive ?? false), backgroundPlayEnabled=\(self.backgroundPlayEnabled))")

        backgroundTransitionTask?.cancel()
        backgroundTransitionTask = nil
        updateNowPlayingMetadata()

        guard activeSession != nil, isPlaying else { return }
        if isPipActiveOrStarting {
            return
        }

        let shouldDefer = BackgroundPlaybackPolicy.shouldDeferBackgroundActionForAutoPiP(
            canAutoStartPiP: shouldAutoStartPictureInPicture(),
            isPipPossible: pipController?.isPictureInPicturePossible == true
        )
        guard shouldDefer else {
            applyBackgroundPlaybackPolicy()
            return
        }

        let generation = sessionGeneration
        backgroundTransitionTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(550))
            guard !Task.isCancelled, let self, self.sessionGeneration == generation else { return }
            guard self.isMainApplicationSceneInBackground, self.isPlaying else { return }
            self.applyBackgroundPlaybackPolicy()
        }
    }

    private func handleAppWillEnterForeground() {
        backgroundTransitionTask?.cancel()
        backgroundTransitionTask = nil
        exitAudioOnlyBackgroundIfNeeded(seekToSync: true)
        Self.pipLogger.info("Scene/App willEnterForeground (isPipActive=\(self.isPipActive), isPipStarting=\(self.isPipStarting), manual=\(self.didStartPipManually))")
    }

    private func handleAppDidBecomeActive() {
        backgroundTransitionTask?.cancel()
        backgroundTransitionTask = nil
        exitAudioOnlyBackgroundIfNeeded(seekToSync: true)

        let shouldAutoExit = appDidEnterBackground || !didStartPipManually
        appDidEnterBackground = false

        let controllerActive = pipController?.isPictureInPictureActive ?? false
        Self.pipLogger.info("Scene/App didBecomeActive (shouldAutoExit=\(shouldAutoExit), isPipActive=\(self.isPipActive), isPipStarting=\(self.isPipStarting), isPipStopping=\(self.isPipStopping), controllerActive=\(controllerActive))")

        guard shouldAutoExit else { return }

        if isPipStarting && !controllerActive {
            shouldStopPipWhenStarted = true
            didTriggerPipStopFromApp = true
            return
        }

        if (controllerActive || isPipActive) && !isPipStopping {
            stopPictureInPicture()
        }
    }

    private func resetSessionState(keepBuffering: Bool) {
        isPlaying = false
        isBuffering = keepBuffering
        isPausedForCache = false
        hasError = false
        errorMessage = nil
        didEndPlayback = false
        currentTime = 0
        duration = 0
        bufferedTime = 0
        let startingRate = Self.clampRate(initialPlaybackRate)
        playbackRate = startingRate
        baseRate = startingRate
        isBoostedSpeed = false
        audioTracks = []
        subtitleTracks = []
        chapters = []
        selectedAudioTrackId = nil
        selectedSubtitleTrackId = nil
        subtitleDelay = 0
        telemetry = PlayerTelemetry()
        telemetrySnapshot = PlayerTelemetrySnapshot()
        isPipSupported = false
        isPipActive = false
        activeSubtitleLines = []
        activeSubtitleCues = []
        activeSubtitleImage = nil

        isReadyToPlay = false
        userPaused = false
        didReportCompletion = false
        userClearedSubtitles = false
        didAutoSelectAudio = false
        pendingPreferredAudioTrackId = nil
        playbackStartDate = nil
        dropHistory.removeAll()
        lastProgressReportDate = .distantPast
        lastTelemetrySyncDate = .distantPast
        audioTrackMap.removeAll()
        resetSubtitleRegistry()
    }

    private func resetSubtitleRegistry() {
        subtitleModel = SubtitleModel()
        subtitleModel.subtitleDelay = subtitleDelay
        subtitleInfoById.removeAll()
        subtitleIdByKey.removeAll()
        subtitleMetadataById.removeAll()
        nextSubtitleTrackId = 1
        activeSubtitleLines = []
        activeSubtitleCues = []
        activeSubtitleImage = nil
    }

    private func cancelSubtitleTasks() {
        delayedSubtitleRefreshTask?.cancel()
        delayedSubtitleRefreshTask = nil
        externalSubtitlePollTask?.cancel()
        externalSubtitlePollTask = nil
    }

    fileprivate func handleStateChange(layer: KSPlayerLayer, state: KSPlayerState, generation: UInt64) {
        guard generation == sessionGeneration else { return }

        switch state {
        case .initialized:
            break

        case .preparing:
            isBuffering = !userPaused
            isPausedForCache = false
            isPlaying = false

        case .readyToPlay:
            isReadyToPlay = true
            hasError = false
            errorMessage = nil
            didEndPlayback = false
            didReportCompletion = false

            if let host = hostView {
                mountPlayerView(from: layer, into: host)
            } else if let playerView = layer.player.view {
                Self.disableUserInteractionRecursively(on: playerView)
            }
            applyContentMode(on: layer)
            layer.player.playbackRate = isBoostedSpeed ? Self.boostRate : playbackRate

            let reportedDuration = layer.player.duration
            if reportedDuration.isFinite && reportedDuration > 0 {
                duration = reportedDuration
            }

            if pipController == nil {
                setupPictureInPicture(for: layer, generation: generation)
            }
            syncPictureInPictureState(forceTimebase: true)

            refreshAudioTracks(from: layer)
            refreshSubtitleTracks(from: layer, allowAutoSelect: true)
            refreshChapters(from: layer)
            scheduleDelayedEmbeddedSubtitleRefresh(generation: generation)
            refreshTelemetry(from: layer)
            updateNowPlayingMetadata()

        case .buffering:
            isPlaying = isReadyToPlay && !userPaused
            isBuffering = true
            isPausedForCache = isReadyToPlay
            UIApplication.shared.isIdleTimerDisabled = isPlaying
            syncPictureInPictureState(forceTimebase: true)

        case .bufferFinished:
            if layer.player.playbackState == .playing {
                userPaused = false
            }
            isPlaying = !userPaused
            isBuffering = false
            isPausedForCache = false
            didEndPlayback = false
            if isPlaying && playbackStartDate == nil {
                playbackStartDate = Date()
            }
            telemetrySnapshot.isPaused = !isPlaying
            UIApplication.shared.isIdleTimerDisabled = isPlaying
            syncPictureInPictureState(forceTimebase: true)
            updateNowPlayingMetadata()

            if isPlaying && isMainApplicationSceneInBackground && !isPipActiveOrStarting {
                if isAudioOnlyBackground {
                    (layer.player.view as? PacedVideoOutput)?.pause()
                } else {
                    applyBackgroundPlaybackPolicy()
                }
            }

            if audioTracks.isEmpty {
                refreshAudioTracks(from: layer)
            }
            if chapters.isEmpty {
                refreshChapters(from: layer)
            }
            refreshTelemetry(from: layer)

        case .paused:
            userPaused = true
            isPlaying = false
            isBuffering = false
            isPausedForCache = false
            telemetrySnapshot.isPaused = true
            UIApplication.shared.isIdleTimerDisabled = false
            syncPictureInPictureState(forceTimebase: true)
            updateNowPlayingMetadata()

            if !didEndPlayback, duration > 1, currentTime > 0 {
                reportProgressNow(completed: false)
            }

        case .playedToTheEnd:
            didEndPlayback = true
            isPlaying = false
            isBuffering = false
            isPausedForCache = false
            telemetrySnapshot.isPaused = true
            UIApplication.shared.isIdleTimerDisabled = false
            if duration > 0 {
                currentTime = duration
            }
            syncPictureInPictureState(forceTimebase: true)
            reportCompletionOnce()

        case .error:
            hasError = true
            isPlaying = false
            isBuffering = false
            isPausedForCache = false
            UIApplication.shared.isIdleTimerDisabled = false
            syncPictureInPictureState(forceTimebase: true)
            if errorMessage == nil {
                errorMessage = "Playback failed."
            }
        }
    }

    fileprivate func handleTimeUpdate(
        layer: KSPlayerLayer,
        currentTime reportedCurrent: TimeInterval,
        totalTime reportedTotal: TimeInterval,
        generation: UInt64
    ) {
        guard generation == sessionGeneration else { return }

        var durationChanged = false
        if reportedTotal.isFinite && reportedTotal > 0 {
            if abs(duration - reportedTotal) > 0.25 {
                durationChanged = true
            }
            duration = reportedTotal
        }
        if reportedCurrent.isFinite && reportedCurrent >= 0 {
            currentTime = reportedCurrent
        }

        let playable = layer.player.playableTime
        if playable.isFinite && playable >= 0 {
            let clampedBuffered = duration > 0 ? min(playable, duration) : playable
            if abs(clampedBuffered - bufferedTime) >= 0.5 || (duration > 0 && clampedBuffered >= duration && bufferedTime < duration) {
                bufferedTime = clampedBuffered
            }
        }

        syncPictureInPictureState(forceTimebase: durationChanged)
        evaluateSubtitles(at: currentTime, forceRefresh: false)
        if isLiveTelemetryEnabled {
            maybeRefreshLiveTelemetry(from: layer)
        }
        maybeReportPeriodicProgress()
    }

    fileprivate func handleFinish(layer: KSPlayerLayer, error: Error?, generation: UInt64) {
        guard generation == sessionGeneration else { return }

        isPlaying = false
        isBuffering = false
        isPausedForCache = false
        UIApplication.shared.isIdleTimerDisabled = false

        if let error {
            hasError = true
            errorMessage = error.localizedDescription
            syncPictureInPictureState(forceTimebase: true)
        } else {
            didEndPlayback = true
            if duration > 0 {
                currentTime = duration
            }
            syncPictureInPictureState(forceTimebase: true)
            reportCompletionOnce()
        }
    }

    fileprivate func handleBufferEvent(
        layer: KSPlayerLayer,
        bufferedCount: Int,
        consumeTime: TimeInterval,
        generation: UInt64
    ) {
        guard generation == sessionGeneration else { return }
        _ = bufferedCount
        _ = consumeTime
        if isLiveTelemetryEnabled {
            refreshTelemetry(from: layer)
        }
    }

    private func refreshChapters(from layer: KSPlayerLayer) {
        let mapped = layer.player.chapters.map { chapter in
            MediaChapter(
                start: chapter.start,
                end: chapter.end,
                title: chapter.title
            )
        }
        if mapped != chapters {
            chapters = mapped
        }
    }

    private func refreshAudioTracks(from layer: KSPlayerLayer) {
        let rawTracks = layer.player.tracks(mediaType: .audio)
        var newMap: [Int: any MediaPlayerTrack] = [:]
        var mapped: [PlayerTrack] = []
        var nextFallbackId = 10_000

        for track in rawTracks {
            var trackId = Int(track.trackID)
            if newMap[trackId] != nil {
                trackId = nextFallbackId
                nextFallbackId += 1
            }
            newMap[trackId] = track

            let codecName = Self.codecName(for: track)
            mapped.append(
                PlayerTrack(
                    id: trackId,
                    kind: .audio,
                    title: track.name,
                    language: track.languageCode ?? "",
                    codec: codecName,
                    isExternal: false,
                    isSelected: track.isEnabled
                )
            )
        }

        audioTrackMap = newMap
        audioTracks = mapped

        if let preferredId = pendingPreferredAudioTrackId, let preferredTrack = newMap[preferredId] {
            pendingPreferredAudioTrackId = nil
            if !preferredTrack.isEnabled {
                Self.selectTrack(preferredTrack, on: layer.player)
            }
            selectedAudioTrackId = preferredId
            audioTracks = Self.markSelected(mapped, id: preferredId)
        } else if !didAutoSelectAudio,
                  let matchedTrack = Self.firstMatchingTrack(in: mapped, preferredLanguages: preferredAudioLanguages),
                  let targetTrack = newMap[matchedTrack.id] {
            pendingPreferredAudioTrackId = nil
            didAutoSelectAudio = true
            if !targetTrack.isEnabled {
                Self.selectTrack(targetTrack, on: layer.player)
            }
            selectedAudioTrackId = matchedTrack.id
            audioTracks = Self.markSelected(mapped, id: matchedTrack.id)
        } else {
            pendingPreferredAudioTrackId = nil
            if !mapped.isEmpty {
                didAutoSelectAudio = true
            }
            selectedAudioTrackId = mapped.first(where: \.isSelected)?.id ?? mapped.first?.id
        }
    }

    private func refreshSubtitleTracks(from layer: KSPlayerLayer, allowAutoSelect: Bool) {
        let embeddedInfos = layer.player.subtitleDataSouce?.infos ?? []
        for info in embeddedInfos {
            subtitleModel.addSubtitle(info: info)

            let ffTrack = info as? FFmpegAssetTrack
            let metadata = SubtitleTrackMetadata(
                title: ffTrack?.name ?? info.name,
                language: ffTrack?.languageCode ?? "",
                codec: ffTrack?.codecName ?? "",
                isExternal: false
            )
            _ = registerSubtitleInfo(info, metadata: metadata)
        }

        if let streamSubs = activeSession?.stream.subtitles, !streamSubs.isEmpty {
            registerStreamExternalSubtitles(streamSubs, userAgent: currentOptions?.userAgent)
        }

        rebuildSubtitleTracksList()

        if allowAutoSelect,
           !userClearedSubtitles,
           selectedSubtitleTrackId == nil {
            if let matchedTrack = Self.firstMatchingTrack(in: subtitleTracks, preferredLanguages: preferredSubtitleLanguages),
               let matchedInfo = subtitleInfoById[matchedTrack.id] {
                selectedSubtitleTrackId = matchedTrack.id
                if let ffTrack = matchedInfo as? FFmpegAssetTrack {
                    Self.selectTrack(ffTrack, on: layer.player)
                }
                subtitleModel.selectedSubtitleInfo = matchedInfo
                if let urlInfo = matchedInfo as? URLSubtitleInfo, urlInfo.parts.isEmpty {
                    scheduleExternalSubtitleRefresh(trackId: matchedTrack.id)
                }
            } else if currentOptions?.autoSelectEmbedSubtitle == true,
                      let defaultEmbedded = embeddedInfos.first(where: { $0.isEnabled }),
                      let defaultId = subtitleIdByKey[defaultEmbedded.subtitleID] {
                selectedSubtitleTrackId = defaultId
                subtitleModel.selectedSubtitleInfo = defaultEmbedded
            }
        } else if let selectedId = selectedSubtitleTrackId,
                  let info = subtitleInfoById[selectedId] {
            let isAlreadySelected = subtitleModel.selectedSubtitleInfo.map { ($0 as AnyObject) === (info as AnyObject) } ?? false
            if !isAlreadySelected {
                if let ffTrack = info as? FFmpegAssetTrack {
                    Self.selectTrack(ffTrack, on: layer.player)
                }
                subtitleModel.selectedSubtitleInfo = info
            }
        }

        rebuildSubtitleTracksList()
        evaluateSubtitles(at: currentTime, forceRefresh: true)
    }

    private func registerStreamExternalSubtitles(_ subtitles: [SubtitleTrack], userAgent: String?) {
        for subtitle in subtitles {
            let key = subtitle.url.absoluteString
            guard subtitleIdByKey[key] == nil else { continue }
            let cleanLang = subtitle.lang.trimmingCharacters(in: .whitespacesAndNewlines)
            let formattedLang = PlayerTrack.formatLanguage(cleanLang)
            let displayName = formattedLang.isEmpty ? subtitle.url.lastPathComponent : formattedLang
            let info = URLSubtitleInfo(
                subtitleID: key,
                name: displayName,
                url: subtitle.url,
                userAgent: userAgent
            )
            info.delay = 0
            subtitleModel.addSubtitle(info: info)
            _ = registerSubtitleInfo(
                info,
                metadata: SubtitleTrackMetadata(
                    title: displayName,
                    language: cleanLang,
                    codec: Self.subtitleFormatName(for: subtitle.url),
                    isExternal: true
                )
            )
        }
    }

    @discardableResult
    private func registerSubtitleInfo(_ info: any SubtitleInfo, metadata: SubtitleTrackMetadata) -> Int {
        let key = info.subtitleID
        if let existingId = subtitleIdByKey[key] {
            subtitleInfoById[existingId] = info
            subtitleMetadataById[existingId] = metadata
            return existingId
        }
        let assignedId = nextSubtitleTrackId
        nextSubtitleTrackId += 1
        subtitleIdByKey[key] = assignedId
        subtitleInfoById[assignedId] = info
        subtitleMetadataById[assignedId] = metadata
        return assignedId
    }

    private func rebuildSubtitleTracksList() {
        let sortedIds = subtitleInfoById.keys.sorted()
        subtitleTracks = sortedIds.compactMap { id -> PlayerTrack? in
            guard let info = subtitleInfoById[id] else { return nil }
            let meta = subtitleMetadataById[id]
            return PlayerTrack(
                id: id,
                kind: .sub,
                title: meta?.title ?? info.name,
                language: meta?.language ?? "",
                codec: meta?.codec ?? "",
                isExternal: meta?.isExternal ?? (info is URLSubtitleInfo),
                isSelected: selectedSubtitleTrackId == id
            )
        }
    }

    private func scheduleDelayedEmbeddedSubtitleRefresh(generation: UInt64) {
        delayedSubtitleRefreshTask?.cancel()
        delayedSubtitleRefreshTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: .seconds(1))
            guard !Task.isCancelled, let self, self.sessionGeneration == generation else { return }
            guard let layer = self.playerLayer else { return }
            self.refreshSubtitleTracks(from: layer, allowAutoSelect: self.selectedSubtitleTrackId == nil)
        }
    }

    private func scheduleExternalSubtitleRefresh(trackId: Int) {
        externalSubtitlePollTask?.cancel()
        let generation = sessionGeneration
        externalSubtitlePollTask = Task { @MainActor [weak self] in
            let delaysMs: [Int] = [250, 500, 1000, 1500]
            for delay in delaysMs {
                try? await Task.sleep(for: .milliseconds(delay))
                guard !Task.isCancelled, let self, self.sessionGeneration == generation else { return }
                guard self.selectedSubtitleTrackId == trackId else { return }
                self.evaluateSubtitles(at: self.currentTime, forceRefresh: true)
                if let urlInfo = self.subtitleInfoById[trackId] as? URLSubtitleInfo, !urlInfo.parts.isEmpty {
                    return
                }
            }
        }
    }

    private func evaluateSubtitles(at time: TimeInterval, forceRefresh: Bool) {
        guard let selected = subtitleModel.selectedSubtitleInfo else {
            if !activeSubtitleLines.isEmpty {
                activeSubtitleLines = []
            }
            if !activeSubtitleCues.isEmpty {
                activeSubtitleCues = []
            }
            if activeSubtitleImage != nil {
                activeSubtitleImage = nil
            }
            return
        }

        let changed = subtitleModel.subtitle(currentTime: time)
        guard changed || forceRefresh else { return }

        let adjustedTime = time - selected.delay - subtitleDelay
        let parts: [SubtitlePart]
        if forceRefresh {
            let searched = selected.search(for: adjustedTime)
            if !searched.isEmpty {
                parts = searched
            } else {
                parts = subtitleModel.parts.filter { $0 == adjustedTime }
            }
        } else {
            parts = subtitleModel.parts
        }

        let selectedMeta = selectedSubtitleTrackId.flatMap { subtitleMetadataById[$0] }
        let isASSTrack = SubtitleCueParser.isNativeASSTrack(
            codec: selectedMeta?.codec ?? "",
            isExternal: selectedMeta?.isExternal ?? false
        )

        var parsedCues: [SubtitleCueLine] = []
        var plainLines: [String] = []

        for part in parts {
            guard let attrText = part.text else { continue }
            let lines = SubtitleCueParser.parse(
                attributedText: attrText,
                isASSTrack: isASSTrack,
                preserveASSStyling: assStyling
            )
            for line in lines {
                parsedCues.append(line)
                plainLines.append(line.plainText)
            }
        }

        let image = parts.compactMap(\.image).first

        if activeSubtitleLines != plainLines {
            activeSubtitleLines = plainLines
        }
        if activeSubtitleCues != parsedCues {
            activeSubtitleCues = parsedCues
        }
        if activeSubtitleImage !== image {
            activeSubtitleImage = image
        }
    }

    private func maybeRefreshLiveTelemetry(from layer: KSPlayerLayer) {
        let now = Date()
        guard now.timeIntervalSince(lastTelemetrySyncDate) >= Self.telemetrySyncIntervalSeconds else { return }
        lastTelemetrySyncDate = now
        refreshTelemetry(from: layer)
    }

    private func refreshTelemetry(from layer: KSPlayerLayer) {
        let player = layer.player
        let videoTracks = player.tracks(mediaType: .video)
        let activeVideo = videoTracks.first { $0.isEnabled } ?? videoTracks.first
        let audioTracksList = player.tracks(mediaType: .audio)
        let activeAudio = audioTracksList.first { $0.isEnabled } ?? audioTracksList.first

        var updated = telemetry

        let resolvedSize = player.naturalSize.width > 0 && player.naturalSize.height > 0
            ? player.naturalSize
            : (activeVideo?.naturalSize ?? .zero)
        if resolvedSize.width.isFinite && resolvedSize.height.isFinite && resolvedSize.width > 0 && resolvedSize.height > 0 {
            updated.width = Int(round(resolvedSize.width))
            updated.height = Int(round(resolvedSize.height))
        }

        if let activeVideo {
            let baseCodec = Self.codecName(for: activeVideo)
            if activeVideo.dovi != nil && !baseCodec.isEmpty {
                updated.videoCodec = "\(baseCodec) (DV)"
            } else if !baseCodec.isEmpty {
                updated.videoCodec = baseCodec
            }

            if let ffTrack = activeVideo as? FFmpegAssetTrack, let pixFmt = ffTrack.formatName, !pixFmt.isEmpty {
                updated.pixelFormat = pixFmt
            } else if activeVideo.bitDepth > 0 {
                updated.pixelFormat = "\(activeVideo.bitDepth)-bit"
            }

            let primaries = Self.normalizedPrimaries(from: activeVideo.colorPrimaries, dynamicRange: activeVideo.dynamicRange)
            let gamma = Self.normalizedTransfer(
                from: activeVideo.transferFunction,
                dynamicRange: activeVideo.dynamicRange,
                hasDovi: activeVideo.dovi != nil
            )
            updated.primaries = primaries
            updated.gamma = gamma
            let isHDR = activeVideo.dovi != nil
                || activeVideo.dynamicRange == .dolbyVision
                || activeVideo.dynamicRange == .hdr10
                || activeVideo.dynamicRange == .hlg
                || gamma == "pq"
                || gamma == "hlg"
            updated.sigPeak = isHDR ? 10.0 : 1.0
        }

        if let activeAudio {
            let audioCodec = Self.codecName(for: activeAudio)
            if !audioCodec.isEmpty {
                updated.audioCodec = audioCodec
            }
        }

        updated.hwdec = currentOptions?.hardwareDecode == true ? "HW requested" : "software"

        var videoBitrateKbps: Double?
        var audioBitrateKbps: Double?
        var avSyncMs: Double?

        updated.fps = 0
        if let dynamicInfo = player.dynamicInfo {
            if dynamicInfo.displayFPS.isFinite && dynamicInfo.displayFPS > 0.5 {
                updated.fps = dynamicInfo.displayFPS
            }
            updated.droppedFrames = Int(dynamicInfo.droppedVideoFrameCount)

            if dynamicInfo.videoBitrate > 0 {
                videoBitrateKbps = Double(dynamicInfo.videoBitrate) / 1000.0
            }
            if dynamicInfo.audioBitrate > 0 {
                audioBitrateKbps = Double(dynamicInfo.audioBitrate) / 1000.0
            }
            if dynamicInfo.audioVideoSyncDiff.isFinite {
                avSyncMs = dynamicInfo.audioVideoSyncDiff * 1000.0
            }
        }

        let cacheAhead = bufferedTime - currentTime
        updated.cacheSeconds = cacheAhead.isFinite && cacheAhead > 0 ? cacheAhead : 0

        let edrHeadroom = Self.currentEDRHeadroom()
        updated.edrHeadroom = edrHeadroom
        updated.hdrActive = updated.isHDRSource && hdrMode != .toneMapSDR && edrHeadroom > 1.05

        let now = Date()
        if isPlaying && playbackStartDate == nil {
            playbackStartDate = now
        }
        let elapsedSeconds = playbackStartDate.map { max(0, now.timeIntervalSince($0)) } ?? 0

        if isPlaying {
            dropHistory.append((date: now, drops: updated.droppedFrames))
            let cutoff = now.addingTimeInterval(-5.0)
            dropHistory.removeAll { $0.date < cutoff }
        }
        let recentDropRate: Double
        if let oldest = dropHistory.first, let newest = dropHistory.last {
            let dt = newest.date.timeIntervalSince(oldest.date)
            if dt >= 0.4 {
                recentDropRate = Double(max(0, newest.drops - oldest.drops)) / dt
            } else {
                recentDropRate = 0
            }
        } else {
            recentDropRate = 0
        }

        let frameTimeMs: Double? = (updated.fps.isFinite && updated.fps > 0.5)
            ? (1000.0 / updated.fps)
            : nil

        let updatedSnapshot = PlayerTelemetrySnapshot(
            videoBitrateKbps: videoBitrateKbps,
            audioBitrateKbps: audioBitrateKbps,
            avSyncMs: avSyncMs,
            frameTimeMs: frameTimeMs,
            isPaused: userPaused || (!isPlaying && !isBuffering),
            playbackElapsedSeconds: elapsedSeconds,
            recentDropRatePerSecond: recentDropRate
        )

        if updated != telemetry {
            telemetry = updated
        }
        if updatedSnapshot != telemetrySnapshot {
            telemetrySnapshot = updatedSnapshot
        }
    }

    private func maybeReportPeriodicProgress() {
        guard isPlaying, !didEndPlayback, duration > 1, currentTime > 0 else { return }
        let now = Date()
        guard now.timeIntervalSince(lastProgressReportDate) >= Self.progressReportIntervalSeconds else { return }
        lastProgressReportDate = now
        onProgressCallback?(currentTime, duration, false)
    }

    private func reportProgressNow(completed: Bool) {
        guard let callback = onProgressCallback else { return }
        if completed {
            let finalDuration = max(duration, currentTime)
            guard finalDuration > 0 else { return }
            lastProgressReportDate = Date()
            callback(finalDuration, finalDuration, true)
        } else {
            guard duration > 1, currentTime >= 0 else { return }
            lastProgressReportDate = Date()
            callback(currentTime, duration, false)
        }
    }

    private func reportCompletionOnce() {
        guard !didReportCompletion else { return }
        didReportCompletion = true
        reportProgressNow(completed: true)
    }

    private func updateNowPlayingMetadata() {
        guard let session = activeSession else { return }
        var info = MPNowPlayingInfoCenter.default().nowPlayingInfo ?? [:]
        info[MPMediaItemPropertyTitle] = session.displayTitle
        info[MPMediaItemPropertyMediaType] = MPMediaType.movie.rawValue
        info[MPNowPlayingInfoPropertyMediaType] = MPNowPlayingInfoMediaType.video.rawValue
        info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = currentTime
        info[MPNowPlayingInfoPropertyPlaybackRate] = isPlaying ? Double(playbackRate) : 0.0
        info[MPNowPlayingInfoPropertyDefaultPlaybackRate] = 1.0
        if duration > 0 {
            info[MPMediaItemPropertyPlaybackDuration] = duration
        }
        if let episode = session.episode, !episode.title.isEmpty {
            info[MPMediaItemPropertyArtist] = session.meta.name
            info[MPMediaItemPropertyAlbumTitle] = episode.title
        } else if let year = session.meta.year, !year.isEmpty {
            info[MPMediaItemPropertyArtist] = year
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    private func installSystemObservers() {
        let center = NotificationCenter.default
        if routeObserverToken.routeObserver == nil {
            routeObserverToken.routeObserver = center.addObserver(
                forName: AVAudioSession.routeChangeNotification,
                object: AVAudioSession.sharedInstance(),
                queue: .main
            ) { [weak self] notification in
                let reasonRaw = notification.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
                MainActor.assumeIsolated {
                    if let reasonRaw,
                       AVAudioSession.RouteChangeReason(rawValue: reasonRaw) == .oldDeviceUnavailable,
                       self?.isPlaying == true {
                        self?.pause()
                    }
                }
            }
        }

        if routeObserverToken.didEnterBackgroundObserver == nil {
            routeObserverToken.didEnterBackgroundObserver = center.addObserver(
                forName: UIApplication.didEnterBackgroundNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.handleAppDidEnterBackground()
                }
            }
        }

        if routeObserverToken.willEnterForegroundObserver == nil {
            routeObserverToken.willEnterForegroundObserver = center.addObserver(
                forName: UIApplication.willEnterForegroundNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.handleAppWillEnterForeground()
                }
            }
        }

        if routeObserverToken.didBecomeActiveObserver == nil {
            routeObserverToken.didBecomeActiveObserver = center.addObserver(
                forName: UIApplication.didBecomeActiveNotification,
                object: nil,
                queue: .main
            ) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.handleAppDidBecomeActive()
                }
            }
        }

        if routeObserverToken.sceneDidEnterBackgroundObserver == nil {
            routeObserverToken.sceneDidEnterBackgroundObserver = center.addObserver(
                forName: UIScene.didEnterBackgroundNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let sceneID = (notification.object as AnyObject?).map(ObjectIdentifier.init)
                MainActor.assumeIsolated {
                    guard let self, self.isTargetApplicationScene(sceneID: sceneID) else { return }
                    self.handleAppDidEnterBackground()
                }
            }
        }

        if routeObserverToken.sceneWillEnterForegroundObserver == nil {
            routeObserverToken.sceneWillEnterForegroundObserver = center.addObserver(
                forName: UIScene.willEnterForegroundNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let sceneID = (notification.object as AnyObject?).map(ObjectIdentifier.init)
                MainActor.assumeIsolated {
                    guard let self, self.isTargetApplicationScene(sceneID: sceneID) else { return }
                    self.handleAppWillEnterForeground()
                }
            }
        }

        if routeObserverToken.sceneDidActivateObserver == nil {
            routeObserverToken.sceneDidActivateObserver = center.addObserver(
                forName: UIScene.didActivateNotification,
                object: nil,
                queue: .main
            ) { [weak self] notification in
                let sceneID = (notification.object as AnyObject?).map(ObjectIdentifier.init)
                MainActor.assumeIsolated {
                    guard let self, self.isTargetApplicationScene(sceneID: sceneID) else { return }
                    self.handleAppDidBecomeActive()
                }
            }
        }
    }

    private func teardownSystemObservers() {
        routeObserverToken.removeAll()
    }

    private static func selectTrack(_ track: any MediaPlayerTrack, on player: any MediaPlayerProtocol) {
        func openAndSelect<T: MediaPlayerTrack>(_ concreteTrack: T, on target: any MediaPlayerProtocol) {
            target.select(track: concreteTrack)
        }
        openAndSelect(track, on: player)
    }

    private static func disableUserInteractionRecursively(on view: UIView) {
        view.isUserInteractionEnabled = false
        for subview in view.subviews {
            disableUserInteractionRecursively(on: subview)
        }
    }

    private static func clampRate(_ rate: Float) -> Float {
        rate.isFinite ? min(max(rate, 0.25), 4.0) : 1.0
    }

    private static func clampSubtitleScale(_ scale: Double) -> Double {
        scale.isFinite ? min(max(scale, 0.5), 2.5) : 1.0
    }

    private static func clampSubtitleOffset(_ offset: Int) -> Int {
        min(max(offset, 0), 100)
    }

    public static func normalizeLanguageCode(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !trimmed.isEmpty else { return "" }
        let base = trimmed
            .split(whereSeparator: { $0 == "-" || $0 == "_" || $0 == " " })
            .first
            .map(String.init) ?? trimmed

        switch base {
        case "en", "eng", "english":
            return "eng"
        case "es", "spa", "spanish", "español", "espanol":
            return "spa"
        case "fr", "fre", "fra", "french", "français", "francais":
            return "fra"
        case "de", "ger", "deu", "german", "deutsch":
            return "deu"
        case "ja", "jpn", "japanese":
            return "jpn"
        case "ko", "kor", "korean":
            return "kor"
        case "pt", "por", "portuguese", "português", "portugues":
            return "por"
        case "it", "ita", "italian", "italiano":
            return "ita"
        case "zh", "zho", "chi", "chinese":
            return "zho"
        case "ru", "rus", "russian":
            return "rus"
        case "ar", "ara", "arabic":
            return "ara"
        case "hi", "hin", "hindi":
            return "hin"
        case "nl", "nld", "dut", "dutch":
            return "nld"
        case "pl", "pol", "polish":
            return "pol"
        case "tr", "tur", "turkish":
            return "tur"
        case "sv", "swe", "swedish":
            return "swe"
        default:
            return base
        }
    }

    private static func normalizedLanguagePreferences(_ languages: [String]) -> [String] {
        var result: [String] = []
        for lang in languages {
            let normalized = normalizeLanguageCode(lang)
            guard !normalized.isEmpty, normalized != "none", normalized != "off" else { continue }
            if !result.contains(normalized) {
                result.append(normalized)
            }
        }
        return result
    }

    private static func firstMatchingTrack(in tracks: [PlayerTrack], preferredLanguages: [String]) -> PlayerTrack? {
        guard !preferredLanguages.isEmpty, !tracks.isEmpty else { return nil }
        for preferred in preferredLanguages {
            if let match = tracks.first(where: { track in
                let trackLang = normalizeLanguageCode(track.language)
                if !trackLang.isEmpty && trackLang == preferred {
                    return true
                }
                if trackLang.isEmpty {
                    let titleTokens = track.title
                        .lowercased()
                        .split(whereSeparator: { !$0.isLetter })
                        .map { normalizeLanguageCode(String($0)) }
                    return titleTokens.contains(preferred)
                }
                return false
            }) {
                return match
            }
        }
        return nil
    }

    private static func ffmpegChannelFilter(for channels: AudioChannels) -> String? {
        switch channels {
        case .auto:
            return nil
        case .stereo:
            return "aformat=channel_layouts=stereo"
        case .surround51:
            return "aformat=channel_layouts=5.1"
        case .surround71:
            return "aformat=channel_layouts=7.1"
        }
    }

    private static func markSelected(_ tracks: [PlayerTrack], id: Int?) -> [PlayerTrack] {
        tracks.map { track in
            PlayerTrack(
                id: track.id,
                kind: track.kind,
                title: track.title,
                language: track.language,
                codec: track.codec,
                isExternal: track.isExternal,
                isSelected: id != nil && track.id == id
            )
        }
    }

    private static func sanitizeHeaders(_ raw: [String: String]) -> [String: String] {
        var result: [String: String] = [:]
        for key in raw.keys.sorted() {
            let cleanKey = key
                .replacingOccurrences(of: "\r", with: "")
                .replacingOccurrences(of: "\n", with: "")
                .trimmingCharacters(in: .whitespacesAndNewlines)
            guard !cleanKey.isEmpty, let rawValue = raw[key] else { continue }
            let cleanValue = rawValue
                .replacingOccurrences(of: "\r", with: "")
                .replacingOccurrences(of: "\n", with: "")
                .trimmingCharacters(in: .whitespacesAndNewlines)
            result[cleanKey] = cleanValue
        }
        return result
    }

    private static func codecName(for track: any MediaPlayerTrack) -> String {
        if let ffTrack = track as? FFmpegAssetTrack, !ffTrack.codecName.isEmpty {
            return ffTrack.codecName
        }
        return fourCharCodeString(track.codecType)
    }

    private static func fourCharCodeString(_ code: FourCharCode) -> String {
        guard code != 0 else { return "" }
        let bytes: [UInt8] = [
            UInt8((code >> 24) & 0xFF),
            UInt8((code >> 16) & 0xFF),
            UInt8((code >> 8) & 0xFF),
            UInt8(code & 0xFF)
        ]
        let decoded = String(bytes: bytes, encoding: .ascii)?
            .trimmingCharacters(in: .controlCharacters.union(.whitespaces)) ?? ""
        return decoded
    }

    private static func subtitleFormatName(for url: URL) -> String {
        let ext = url.pathExtension.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        switch ext {
        case "srt", "vtt", "ass", "ssa", "sub":
            return ext
        default:
            return "ext"
        }
    }

    private static func normalizedPrimaries(from raw: String?, dynamicRange: DynamicRange?) -> String {
        if let raw {
            if raw == (kCVImageBufferColorPrimaries_ITU_R_2020 as String) {
                return "bt.2020"
            }
            if raw == (kCVImageBufferColorPrimaries_P3_D65 as String) {
                return "display-p3"
            }
            if raw == (kCVImageBufferColorPrimaries_ITU_R_709_2 as String) {
                return "bt.709"
            }
        }
        switch dynamicRange {
        case .hdr10, .hlg, .dolbyVision:
            return "bt.2020"
        case .sdr:
            return "bt.709"
        case nil:
            return ""
        }
    }

    private static func normalizedTransfer(from raw: String?, dynamicRange: DynamicRange?, hasDovi: Bool) -> String {
        if hasDovi || dynamicRange == .dolbyVision {
            return "pq"
        }
        if let raw {
            if raw == (kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ as String) {
                return "pq"
            }
            if raw == (kCVImageBufferTransferFunction_ITU_R_2100_HLG as String) {
                return "hlg"
            }
            if raw == (kCVImageBufferTransferFunction_ITU_R_709_2 as String) {
                return "bt.1886"
            }
        }
        switch dynamicRange {
        case .hdr10:
            return "pq"
        case .hlg:
            return "hlg"
        case .dolbyVision:
            return "pq"
        case .sdr:
            return "bt.1886"
        case nil:
            return ""
        }
    }

    private static func currentEDRHeadroom() -> Double {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let activeScene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
        let rawHeadroom = activeScene?.screen.potentialEDRHeadroom ?? 1.0
        return rawHeadroom.isFinite && rawHeadroom > 0 ? Double(rawHeadroom) : 1.0
    }
}

public struct KSPlayerSurfaceView: UIViewRepresentable {
    private let controller: KSPlayerController

    public init(controller: KSPlayerController) {
        self.controller = controller
    }

    public func makeUIView(context: Context) -> UIView {
        let host = UIView(frame: .zero)
        host.backgroundColor = .black
        host.isOpaque = true
        host.clipsToBounds = true
        host.isUserInteractionEnabled = false
        controller.attachHostView(host)
        return host
    }

    public func updateUIView(_ uiView: UIView, context: Context) {
        uiView.isUserInteractionEnabled = false
        controller.attachHostView(uiView)
    }
}

final class PacedPlayerOptions: KSOptions {
    weak var layer: KSPlayerLayer?
    var displayTime: CFTimeInterval?
    private var pacer = FramePacer()
    private let audioOnlyBackgroundLock = OSAllocatedUnfairLock(initialState: false)

    func setAudioOnlyBackground(_ enabled: Bool) {
        audioOnlyBackgroundLock.withLock { $0 = enabled }
    }

    var isAudioOnlyBackground: Bool {
        audioOnlyBackgroundLock.withLock { $0 }
    }

    override func playable(capacitys: [CapacityProtocol], isFirst: Bool, isSeek: Bool) -> LoadingState {
        if isAudioOnlyBackground {
            let nonVideo = capacitys.filter { $0.mediaType != .video }
            if !nonVideo.isEmpty {
                return super.playable(capacitys: nonVideo, isFirst: isFirst, isSeek: isSeek)
            }
        }
        return super.playable(capacitys: capacitys, isFirst: isFirst, isSeek: isSeek)
    }

    override func videoFrameMaxCount(fps: Float, naturalSize: CGSize, isLive: Bool) -> UInt8 {
        if isLive {
            return 4
        }
        // EXTERNAL(KSPlayer 2.3.4 / iOS Jetsam): KSOptions defaults to 16 decoded frames; cap 4K IOSurfaces (~25 MB each) to avoid Jetsam OOM.
        if naturalSize.width >= 3000 || naturalSize.height >= 2000 {
            return 8
        }
        if naturalSize.width >= 1800 || naturalSize.height >= 1000 {
            return 12
        }
        return super.videoFrameMaxCount(fps: fps, naturalSize: naturalSize, isLive: isLive)
    }

    override func videoClockSync(
        main: KSClock,
        nextVideoTime: TimeInterval,
        fps: Double,
        frameCount: Int
    ) -> (Double, ClockProcessType) {
        let (difference, action) = super.videoClockSync(
            main: main, nextVideoTime: nextVideoTime, fps: fps, frameCount: frameCount
        )
        guard layer?.player.playbackRate == 1, action == .next || action == .remain else {
            pacer = FramePacer()
            return (difference, action)
        }
        guard let display = pacer.shouldDisplay(
            pts: nextVideoTime, hostTime: displayTime ?? CACurrentMediaTime(), clockDifference: difference, fps: fps
        ) else { return (difference, action) }
        return (difference, display ? .next : .remain)
    }
}

@MainActor
private final class KSPlayerDelegateProxy: NSObject, KSPlayerLayerDelegate {
    weak var owner: KSPlayerController?
    let generation: UInt64

    init(owner: KSPlayerController, generation: UInt64) {
        self.owner = owner
        self.generation = generation
        super.init()
    }

    func player(layer: KSPlayerLayer, state: KSPlayerState) {
        owner?.handleStateChange(layer: layer, state: state, generation: generation)
    }

    func player(layer: KSPlayerLayer, currentTime: TimeInterval, totalTime: TimeInterval) {
        owner?.handleTimeUpdate(layer: layer, currentTime: currentTime, totalTime: totalTime, generation: generation)
    }

    func player(layer: KSPlayerLayer, finish error: Error?) {
        owner?.handleFinish(layer: layer, error: error, generation: generation)
    }

    func player(layer: KSPlayerLayer, bufferedCount: Int, consumeTime: TimeInterval) {
        owner?.handleBufferEvent(layer: layer, bufferedCount: bufferedCount, consumeTime: consumeTime, generation: generation)
    }
}

private struct PipPlaybackSnapshot: Sendable {
    var isPlaying: Bool = false
    var duration: Double = 0
    var backgroundPlayEnabled: Bool = true
}

private final class KSPictureInPictureDelegateProxy: NSObject,
    AVPictureInPictureControllerDelegate,
    AVPictureInPictureSampleBufferPlaybackDelegate,
    @unchecked Sendable
{
    private weak var owner: KSPlayerController?
    private let generation: UInt64
    private let snapshotLock = OSAllocatedUnfairLock(initialState: PipPlaybackSnapshot())

    init(owner: KSPlayerController, generation: UInt64) {
        self.owner = owner
        self.generation = generation
        super.init()
    }

    func updateSnapshot(isPlaying: Bool, duration: Double, backgroundPlayEnabled: Bool) {
        snapshotLock.withLock { state in
            state.isPlaying = isPlaying
            state.duration = duration.isFinite && duration > 0 ? duration : 0
            state.backgroundPlayEnabled = backgroundPlayEnabled
        }
    }

    func updateBackgroundPlayEnabled(_ enabled: Bool) {
        snapshotLock.withLock { state in
            state.backgroundPlayEnabled = enabled
        }
    }

    private func runOnMainActor(_ work: @escaping @MainActor (KSPlayerController, UInt64) -> Void) {
        let generation = self.generation
        if Thread.isMainThread {
            MainActor.assumeIsolated {
                guard let owner else { return }
                work(owner, generation)
            }
        } else {
            DispatchQueue.main.async { [weak owner] in
                MainActor.assumeIsolated {
                    guard let owner else { return }
                    work(owner, generation)
                }
            }
        }
    }

    func pictureInPictureControllerWillStartPictureInPicture(_ pictureInPictureController: AVPictureInPictureController) {
        runOnMainActor { owner, generation in
            owner.handlePipWillStart(generation: generation)
        }
    }

    func pictureInPictureControllerDidStartPictureInPicture(_ pictureInPictureController: AVPictureInPictureController) {
        runOnMainActor { owner, generation in
            owner.handlePipDidStart(generation: generation)
        }
    }

    func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        failedToStartPictureInPictureWithError error: Error
    ) {
        runOnMainActor { owner, generation in
            owner.handlePipFailedToStart(error: error, generation: generation)
        }
    }

    func pictureInPictureControllerWillStopPictureInPicture(_ pictureInPictureController: AVPictureInPictureController) {
        runOnMainActor { owner, generation in
            owner.handlePipWillStop(generation: generation)
        }
    }

    func pictureInPictureControllerDidStopPictureInPicture(_ pictureInPictureController: AVPictureInPictureController) {
        runOnMainActor { owner, generation in
            owner.handlePipDidStop(generation: generation)
        }
    }

    func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        restoreUserInterfaceForPictureInPictureStopWithCompletionHandler completionHandler: @escaping (Bool) -> Void
    ) {
        let generation = self.generation
        nonisolated(unsafe) let handler = completionHandler
        if Thread.isMainThread {
            MainActor.assumeIsolated {
                guard let owner else {
                    handler(false)
                    return
                }
                owner.handlePipRestoreUserInterface(generation: generation, completionHandler: handler)
            }
        } else {
            DispatchQueue.main.async { [weak owner] in
                MainActor.assumeIsolated {
                    guard let owner else {
                        handler(false)
                        return
                    }
                    owner.handlePipRestoreUserInterface(generation: generation, completionHandler: handler)
                }
            }
        }
    }

    func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        setPlaying playing: Bool
    ) {
        let generation = self.generation
        Task { @MainActor [weak owner] in
            owner?.handlePipSetPlaying(playing, generation: generation)
        }
    }

    func pictureInPictureControllerTimeRangeForPlayback(
        _ pictureInPictureController: AVPictureInPictureController
    ) -> CMTimeRange {
        let duration = snapshotLock.withLock { $0.duration }
        guard duration > 0 else {
            return CMTimeRange(start: .negativeInfinity, duration: .positiveInfinity)
        }
        return CMTimeRange(start: .zero, duration: CMTime(seconds: duration, preferredTimescale: 600))
    }

    func pictureInPictureControllerIsPlaybackPaused(
        _ pictureInPictureController: AVPictureInPictureController
    ) -> Bool {
        let isPlaying = snapshotLock.withLock { $0.isPlaying }
        return !isPlaying
    }

    func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        didTransitionToRenderSize newRenderSize: CMVideoDimensions
    ) {}

    func pictureInPictureController(
        _ pictureInPictureController: AVPictureInPictureController,
        skipByInterval skipInterval: CMTime,
        completion completionHandler: @escaping () -> Void
    ) {
        let generation = self.generation
        let delta = skipInterval.seconds
        nonisolated(unsafe) let handler = completionHandler
        Task { @MainActor [weak owner] in
            guard let owner else {
                handler()
                return
            }
            owner.handlePipSkip(by: delta, generation: generation) {
                handler()
            }
        }
    }

    func pictureInPictureControllerShouldProhibitBackgroundAudioPlayback(
        _ pictureInPictureController: AVPictureInPictureController
    ) -> Bool {
        let enabled = snapshotLock.withLock { $0.backgroundPlayEnabled }
        return BackgroundPlaybackPolicy.shouldProhibitBackgroundAudioPlayback(
            backgroundPlayEnabled: enabled
        )
    }
}

private struct SubtitleTrackMetadata {
    let title: String
    let language: String
    let codec: String
    let isExternal: Bool
}

private final class KSSystemHooksToken: @unchecked Sendable {
    var routeObserver: NSObjectProtocol?
    var didEnterBackgroundObserver: NSObjectProtocol?
    var willEnterForegroundObserver: NSObjectProtocol?
    var didBecomeActiveObserver: NSObjectProtocol?
    var sceneDidEnterBackgroundObserver: NSObjectProtocol?
    var sceneWillEnterForegroundObserver: NSObjectProtocol?
    var sceneDidActivateObserver: NSObjectProtocol?

    func removeAll() {
        let observers = [
            routeObserver,
            didEnterBackgroundObserver,
            willEnterForegroundObserver,
            didBecomeActiveObserver,
            sceneDidEnterBackgroundObserver,
            sceneWillEnterForegroundObserver,
            sceneDidActivateObserver
        ]
        routeObserver = nil
        didEnterBackgroundObserver = nil
        willEnterForegroundObserver = nil
        didBecomeActiveObserver = nil
        sceneDidEnterBackgroundObserver = nil
        sceneWillEnterForegroundObserver = nil
        sceneDidActivateObserver = nil
        for observer in observers.compactMap({ $0 }) {
            NotificationCenter.default.removeObserver(observer)
        }
    }

    deinit {
        let observers = [
            routeObserver,
            didEnterBackgroundObserver,
            willEnterForegroundObserver,
            didBecomeActiveObserver,
            sceneDidEnterBackgroundObserver,
            sceneWillEnterForegroundObserver,
            sceneDidActivateObserver
        ].compactMap { $0 }
        guard !observers.isEmpty else { return }
        nonisolated(unsafe) let tokens = observers
        DispatchQueue.main.async {
            for token in tokens {
                NotificationCenter.default.removeObserver(token)
            }
        }
    }
}
