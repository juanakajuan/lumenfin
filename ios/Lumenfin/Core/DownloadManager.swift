import Foundation
import Observation

public enum DownloadKind: String, Codable, Hashable, Sendable {
    case video
    case subtitle

    public var label: String {
        switch self {
        case .video:
            return "Video"
        case .subtitle:
            return "Subtitle"
        }
    }
}

public enum DownloadStatus: Codable, Hashable, Sendable {
    case inProgress
    case completed
    case failed(String)
    case cancelled

    public var isInProgress: Bool {
        if case .inProgress = self {
            return true
        }
        return false
    }

    public var isCompleted: Bool {
        if case .completed = self {
            return true
        }
        return false
    }

    public var isFailed: Bool {
        if case .failed = self {
            return true
        }
        return false
    }

    public var isCancelled: Bool {
        if case .cancelled = self {
            return true
        }
        return false
    }

    public var failureMessage: String? {
        if case .failed(let message) = self {
            return message
        }
        return nil
    }
}

public enum DownloadFilter: String, CaseIterable, Identifiable, Sendable {
    case all
    case inProgress
    case completed

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .all:
            return "All"
        case .inProgress:
            return "Active"
        case .completed:
            return "Completed"
        }
    }

    public func matches(_ item: DownloadItem) -> Bool {
        switch self {
        case .all:
            return true
        case .inProgress:
            return item.status.isInProgress
        case .completed:
            return item.status.isCompleted
        }
    }
}

public enum DownloadByteFormatter: Sendable {
    public static func format(_ bytes: Int64) -> String {
        let clamped = max(bytes, 0)
        let kb: Double = 1024
        let mb = kb * 1024
        let gb = mb * 1024
        let value = Double(clamped)
        if value >= gb {
            return String(format: "%.2f GB", value / gb)
        } else if value >= mb {
            let megabytes = value / mb
            if megabytes >= 100 {
                return String(format: "%.0f MB", megabytes)
            }
            return String(format: "%.1f MB", megabytes)
        } else if value >= kb {
            return String(format: "%.0f KB", value / kb)
        } else {
            return "\(clamped) B"
        }
    }
}

public struct DownloadItem: Codable, Hashable, Identifiable, Sendable {
    public let id: String
    public let kind: DownloadKind
    public let title: String
    public let metaId: String
    public let metaKind: String
    public let videoId: String
    public let season: Int?
    public let episode: Int?
    public let posterURL: URL?
    public let sourceURL: URL
    public let headers: [String: String]
    public var relativeFileName: String
    public var bytesDownloaded: Int64
    public var totalBytes: Int64?
    public var status: DownloadStatus
    public let createdAtMs: Int64

