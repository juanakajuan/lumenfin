import Foundation
#if canImport(UserNotifications)
@preconcurrency import UserNotifications

struct MediaNotification: Sendable {
    let identifier: String
    let title: String
    let body: String
    let meta: MediaMeta
    let videoId: String

    fileprivate func request(trigger: UNNotificationTrigger?) -> UNNotificationRequest {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        content.userInfo = [
            "metaId": meta.id,
            "metaKind": meta.kind,
            "videoId": videoId,
        ]
        return UNNotificationRequest(identifier: identifier, content: content, trigger: trigger)
    }
}

enum LocalNotificationCenter {
    static var isAvailable: Bool {
        Bundle.main.bundleURL.pathExtension == "app"
    }

    static func requestAuthorizationIfNeeded() async -> Bool {
        guard isAvailable else { return false }
        let center = UNUserNotificationCenter.current()
        switch await center.notificationSettings().authorizationStatus {
        case .authorized, .provisional:
            return true
        case .notDetermined:
            return (try? await center.requestAuthorization(options: [.alert, .sound, .badge])) ?? false
        default:
            return false
        }
    }

    static func isAuthorized() async -> Bool {
        guard isAvailable else { return false }
        let status = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus
        return status == .authorized || status == .provisional
    }

    static func add(_ notification: MediaNotification, trigger: UNNotificationTrigger? = nil) async -> Bool {
        do {
            try await UNUserNotificationCenter.current().add(notification.request(trigger: trigger))
            return true
        } catch {
            return false
        }
    }

    static func removePending(withPrefix prefix: String) async {
        guard isAvailable else { return }
        let center = UNUserNotificationCenter.current()
        let identifiers = await center.pendingNotificationRequests()
            .map(\.identifier)
            .filter { $0.hasPrefix(prefix) }
        if !identifiers.isEmpty {
            center.removePendingNotificationRequests(withIdentifiers: identifiers)
        }
    }
}
#endif
