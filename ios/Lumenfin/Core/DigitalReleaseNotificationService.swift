import Foundation
#if canImport(BackgroundTasks)
@preconcurrency import BackgroundTasks
#endif

public enum DigitalReleaseNotificationEngine: Sendable {
    public static let maxCheckCount = 20
    public static let identifierPrefix = "lumenfin.release."
    public static let backgroundTaskIdentifier = "com.juanix.lumenfin.release-check"
    private static let maxConcurrentTargetProbes = 12
    private static let maxConcurrentPerAddon = 6

    private actor AddonConcurrencyLimiter {
        private let limit: Int
        private var inFlight: [String: Int] = [:]
        private var waiters: [String: [CheckedContinuation<Void, Never>]] = [:]

        init(limit: Int) {
            self.limit = max(1, limit)
        }

        func acquire(key: String) async {
            if (inFlight[key] ?? 0) < limit {
                inFlight[key, default: 0] += 1
                return
            }
            await withCheckedContinuation { continuation in
                waiters[key, default: []].append(continuation)
            }
        }

        func release(key: String) {
            if var queue = waiters[key], !queue.isEmpty {
                let next = queue.removeFirst()
                if queue.isEmpty {
                    waiters.removeValue(forKey: key)
                } else {
                    waiters[key] = queue
                }
                next.resume()
                return
            }
            let current = inFlight[key] ?? 0
            if current <= 1 {
                inFlight.removeValue(forKey: key)
            } else {
                inFlight[key] = current - 1
            }
        }
    }

    public struct ReleaseTarget: Sendable, Hashable {
        public let key: String
        public let meta: MediaMeta
        public let videoId: String

        public init(key: String, meta: MediaMeta, videoId: String) {
            self.key = key
            self.meta = meta
            self.videoId = videoId
        }
    }

    public struct ReleaseAvailability: Sendable, Equatable {
        public let key: String
        public let meta: MediaMeta
        public let videoId: String
        public let playableCount: Int
        public let torboxCount: Int
        public let addonNames: [String]
        public let bestQuality: String?

        public init(
            key: String,
            meta: MediaMeta,
            videoId: String,
            playableCount: Int,
            torboxCount: Int,
            addonNames: [String],
            bestQuality: String?
        ) {
            self.key = key
            self.meta = meta
            self.videoId = videoId
            self.playableCount = playableCount
            self.torboxCount = torboxCount
            self.addonNames = addonNames
            self.bestQuality = bestQuality
        }
    }

    public static func libraryKey(kind: String, id: String) -> String {
        "\(kind)::\(id)"
    }

    public static func selectCheckAddons(
        from addons: [Addon],
        kind: String,
        videoId: String
    ) -> [Addon] {
        let streamAddons = addons.filter {
            $0.supports(resource: "stream", kind: kind, id: videoId)
        }
        let aioAddons = streamAddons.filter(\.isAIOStreams)
        return aioAddons.isEmpty ? streamAddons : aioAddons
    }

    public static func collectPendingTargets(
        library: [MediaMeta],
        history: [WatchHistoryEntry],
        subscribedKeys: Set<String>,
        alreadyNotifiedKeys: Set<String>,
        onlyKey: String? = nil
    ) -> [ReleaseTarget] {
        guard !subscribedKeys.isEmpty else {
            return []
        }
        if let onlyKey {
            guard subscribedKeys.contains(onlyKey), !alreadyNotifiedKeys.contains(onlyKey) else {
                return []
            }
        }

        let watchedEntries = history.filter(\.watched)
        var seenKeys = Set<String>()
        var targets: [ReleaseTarget] = []

        for meta in library {
            guard !meta.isSeries else { continue }
            let key = libraryKey(kind: meta.kind, id: meta.id)
            if let onlyKey, key != onlyKey {
                continue
            }
            guard subscribedKeys.contains(key),
                  !alreadyNotifiedKeys.contains(key)
            else {
                continue
            }
            let videoId = meta.primaryVideoId
            let isWatched = watchedEntries.contains { entry in
                entry.meta.kind == meta.kind
                    && (entry.meta.id == meta.id || entry.videoId == videoId)
            }
            guard !isWatched else { continue }
            guard seenKeys.insert(key).inserted else { continue }
            targets.append(ReleaseTarget(key: key, meta: meta, videoId: videoId))
        }

        targets.sort { lhs, rhs in
            let nameOrder = lhs.meta.name.localizedCaseInsensitiveCompare(rhs.meta.name)
            if nameOrder != .orderedSame {
                return nameOrder == .orderedAscending
            }
            return lhs.key < rhs.key
        }

        if targets.count > maxCheckCount {
            return Array(targets.prefix(maxCheckCount))
        }
        return targets
    }