    public init(
        id: String,
        kind: DownloadKind,
        title: String,
        metaId: String = "",
        metaKind: String = "movie",
        videoId: String = "",
        season: Int? = nil,
        episode: Int? = nil,
        posterURL: URL? = nil,
        sourceURL: URL,
        headers: [String: String] = [:],
        relativeFileName: String,
        bytesDownloaded: Int64 = 0,
        totalBytes: Int64? = nil,
        status: DownloadStatus = .inProgress,
        createdAtMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) {
        self.id = id
        self.kind = kind
        self.title = title
        self.metaId = metaId
        self.metaKind = metaKind
        self.videoId = videoId
        self.season = season
        self.episode = episode
        self.posterURL = posterURL
        self.sourceURL = sourceURL
        self.headers = headers
        self.relativeFileName = relativeFileName
        self.bytesDownloaded = bytesDownloaded
        self.totalBytes = totalBytes
        self.status = status
        self.createdAtMs = createdAtMs
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case kind
        case title
        case metaId
        case metaKind
        case videoId
        case season
        case episode
        case posterURL
        case sourceURL
        case headers
        case relativeFileName
        case bytesDownloaded
        case totalBytes
        case status
        case createdAtMs
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try container.decode(String.self, forKey: .id)
        self.kind = try container.decodeIfPresent(DownloadKind.self, forKey: .kind) ?? .video
        self.title = try container.decode(String.self, forKey: .title)
        self.metaId = try container.decodeIfPresent(String.self, forKey: .metaId) ?? ""
        self.metaKind = try container.decodeIfPresent(String.self, forKey: .metaKind) ?? "movie"
        self.videoId = try container.decodeIfPresent(String.self, forKey: .videoId) ?? ""
        self.season = try container.decodeIfPresent(Int.self, forKey: .season)
        self.episode = try container.decodeIfPresent(Int.self, forKey: .episode)
        self.posterURL = try container.decodeIfPresent(URL.self, forKey: .posterURL)
        self.sourceURL = try container.decode(URL.self, forKey: .sourceURL)
        self.headers = try container.decodeIfPresent([String: String].self, forKey: .headers) ?? [:]
        self.relativeFileName = try container.decode(String.self, forKey: .relativeFileName)
        self.bytesDownloaded = try container.decodeIfPresent(Int64.self, forKey: .bytesDownloaded) ?? 0
        self.totalBytes = try container.decodeIfPresent(Int64.self, forKey: .totalBytes)
        self.status = try container.decodeIfPresent(DownloadStatus.self, forKey: .status) ?? .inProgress
        self.createdAtMs = try container.decodeIfPresent(Int64.self, forKey: .createdAtMs) ?? 0
    }

    public var progressFraction: Double? {
        guard let totalBytes, totalBytes > 0 else {
            return nil
        }
        let raw = Double(max(bytesDownloaded, 0)) / Double(totalBytes)
        return min(max(raw, 0.0), 1.0)
    }

    public func matchesQuery(_ query: String) -> Bool {
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if trimmed.isEmpty {
            return true
        }
        if title.lowercased().contains(trimmed)
            || kind.label.lowercased().contains(trimmed)
            || relativeFileName.lowercased().contains(trimmed)
        {
            return true
        }
        if let season, let episode, season > 0 || episode > 0 {
            let episodeCode = String(format: "s%02de%02d", season, episode)
            if episodeCode.contains(trimmed) {
                return true
            }
        }
        return false
    }

    public var formattedSizeSummary: String {
        if status.isCompleted {
            if bytesDownloaded > 0 {
                return DownloadByteFormatter.format(bytesDownloaded)
            }
            if let totalBytes, totalBytes > 0 {
                return DownloadByteFormatter.format(totalBytes)
            }
            return "0 B"
        }
        if let totalBytes, totalBytes > 0 {
            return "\(DownloadByteFormatter.format(bytesDownloaded)) / \(DownloadByteFormatter.format(totalBytes))"
        }
        if bytesDownloaded > 0 {
            return DownloadByteFormatter.format(bytesDownloaded)
        }
        return "0 B"
    }

    public func asMediaMeta() -> MediaMeta {
        let videos: [VideoEpisode] = asEpisode().map { [$0] } ?? []
        return MediaMeta(
            id: metaId.isEmpty ? id : metaId,
            kind: metaKind.isEmpty ? "movie" : metaKind,
            name: title,
            poster: posterURL,
            videos: videos,
            defaultVideo: videoId.isEmpty ? nil : videoId
        )
    }

    public func asEpisode() -> VideoEpisode? {
        if let season, let episode {
            return VideoEpisode(
                id: videoId.isEmpty ? metaId : videoId,
                title: title,
                season: season,
                episode: episode,
                thumbnail: posterURL
            )
        }
        if let season {
            return VideoEpisode(
                id: videoId.isEmpty ? metaId : videoId,
                title: title,
                season: season,
                episode: 0,
                thumbnail: posterURL
            )
        }
        if let episode {
            return VideoEpisode(
                id: videoId.isEmpty ? metaId : videoId,
                title: title,
                season: 0,
                episode: episode,
                thumbnail: posterURL
            )
        }
        if metaKind == "series", !videoId.isEmpty, videoId != metaId {
            let parsed = WatchHistoryEntry.parseSeasonEpisode(from: videoId, metaId: metaId)
            return VideoEpisode(
                id: videoId,
                title: title,
                season: parsed?.season ?? 0,
                episode: parsed?.episode ?? 0,
                thumbnail: posterURL
            )
        }
        return nil
    }

