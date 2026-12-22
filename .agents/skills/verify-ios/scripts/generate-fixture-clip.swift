#!/usr/bin/env swift
import AVFoundation
import CoreGraphics
import CoreText
import Foundation

let args = CommandLine.arguments
guard args.count >= 2 else {
    fputs("usage: generate-fixture-clip.swift <output.mp4> [duration_seconds]\n", stderr)
    exit(2)
}

let outURL = URL(fileURLWithPath: args[1])
let durationSec = max(2, Int(args.count >= 3 ? args[2] : "12") ?? 12)
try? FileManager.default.removeItem(at: outURL)
try FileManager.default.createDirectory(
    at: outURL.deletingLastPathComponent(),
    withIntermediateDirectories: true
)

let width = 1280
let height = 720
let fps: Int32 = 24
let totalFrames = Int(fps) * durationSec

let writer = try AVAssetWriter(outputURL: outURL, fileType: .mp4)
let videoSettings: [String: Any] = [
    AVVideoCodecKey: AVVideoCodecType.h264,
    AVVideoWidthKey: width,
    AVVideoHeightKey: height,
    AVVideoCompressionPropertiesKey: [
        AVVideoAverageBitRateKey: 1_500_000,
        AVVideoMaxKeyFrameIntervalKey: 24,
    ],
]
let videoInput = AVAssetWriterInput(mediaType: .video, outputSettings: videoSettings)
videoInput.expectsMediaDataInRealTime = false
let adaptor = AVAssetWriterInputPixelBufferAdaptor(
    assetWriterInput: videoInput,
    sourcePixelBufferAttributes: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
        kCVPixelBufferWidthKey as String: width,
        kCVPixelBufferHeightKey as String: height,
    ]
)

let audioSettings: [String: Any] = [
    AVFormatIDKey: kAudioFormatMPEG4AAC,
    AVSampleRateKey: 48_000,
    AVNumberOfChannelsKey: 2,
    AVEncoderBitRateKey: 128_000,
]
let audioInput = AVAssetWriterInput(mediaType: .audio, outputSettings: audioSettings)
audioInput.expectsMediaDataInRealTime = false

writer.add(videoInput)
writer.add(audioInput)
guard writer.startWriting() else {
    fputs("error: failed to start AVAssetWriter: \(writer.error?.localizedDescription ?? "unknown")\n", stderr)
    exit(1)
}
writer.startSession(atSourceTime: .zero)

let colorSpace = CGColorSpaceCreateDeviceRGB()
let bars: [(CGFloat, CGFloat, CGFloat)] = [
    (0.85, 0.85, 0.85), (0.85, 0.85, 0.15), (0.15, 0.85, 0.85),
    (0.15, 0.85, 0.15), (0.85, 0.15, 0.85), (0.85, 0.15, 0.15), (0.15, 0.15, 0.85),
]
let font = CTFontCreateWithName("Helvetica-Bold" as CFString, 104, nil)

let sampleRate = 48_000
let samplesPerFrame = sampleRate / Int(fps)
var asbd = AudioStreamBasicDescription(
    mSampleRate: Double(sampleRate),
    mFormatID: kAudioFormatLinearPCM,
    mFormatFlags: kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
    mBytesPerPacket: 4,
    mFramesPerPacket: 1,
    mBytesPerFrame: 4,
    mChannelsPerFrame: 2,
    mBitsPerChannel: 16,
    mReserved: 0
)
var formatDesc: CMAudioFormatDescription?
CMAudioFormatDescriptionCreate(
    allocator: nil,
    asbd: &asbd,
    layoutSize: 0,
    layout: nil,
    magicCookieSize: 0,
    magicCookie: nil,
    extensions: nil,
    formatDescriptionOut: &formatDesc
)

let group = DispatchGroup()
let videoQueue = DispatchQueue(label: "lumenfin.fixture.video")
let audioQueue = DispatchQueue(label: "lumenfin.fixture.audio")