    public static func evaluateStreams(
        target: ReleaseTarget,
        addonBatches: [(addonName: String, streams: [StreamSource])]
    ) -> ReleaseAvailability? {
        var playableCount = 0
        var torboxCount = 0
        var bestRank = 0
        var addonNames: [String] = []
        var seenAddonKeys = Set<String>()

        for batch in addonBatches {
            let playable = batch.streams.filter(\.isPlayableReleaseStream)
            guard !playable.isEmpty else { continue }

            playableCount += playable.count
            let trimmedBatchName = batch.addonName.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmedBatchName.isEmpty {
                let lower = trimmedBatchName.lowercased()
                if seenAddonKeys.insert(lower).inserted {
                    addonNames.append(trimmedBatchName)
                }
            }

            for stream in playable {
                if stream.isTorBox {
                    torboxCount += 1
                }
                let rank = qualityRank(for: stream)
                if rank > bestRank {
                    bestRank = rank
                }
                if trimmedBatchName.isEmpty {
                    let trimmedStreamAddon = stream.addonName.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !trimmedStreamAddon.isEmpty {
                        let lower = trimmedStreamAddon.lowercased()
                        if seenAddonKeys.insert(lower).inserted {
                            addonNames.append(trimmedStreamAddon)
                        }
                    }
                }
            }
        }

        guard playableCount > 0 else {
            return nil
        }

        return ReleaseAvailability(
            key: target.key,
            meta: target.meta,
            videoId: target.videoId,
            playableCount: playableCount,
            torboxCount: torboxCount,
            addonNames: addonNames,
            bestQuality: qualityLabel(for: bestRank)
        )
    }

    public static func notificationIdentifier(for availability: ReleaseAvailability) -> String {
        "\(identifierPrefix)\(availability.key)"
    }

    public static func notificationContent(for availability: ReleaseAvailability) -> (title: String, body: String) {
        let title = "\(availability.meta.name) · Digital Release"
        let prefix = availability.bestQuality.map { "\($0) ready" } ?? "Ready"
        let aioName = availability.addonNames.first {
            $0.localizedCaseInsensitiveContains("aiostreams")
        }
        let sourcePart: String?
        if availability.torboxCount > 0 {
            if let aioName {
                sourcePart = "via TorBox (\(aioName))"
            } else if let firstAddon = availability.addonNames.first,
                      !firstAddon.localizedCaseInsensitiveContains("torbox")
            {
                sourcePart = "via TorBox (\(firstAddon))"
            } else {
                sourcePart = "via TorBox"
            }
        } else if let aioName {
            sourcePart = "via \(aioName)"
        } else if let firstAddon = availability.addonNames.first {
            sourcePart = "via \(firstAddon)"
        } else {
            sourcePart = nil
        }

        let countText = availability.playableCount == 1
            ? "1 stream"
            : "\(availability.playableCount) streams"
        let body: String
        if let sourcePart {
            body = "\(prefix) \(sourcePart) · \(countText)"
        } else {
            body = "\(prefix) · \(countText)"
        }
        return (title: title, body: body)
    }

    public static func probeTargets(
        _ targets: [ReleaseTarget],
        addons: [Addon],
        client: AddonClient = AddonClient()
    ) async -> [ReleaseAvailability] {
        guard !targets.isEmpty, !addons.isEmpty else {
            return []
        }

        let limiter = AddonConcurrencyLimiter(limit: maxConcurrentPerAddon)
        return await targets.concurrentCompactMap(maxConcurrency: maxConcurrentTargetProbes) { target in
            await probeTarget(target, addons: addons, client: client, limiter: limiter)
        }
    }