    public func localStreamSource(in directory: URL) -> StreamSource? {
        guard kind == .video, status.isCompleted, !relativeFileName.isEmpty else {
            return nil
        }
        let localURL = directory.appendingPathComponent(relativeFileName, isDirectory: false)
        guard localURL.isFileURL, FileManager.default.fileExists(atPath: localURL.path) else {
            return nil
        }
        return StreamSource(
            id: "offline::\(id)",
            addonName: "Offline",
            name: "Downloaded",
            description: formattedSizeSummary,
            label: "Offline · \(title)",
            url: localURL,
            external: false,
            headers: [:],
            subtitles: []
        )
    }
}

public enum DownloadFilenameSanitizer: Sendable {
    private static let maxBaseLength = 80
    private static let maxBaseUTF8Bytes = 200
    private static let forbiddenCharacters: Set<Character> = [
        "/", "\\", ":", "*", "?", "\"", "<", ">", "|",
    ]

    public static func sanitizeBaseName(_ raw: String, maxLength: Int = 80) -> String {
        let cap = max(maxLength, 1)
        var output = ""
        var previousWasSpace = false
        for character in raw {
            let isControl = character.unicodeScalars.contains {
                CharacterSet.controlCharacters.contains($0)
            }
            let safe: Character = (isControl || forbiddenCharacters.contains(character)) ? " " : character
            if safe.isWhitespace {
                if !previousWasSpace && !output.isEmpty {
                    if output.count >= cap || output.utf8.count + 1 > maxBaseUTF8Bytes {
                        break
                    }
                    output.append(" ")
                    previousWasSpace = true
                }
            } else {
                let charBytes = String(safe).utf8.count
                if output.count >= cap || output.utf8.count + charBytes > maxBaseUTF8Bytes {
                    break
                }
                output.append(safe)
                previousWasSpace = false
            }
        }
        let trimmed = output
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .trimmingCharacters(in: CharacterSet(charactersIn: "."))
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "lumenfin-media" : trimmed
    }

    public static func inferExtension(from sourceURL: URL, kind: DownloadKind) -> String {
        let rawExt = sourceURL.pathExtension.lowercased()
        switch kind {
        case .video:
            switch rawExt {
            case "mkv":
                return "mkv"
            case "mp4", "m4v":
                return "mp4"
            case "webm":
                return "webm"
            case "mov":
                return "mov"
            case "avi":
                return "avi"
            case "ts", "m2ts":
                return "ts"
            default:
                return "mp4"
            }
        case .subtitle:
            switch rawExt {
            case "vtt":
                return "vtt"
            case "srt":
                return "srt"
            case "ass":
                return "ass"
            case "ssa":
                return "ssa"
            default:
                return "srt"
            }
        }
    }

    public static func sanitizedFilename(
        title: String,
        sourceURL: URL,
        kind: DownloadKind,
        id: String
    ) -> String {
        let baseName = sanitizeBaseName(title, maxLength: maxBaseLength)
        let ext = inferExtension(from: sourceURL, kind: kind)
        let cleanId = id.lowercased().filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
        let suffix = cleanId.isEmpty ? "00000000" : String(cleanId.prefix(8))
        return "\(baseName)-\(suffix).\(ext)"
    }
}

