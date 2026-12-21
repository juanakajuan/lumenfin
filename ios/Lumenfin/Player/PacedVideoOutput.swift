import AVFoundation
@preconcurrency import KSPlayer
import UIKit

final class PacedVideoOutput: UIView, @preconcurrency VideoOutput, @preconcurrency OutputRenderSourceDelegate, @preconcurrency DisplayLayerDelegate {
    private let renderer: MetalPlayView
    private var displayLink: CADisplayLink?
    private var sourceFPS: Float = 0
    private var readingPreview = false

    weak var renderSource: OutputRenderSourceDelegate?
    weak var displayLayerDelegate: DisplayLayerDelegate?
    var onDisplayLayerChanged: (@MainActor (AVSampleBufferDisplayLayer) -> Void)?
    var options: KSOptions {
        get { renderer.options }
        set { renderer.options = newValue }
    }
    var displayLayer: AVSampleBufferDisplayLayer { renderer.displayLayer }
    var pixelBuffer: PixelBufferProtocol? { renderer.pixelBuffer }
    override var contentMode: UIView.ContentMode {
        didSet { renderer.contentMode = contentMode }
    }

    init(options: KSOptions) {
        renderer = MetalPlayView(options: options)
        super.init(frame: .zero)
        renderer.frame = bounds
        renderer.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        renderer.renderSource = self
        renderer.displayLayerDelegate = self
        addSubview(renderer)
    }

    func change(displayLayer: AVSampleBufferDisplayLayer) {
        onDisplayLayerChanged?(displayLayer)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        updateRefreshRate()
    }

    private func updateRefreshRate() {
        guard let displayLink, let screen = window?.windowScene?.screen else { return }
        let rate = FramePacer.preferredRefreshRate(
            sourceFPS: Double(sourceFPS), maximum: screen.maximumFramesPerSecond
        )
        displayLink.preferredFrameRateRange = rate.map {
            CAFrameRateRange(minimum: 60, maximum: Float($0), preferred: Float($0))
        } ?? .default
    }

    func play() {
        guard displayLink == nil else { return }
        // EXTERNAL(KSPlayer 2.3.4 MetalPlayView): private displayLink stays paused; drive renderer.readNextFrame() once per display update.
        let link = CADisplayLink(target: self, selector: #selector(drawFrame))
        displayLink = link
        updateRefreshRate()
        link.add(to: .main, forMode: .common)
    }

    func pause() {
        displayLink?.invalidate()
        displayLink = nil
    }

    nonisolated func invalidate() {
        Task { @MainActor in
            pause()
            renderer.invalidate()
        }
    }

    func flush() { renderer.flush() }

    func readNextFrame() {
        readingPreview = true
        renderer.readNextFrame()
        readingPreview = false
    }

    @objc private func drawFrame(_ link: CADisplayLink) {
        let paced = options as? PacedPlayerOptions
        paced?.displayTime = link.targetTimestamp
        renderer.readNextFrame()
        paced?.displayTime = nil
    }

    func getVideoOutputRender(force: Bool) -> VideoVTBFrame? {
        // EXTERNAL(KSPlayer 2.3.4 MetalPlayView): readNextFrame() forces draw(force: true); gate force on readingPreview so timed draws keep audio sync.
        guard let frame = renderSource?.getVideoOutputRender(force: force && readingPreview) else { return nil }
        if sourceFPS != frame.fps {
            sourceFPS = frame.fps
            updateRefreshRate()
        }
        return frame
    }

    func setVideo(time: CMTime, position: Int64) { renderSource?.setVideo(time: time, position: position) }
    func getAudioOutputRender() -> AudioFrame? { renderSource?.getAudioOutputRender() }
    func setAudio(time: CMTime, position: Int64) { renderSource?.setAudio(time: time, position: position) }
}