    private static func probeTarget(
        _ target: ReleaseTarget,
        addons: [Addon],
        client: AddonClient,
        limiter: AddonConcurrencyLimiter
    ) async -> ReleaseAvailability? {
        guard !Task.isCancelled else { return nil }
        let checkAddons = selectCheckAddons(
            from: addons,
            kind: target.meta.kind,
            videoId: target.videoId
        )
        guard !checkAddons.isEmpty else {
            return nil
        }

        return await withTaskGroup(of: (Int, String, [StreamSource]).self) { group in
            for (index, addon) in checkAddons.enumerated() {
                group.addTask {
                    let addonKey = addon.url.absoluteString
                    await limiter.acquire(key: addonKey)
                    let streams: [StreamSource]
                    if Task.isCancelled {
                        streams = []
                    } else {
                        streams = (try? await client.fetchReleaseStreams(
                            addon: addon,
                            kind: target.meta.kind,
                            videoId: target.videoId
                        )) ?? []
                    }
                    await limiter.release(key: addonKey)
                    return (index, addon.name, streams)
                }
            }

            var indexedBatches: [(index: Int, addonName: String, streams: [StreamSource])] = []
            for await batch in group {
                indexedBatches.append(batch)
                if batch.2.contains(where: \.isPlayableReleaseStream) {
                    group.cancelAll()
                    indexedBatches.sort { $0.index < $1.index }
                    let batches = indexedBatches.map { (addonName: $0.addonName, streams: $0.streams) }
                    return evaluateStreams(target: target, addonBatches: batches)
                }
            }

            indexedBatches.sort { $0.index < $1.index }
            let batches = indexedBatches.map { (addonName: $0.addonName, streams: $0.streams) }
            return evaluateStreams(target: target, addonBatches: batches)
        }
    }

    private static func qualityRank(for stream: StreamSource) -> Int {
        let hay = "\(stream.name) \(stream.description) \(stream.label)".uppercased()
        if hay.contains("2160P") || hay.contains("4K") || hay.contains("UHD") {
            return 3
        }
        if hay.contains("1080P") {
            return 2
        }
        if hay.contains("720P") {
            return 1
        }
        return 0
    }

    private static func qualityLabel(for rank: Int) -> String? {
        switch rank {
        case 3: return "4K"
        case 2: return "1080p"
        case 1: return "720p"
        default: return nil
        }
    }
}

#if canImport(UserNotifications)
public final class DigitalReleaseNotificationScheduler: Sendable {
    public static let shared = DigitalReleaseNotificationScheduler()

    public init() {}

    public func requestAuthorizationIfNeeded() async -> Bool {
        await LocalNotificationCenter.requestAuthorizationIfNeeded()
    }

    public func deliverAlerts(_ alerts: [DigitalReleaseNotificationEngine.ReleaseAvailability]) async -> [String] {
        guard !alerts.isEmpty, await LocalNotificationCenter.isAuthorized() else {
            return []
        }

        var deliveredKeys: [String] = []
        for availability in alerts.prefix(DigitalReleaseNotificationEngine.maxCheckCount) {
            let text = DigitalReleaseNotificationEngine.notificationContent(for: availability)
            let notification = MediaNotification(
                identifier: DigitalReleaseNotificationEngine.notificationIdentifier(for: availability),
                title: text.title,
                body: text.body,
                meta: availability.meta,
                videoId: availability.videoId
            )
            if await LocalNotificationCenter.add(notification) {
                deliveredKeys.append(availability.key)
            }
        }
        return deliveredKeys
    }
}
#endif

#if canImport(BackgroundTasks)
public enum DigitalReleaseBackgroundRefresh: Sendable {
    private final class BackgroundTaskHandle: @unchecked Sendable {
        private let lock = NSLock()
        private let task: BGTask
        private var completed = false

        init(_ task: BGTask) {
            self.task = task
        }

        func complete(success: Bool) {
            lock.lock()
            guard !completed else {
                lock.unlock()
                return
            }
            completed = true
            lock.unlock()
            task.setTaskCompleted(success: success)
        }
    }

    public static func registerHandler(perform: @escaping @Sendable () async -> Void) {
        _ = BGTaskScheduler.shared.register(
            forTaskWithIdentifier: DigitalReleaseNotificationEngine.backgroundTaskIdentifier,
            using: nil
        ) { task in
            let handle = BackgroundTaskHandle(task)
            let work = Task {
                await perform()
                handle.complete(success: !Task.isCancelled)
            }
            task.expirationHandler = {
                work.cancel()
                handle.complete(success: false)
            }
        }
    }

    public static func scheduleIfNeeded(
        hasPendingTargets: Bool,
        earliestInterval: TimeInterval = 30 * 60
    ) {
        guard Bundle.main.bundleURL.pathExtension == "app" else { return }
        let identifier = DigitalReleaseNotificationEngine.backgroundTaskIdentifier
        guard hasPendingTargets else {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: identifier)
            return
        }
        let request = BGAppRefreshTaskRequest(identifier: identifier)
        request.earliestBeginDate = Date(timeIntervalSinceNow: max(60, earliestInterval))
        try? BGTaskScheduler.shared.submit(request)
    }
}
#endif