final class DownloadSessionDelegate: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private struct TaskTarget {
        let downloadId: String
        let destinationURL: URL
    }

    private struct ProgressCheckpoint {
        var lastUptime: TimeInterval
        var lastBytes: Int64
    }

    private static let progressMinInterval: TimeInterval = 0.2
    private static let progressMinDeltaBytes: Int64 = 512 * 1024

    private let lock = NSLock()
    private weak var manager: DownloadManager?
    private var targets: [Int: TaskTarget] = [:]
    private var progressCheckpoints: [Int: ProgressCheckpoint] = [:]
    private var finishedTaskIdentifiers: Set<Int> = []

    func attach(manager: DownloadManager) {
        lock.lock()
        self.manager = manager
        lock.unlock()
    }

    func register(taskIdentifier: Int, downloadId: String, destinationURL: URL) {
        lock.lock()
        targets[taskIdentifier] = TaskTarget(downloadId: downloadId, destinationURL: destinationURL)
        progressCheckpoints.removeValue(forKey: taskIdentifier)
        finishedTaskIdentifiers.remove(taskIdentifier)
        lock.unlock()
    }

    func unregister(taskIdentifier: Int) {
        lock.lock()
        targets.removeValue(forKey: taskIdentifier)
        progressCheckpoints.removeValue(forKey: taskIdentifier)
        finishedTaskIdentifiers.remove(taskIdentifier)
        lock.unlock()
    }

    func unregisterAll() {
        lock.lock()
        targets.removeAll()
        progressCheckpoints.removeAll()
        finishedTaskIdentifiers.removeAll()
        lock.unlock()
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didWriteData bytesWritten: Int64,
        totalBytesWritten: Int64,
        totalBytesExpectedToWrite: Int64
    ) {
        let taskId = downloadTask.taskIdentifier
        let now = ProcessInfo.processInfo.systemUptime
        let expectedTotal: Int64? = totalBytesExpectedToWrite > 0 ? totalBytesExpectedToWrite : nil

        lock.lock()
        guard let target = targets[taskId], let manager = self.manager else {
            lock.unlock()
            return
        }
        let isComplete = expectedTotal.map { totalBytesWritten >= $0 } ?? false
        let shouldReport: Bool
        if let checkpoint = progressCheckpoints[taskId] {
            let elapsed = now - checkpoint.lastUptime
            let delta = totalBytesWritten - checkpoint.lastBytes
            shouldReport = isComplete
                || elapsed >= Self.progressMinInterval
                || delta >= Self.progressMinDeltaBytes
        } else {
            shouldReport = true
        }
        if shouldReport {
            progressCheckpoints[taskId] = ProgressCheckpoint(
                lastUptime: now,
                lastBytes: totalBytesWritten
            )
        }
        lock.unlock()

        guard shouldReport else {
            return
        }
        let downloadId = target.downloadId
        Task { @MainActor [weak manager] in
            manager?.handleProgress(
                id: downloadId,
                taskIdentifier: taskId,
                bytesDownloaded: totalBytesWritten,
                totalBytes: expectedTotal
            )
        }
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didFinishDownloadingTo location: URL
    ) {
        let taskId = downloadTask.taskIdentifier
        lock.lock()
        guard let target = targets[taskId], let manager = self.manager else {
            lock.unlock()
            return
        }
        finishedTaskIdentifiers.insert(taskId)
        lock.unlock()

        let downloadId = target.downloadId

        if let httpResponse = downloadTask.response as? HTTPURLResponse,
           !(200...299).contains(httpResponse.statusCode)
        {
            let statusCode = httpResponse.statusCode
            Task { @MainActor [weak manager] in
                manager?.handleFailure(
                    id: downloadId,
                    taskIdentifier: taskId,
                    message: "Server returned HTTP \(statusCode)."
                )
            }
            return
        }

        do {
            let fileManager = FileManager.default
            let parentDirectory = target.destinationURL.deletingLastPathComponent()
            try fileManager.createDirectory(at: parentDirectory, withIntermediateDirectories: true)
            let stagingURL = parentDirectory.appendingPathComponent(
                ".\(UUID().uuidString).part",
                isDirectory: false
            )
            do {
                try fileManager.moveItem(at: location, to: stagingURL)
                if fileManager.fileExists(atPath: target.destinationURL.path) {
                    _ = try fileManager.replaceItemAt(
                        target.destinationURL,
                        withItemAt: stagingURL
                    )
                } else {
                    try fileManager.moveItem(at: stagingURL, to: target.destinationURL)
                }
            } catch {
                try? fileManager.removeItem(at: stagingURL)
                throw error
            }

            let attributes = try? fileManager.attributesOfItem(atPath: target.destinationURL.path)
            let diskSize = (attributes?[.size] as? NSNumber)?.int64Value
            let finalBytes = diskSize ?? max(downloadTask.countOfBytesReceived, 0)

            Task { @MainActor [weak manager] in
                manager?.handleCompletion(
                    id: downloadId,
                    taskIdentifier: taskId,
                    bytesDownloaded: finalBytes
                )
            }
        } catch {
            let message = "Could not finalize download: \(error.localizedDescription)"
            Task { @MainActor [weak manager] in
                manager?.handleFailure(
                    id: downloadId,
                    taskIdentifier: taskId,
                    message: message
                )
            }
        }
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didCompleteWithError error: (any Error)?
    ) {
        let taskId = task.taskIdentifier
        lock.lock()
        let target = targets.removeValue(forKey: taskId)
        progressCheckpoints.removeValue(forKey: taskId)
        let alreadyFinished = finishedTaskIdentifiers.remove(taskId) != nil
        let manager = self.manager
        lock.unlock()

        guard let target, let manager else {
            return
        }
        let downloadId = target.downloadId

        if let error {
            let nsError = error as NSError
            if nsError.domain == NSURLErrorDomain && nsError.code == NSURLErrorCancelled {
                Task { @MainActor [weak manager] in
                    manager?.handleCancellation(id: downloadId, taskIdentifier: taskId)
                }
            } else {
                let message = error.localizedDescription
                Task { @MainActor [weak manager] in
                    manager?.handleFailure(
                        id: downloadId,
                        taskIdentifier: taskId,
                        message: message
                    )
                }
            }
            return
        }

        if !alreadyFinished {
            Task { @MainActor [weak manager] in
                manager?.handleFailure(
                    id: downloadId,
                    taskIdentifier: taskId,
                    message: "Download finished without saving a file."
                )
            }
        }
    }
}