group.enter()
var frameIndex = 0
videoInput.requestMediaDataWhenReady(on: videoQueue) {
    while videoInput.isReadyForMoreMediaData {
        if frameIndex >= totalFrames {
            videoInput.markAsFinished()
            group.leave()
            return
        }
        let i = frameIndex
        frameIndex += 1
        var pb: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, adaptor.pixelBufferPool!, &pb)
        guard let pixelBuffer = pb else { continue }
        CVPixelBufferLockBaseAddress(pixelBuffer, [])
        if let ctx = CGContext(
            data: CVPixelBufferGetBaseAddress(pixelBuffer),
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: CVPixelBufferGetBytesPerRow(pixelBuffer),
            space: colorSpace,
            bitmapInfo: CGBitmapInfo.byteOrder32Little.rawValue | CGImageAlphaInfo.premultipliedFirst.rawValue
        ) {
            let barW = CGFloat(width) / CGFloat(bars.count)
            for (idx, c) in bars.enumerated() {
                ctx.setFillColor(red: c.0, green: c.1, blue: c.2, alpha: 1.0)
                ctx.fill(CGRect(x: CGFloat(idx) * barW, y: 0, width: barW + 1, height: CGFloat(height)))
            }
            let sweepX = CGFloat(i % (Int(fps) * 4)) / CGFloat(Int(fps) * 4) * CGFloat(width)
            ctx.setFillColor(red: 1, green: 1, blue: 1, alpha: 0.9)
            ctx.fill(CGRect(x: sweepX, y: 0, width: 24, height: CGFloat(height)))
            ctx.setFillColor(red: 0.05, green: 0.05, blue: 0.08, alpha: 0.85)
            ctx.fill(CGRect(x: 330, y: 240, width: 620, height: 240))
            let sec = i / Int(fps)
            let frm = i % Int(fps)
            let text = String(format: "%02d:%02d.%02d", sec / 60, sec % 60, frm)
            let attrs: [NSAttributedString.Key: Any] = [
                kCTFontAttributeName as NSAttributedString.Key: font,
                kCTForegroundColorAttributeName as NSAttributedString.Key: CGColor(red: 1, green: 1, blue: 1, alpha: 1),
            ]
            let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: attrs))
            ctx.textPosition = CGPoint(x: 410, y: 325)
            CTLineDraw(line, ctx)
        }
        CVPixelBufferUnlockBaseAddress(pixelBuffer, [])
        adaptor.append(pixelBuffer, withPresentationTime: CMTime(value: CMTimeValue(i), timescale: fps))
    }
}

group.enter()
var sampleOffset = 0
let totalSamples = sampleRate * durationSec
audioInput.requestMediaDataWhenReady(on: audioQueue) {
    while audioInput.isReadyForMoreMediaData {
        if sampleOffset >= totalSamples {
            audioInput.markAsFinished()
            group.leave()
            return
        }
        let count = min(samplesPerFrame, totalSamples - sampleOffset)
        let dataSize = count * 4
        var blockBuffer: CMBlockBuffer?
        CMBlockBufferCreateWithMemoryBlock(
            allocator: nil,
            memoryBlock: nil,
            blockLength: dataSize,
            blockAllocator: nil,
            customBlockSource: nil,
            offsetToData: 0,
            dataLength: dataSize,
            flags: 0,
            blockBufferOut: &blockBuffer
        )
        var pcm = [Int16](repeating: 0, count: count * 2)
        for n in 0..<count {
            let t = Double(sampleOffset + n) / Double(sampleRate)
            let val = Int16(sin(2.0 * .pi * 440.0 * t) * 4000.0)
            pcm[n * 2] = val
            pcm[n * 2 + 1] = val
        }
        pcm.withUnsafeBytes { raw in
            _ = CMBlockBufferReplaceDataBytes(
                with: raw.baseAddress!,
                blockBuffer: blockBuffer!,
                offsetIntoDestination: 0,
                dataLength: dataSize
            )
        }
        var sampleBuffer: CMSampleBuffer?
        let pts = CMTime(value: CMTimeValue(sampleOffset), timescale: CMTimeScale(sampleRate))
        CMAudioSampleBufferCreateReadyWithPacketDescriptions(
            allocator: nil,
            dataBuffer: blockBuffer!,
            formatDescription: formatDesc!,
            sampleCount: count,
            presentationTimeStamp: pts,
            packetDescriptions: nil,
            sampleBufferOut: &sampleBuffer
        )
        if let sb = sampleBuffer {
            audioInput.append(sb)
        }
        sampleOffset += count
    }
}

group.wait()
let sem = DispatchSemaphore(value: 0)
writer.finishWriting { sem.signal() }
sem.wait()
guard writer.status == .completed else {
    fputs("error: AVAssetWriter failed: \(writer.error?.localizedDescription ?? "unknown")\n", stderr)
    exit(1)
}
print(outURL.path)