@MainActor
@Observable
public final class DownloadManager {
    public private(set) var items: [DownloadItem] = []
    public let downloadsDirectory: URL

    @ObservationIgnored private let persistenceURL: URL
    @ObservationIgnored private let session: URLSession
    @ObservationIgnored private let sessionDelegate: DownloadSessionDelegate
    @ObservationIgnored private var activeTasks: [String: URLSessionDownloadTask] = [:]
    @ObservationIgnored private var activeTaskIdentifiers: [String: Int] = [:]

    public convenience init(directory: URL? = nil, persistenceURL: URL? = nil) {
        let config = URLSessionConfiguration.default
        config.timeoutIntervalForRequest = 30
        config.timeoutIntervalForResource = 6 * 60 * 60
        self.init(
            directory: directory,
            persistenceURL: persistenceURL,
            sessionConfiguration: config
        )
    }

    internal init(
        directory: URL?,
        persistenceURL: URL?,
        sessionConfiguration: URLSessionConfiguration
    ) {
        let resolvedDirectory = directory ?? Self.defaultDownloadsDirectory()
        let resolvedPersistence = persistenceURL ?? Self.defaultPersistenceURL()
        self.downloadsDirectory = resolvedDirectory
        self.persistenceURL = resolvedPersistence

        let delegate = DownloadSessionDelegate()
        self.sessionDelegate = delegate
        self.session = URLSession(
            configuration: sessionConfiguration,
            delegate: delegate,
            delegateQueue: nil
        )

        delegate.attach(manager: self)
        try? FileManager.default.createDirectory(
            at: resolvedDirectory,
            withIntermediateDirectories: true
        )
        loadPersistedItems()
    }

    deinit {
        session.invalidateAndCancel()
    }

    public var activeCount: Int {
        items.filter(\.status.isInProgress).count
    }

    public var completedCount: Int {
        items.filter(\.status.isCompleted).count
    }

    @discardableResult
    public func startVideoDownload(
        meta: MediaMeta,
        episode: VideoEpisode?,
        stream: StreamSource
    ) -> DownloadItem? {
        guard Self.isSupportedDownloadURL(stream.url) else {
            return nil
        }
        if let existing = items.first(where: { $0.sourceURL == stream.url && $0.status.isInProgress }) {
            return existing
        }

        let title = Self.displayTitle(meta: meta, episode: episode)
        let id = UUID().uuidString
        let relativeFileName = DownloadFilenameSanitizer.sanitizedFilename(
            title: title,
            sourceURL: stream.url,
            kind: .video,
            id: id
        )
        let item = DownloadItem(
            id: id,
            kind: .video,
            title: title,
            metaId: meta.id,
            metaKind: meta.kind,
            videoId: episode?.id ?? meta.primaryVideoId,
            season: episode?.season,
            episode: episode?.episode,
            posterURL: meta.poster ?? episode?.thumbnail,
            sourceURL: stream.url,
            headers: stream.headers,
            relativeFileName: relativeFileName,
            bytesDownloaded: 0,
            totalBytes: nil,
            status: .inProgress,
            createdAtMs: Int64(Date().timeIntervalSince1970 * 1000)
        )

        items.insert(item, at: 0)
        persistItems()
        launchTask(for: item)
        return item
    }

    @discardableResult
    public func startSubtitleDownload(
        meta: MediaMeta,
        episode: VideoEpisode?,
        subtitle: SubtitleTrack
    ) -> DownloadItem? {
        guard Self.isSupportedDownloadURL(subtitle.url) else {
            return nil
        }
        if let existing = items.first(where: { $0.sourceURL == subtitle.url && $0.status.isInProgress }) {
            return existing
        }

        let baseTitle = Self.displayTitle(meta: meta, episode: episode)
        let trimmedLang = subtitle.lang.trimmingCharacters(in: .whitespacesAndNewlines)
        let title = trimmedLang.isEmpty ? baseTitle : "\(baseTitle) (\(trimmedLang))"
        let id = UUID().uuidString
        let relativeFileName = DownloadFilenameSanitizer.sanitizedFilename(
            title: title,
            sourceURL: subtitle.url,
            kind: .subtitle,
            id: id
        )
        let item = DownloadItem(
            id: id,
            kind: .subtitle,
            title: title,
            metaId: meta.id,
            metaKind: meta.kind,
            videoId: episode?.id ?? meta.primaryVideoId,
            season: episode?.season,
            episode: episode?.episode,
            posterURL: meta.poster ?? episode?.thumbnail,
            sourceURL: subtitle.url,
            headers: [:],
            relativeFileName: relativeFileName,
            bytesDownloaded: 0,
            totalBytes: nil,
            status: .inProgress,
            createdAtMs: Int64(Date().timeIntervalSince1970 * 1000)
        )

        items.insert(item, at: 0)
        persistItems()
        launchTask(for: item)
        return item
    }

    public func cancelDownload(id: String) {
        if let task = activeTasks.removeValue(forKey: id) {
            sessionDelegate.unregister(taskIdentifier: task.taskIdentifier)
            task.cancel()
        }
        activeTaskIdentifiers.removeValue(forKey: id)

        guard let index = items.firstIndex(where: { $0.id == id }) else {
            return
        }
        if items[index].status.isInProgress {
            items[index].status = .cancelled
            persistItems()
        }
    }

    public func retryDownload(id: String) {
        guard let index = items.firstIndex(where: { $0.id == id }) else {
            return
        }
        guard !items[index].status.isInProgress else {
            return
        }
        guard Self.isSupportedDownloadURL(items[index].sourceURL) else {
            items[index].status = .failed("Unsupported download URL.")
            persistItems()
            return
        }

        let localURL = fileURL(for: items[index])
        if FileManager.default.fileExists(atPath: localURL.path) {
            try? FileManager.default.removeItem(at: localURL)
        }

        items[index].bytesDownloaded = 0
        items[index].totalBytes = nil
        items[index].status = .inProgress
        let item = items[index]
        persistItems()
        launchTask(for: item)
    }

    public func removeDownload(id: String) {
        if let task = activeTasks.removeValue(forKey: id) {
            sessionDelegate.unregister(taskIdentifier: task.taskIdentifier)
            task.cancel()
        }
        activeTaskIdentifiers.removeValue(forKey: id)

        guard let index = items.firstIndex(where: { $0.id == id }) else {
            return
        }
        let item = items.remove(at: index)
        deleteLocalFile(for: item)
        persistItems()
    }

    public func clearCompletedOrFailed() {
        let removable = items.filter { !$0.status.isInProgress }
        guard !removable.isEmpty else {
            return
        }
        for item in removable {
            deleteLocalFile(for: item)
        }
        items.removeAll { !$0.status.isInProgress }
        persistItems()
    }

    public func clearAllDownloads() {
        let tasksToCancel = Array(activeTasks.values)
        activeTasks.removeAll()
        activeTaskIdentifiers.removeAll()
        sessionDelegate.unregisterAll()
        for task in tasksToCancel {
            task.cancel()
        }
        for item in items {
            deleteLocalFile(for: item)
        }
        items.removeAll()
        persistItems()
    }

    public func fileURL(for item: DownloadItem) -> URL {
        downloadsDirectory.appendingPathComponent(item.relativeFileName, isDirectory: false)
    }

    public func fileExists(for item: DownloadItem) -> Bool {
        guard !item.relativeFileName.isEmpty else {
            return false
        }
        return FileManager.default.fileExists(atPath: fileURL(for: item).path)
    }

    public func localVideoDownload(metaId: String, videoId: String) -> DownloadItem? {
        items.first { item in
            item.kind == .video
                && item.status.isCompleted
                && item.metaId == metaId
                && item.videoId == videoId
                && fileExists(for: item)
        }
    }

    public func localSubtitleURLs(metaId: String, videoId: String) -> [URL] {
        items.compactMap { item in
            guard item.kind == .subtitle,
                  item.status.isCompleted,
                  item.metaId == metaId,
                  item.videoId == videoId,
                  fileExists(for: item)
            else {
                return nil
            }
            return fileURL(for: item)
        }
    }

    public func totalStorageBytes() -> Int64 {
        var seenPaths = Set<String>()
        var total: Int64 = 0
        for item in items {
            guard !item.relativeFileName.isEmpty else {
                continue
            }
            let url = fileURL(for: item).standardizedFileURL
            guard seenPaths.insert(url.path).inserted else {
                continue
            }
            if let attributes = try? FileManager.default.attributesOfItem(atPath: url.path),
               let size = (attributes[.size] as? NSNumber)?.int64Value
            {
                total += max(size, 0)
            }
        }
        return total
    }

    internal func handleProgress(
        id: String,
        taskIdentifier: Int,
        bytesDownloaded: Int64,
        totalBytes: Int64?
    ) {
        guard activeTaskIdentifiers[id] == taskIdentifier,
              let index = items.firstIndex(where: { $0.id == id })
        else {
            return
        }
        items[index].bytesDownloaded = max(bytesDownloaded, 0)
        if let totalBytes, totalBytes > 0 {
            items[index].totalBytes = totalBytes
        }
    }

    internal func handleCompletion(
        id: String,
        taskIdentifier: Int,
        bytesDownloaded: Int64
    ) {
        guard activeTaskIdentifiers[id] == taskIdentifier else {
            return
        }
        activeTaskIdentifiers.removeValue(forKey: id)
        activeTasks.removeValue(forKey: id)

        guard let index = items.firstIndex(where: { $0.id == id }) else {
            return
        }
        let finalBytes = max(bytesDownloaded, 0)
        items[index].bytesDownloaded = finalBytes
        if finalBytes > 0 {
            items[index].totalBytes = finalBytes
        }
        items[index].status = .completed
        persistItems()
    }

    internal func handleFailure(
        id: String,
        taskIdentifier: Int,
        message: String
    ) {
        guard activeTaskIdentifiers[id] == taskIdentifier else {
            return
        }
        activeTaskIdentifiers.removeValue(forKey: id)
        activeTasks.removeValue(forKey: id)

        guard let index = items.firstIndex(where: { $0.id == id }) else {
            return
        }
        items[index].status = .failed(message)
        persistItems()
    }

    internal func handleCancellation(
        id: String,
        taskIdentifier: Int
    ) {
        guard activeTaskIdentifiers[id] == taskIdentifier else {
            return
        }
        activeTaskIdentifiers.removeValue(forKey: id)
        activeTasks.removeValue(forKey: id)

        guard let index = items.firstIndex(where: { $0.id == id }) else {
            return
        }
        if items[index].status.isInProgress {
            items[index].status = .cancelled
            persistItems()
        }
    }

    private func launchTask(for item: DownloadItem) {
        try? FileManager.default.createDirectory(
            at: downloadsDirectory,
            withIntermediateDirectories: true
        )
        var request = URLRequest(url: item.sourceURL)
        for (key, value) in item.headers where !key.isEmpty && !value.isEmpty {
            request.setValue(value, forHTTPHeaderField: key)
        }
        let task = session.downloadTask(with: request)
        activeTasks[item.id] = task
        activeTaskIdentifiers[item.id] = task.taskIdentifier
        sessionDelegate.register(
            taskIdentifier: task.taskIdentifier,
            downloadId: item.id,
            destinationURL: fileURL(for: item)
        )
        task.resume()
    }

    private func deleteLocalFile(for item: DownloadItem) {
        guard !item.relativeFileName.isEmpty else {
            return
        }
        let url = fileURL(for: item)
        if FileManager.default.fileExists(atPath: url.path) {
            try? FileManager.default.removeItem(at: url)
        }
    }

    private func loadPersistedItems() {
        guard let data = try? Data(contentsOf: persistenceURL),
              var decoded = try? JSONDecoder().decode([DownloadItem].self, from: data)
        else {
            items = []
            return
        }
        var didMutate = false
        for index in decoded.indices where decoded[index].status.isInProgress {
            decoded[index].status = .failed("Interrupted")
            didMutate = true
        }
        items = decoded
        if didMutate {
            persistItems()
        }
    }

    private func persistItems() {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(items) else {
            return
        }
        let parentDir = persistenceURL.deletingLastPathComponent()
        try? FileManager.default.createDirectory(at: parentDir, withIntermediateDirectories: true)
        try? data.write(to: persistenceURL, options: .atomic)
    }

    private static func isSupportedDownloadURL(_ url: URL) -> Bool {
        guard let scheme = url.scheme?.lowercased() else {
            return false
        }
        return scheme == "http" || scheme == "https"
    }

    private static func displayTitle(meta: MediaMeta, episode: VideoEpisode?) -> String {
        guard let episode else {
            return meta.name
        }
        let trimmedEpTitle = episode.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let hasDistinctTitle = !trimmedEpTitle.isEmpty && trimmedEpTitle != meta.name
        let code = episode.shortCode
        if !code.isEmpty && hasDistinctTitle {
            return "\(meta.name) · \(code) · \(trimmedEpTitle)"
        }
        if !code.isEmpty {
            return "\(meta.name) · \(code)"
        }
        if hasDistinctTitle {
            return "\(meta.name) · \(trimmedEpTitle)"
        }
        return meta.name
    }

    private static func defaultBaseDirectory() -> URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.temporaryDirectory
        return base.appendingPathComponent("Lumenfin", isDirectory: true)
    }

    private static func defaultDownloadsDirectory() -> URL {
        defaultBaseDirectory().appendingPathComponent("Downloads", isDirectory: true)
    }

    private static func defaultPersistenceURL() -> URL {
        defaultBaseDirectory().appendingPathComponent("downloads.json", isDirectory: false)
    }
}
