import UIKit
#if canImport(UserNotifications)
@preconcurrency import UserNotifications
#endif

@MainActor
public final class OrientationManager {
    public static let shared = OrientationManager()

    public private(set) var allowedOrientations: UIInterfaceOrientationMask = .portrait

    private init() {}

    public func lock(_ mask: UIInterfaceOrientationMask) {
        if mask == allowedOrientations && isOrientationSatisfied(mask) {
            return
        }
        allowedOrientations = mask

        let windowScenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        for scene in windowScenes {
            for window in scene.windows {
                var visited = Set<ObjectIdentifier>()
                notifySupportedOrientationsChanged(from: window.rootViewController, visited: &visited)
            }

            guard let targetOrientations = Self.targetOrientations(for: mask, current: scene.effectiveGeometry.interfaceOrientation) else {
                continue
            }

            scene.requestGeometryUpdate(.iOS(interfaceOrientations: targetOrientations)) { _ in }
        }
    }

    public func lockAndWait(
        _ mask: UIInterfaceOrientationMask,
        timeout: Duration = .milliseconds(550)
    ) async {
        let alreadySatisfied = isOrientationSatisfied(mask)
        lock(mask)
        guard !alreadySatisfied else { return }

        let clock = ContinuousClock()
        let deadline = clock.now.advanced(by: timeout)
        while clock.now < deadline {
            if isOrientationSatisfied(mask) {
                // EXTERNAL(UIKit UIWindowScene): requestGeometryUpdate has no completion callback and effectiveGeometry updates at rotation start (~0.32s).
                try? await Task.sleep(for: .milliseconds(340))
                return
            }
            try? await Task.sleep(for: .milliseconds(16))
        }
    }

    public func isOrientationSatisfied(_ mask: UIInterfaceOrientationMask) -> Bool {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let activeScene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
        guard let current = activeScene?.effectiveGeometry.interfaceOrientation else {
            return true
        }
        return Self.matches(current, mask: mask)
    }

    private func notifySupportedOrientationsChanged(
        from viewController: UIViewController?,
        visited: inout Set<ObjectIdentifier>
    ) {
        guard let viewController else { return }
        let identifier = ObjectIdentifier(viewController)
        guard visited.insert(identifier).inserted else { return }

        viewController.setNeedsUpdateOfSupportedInterfaceOrientations()
        for child in viewController.children {
            notifySupportedOrientationsChanged(from: child, visited: &visited)
        }
        notifySupportedOrientationsChanged(from: viewController.presentedViewController, visited: &visited)
    }

    private static func targetOrientations(
        for mask: UIInterfaceOrientationMask,
        current: UIInterfaceOrientation
    ) -> UIInterfaceOrientationMask? {
        if mask == .landscape || mask == [.landscapeLeft, .landscapeRight] {
            return current.isLandscape ? nil : .landscapeRight
        }
        if mask == .portrait {
            return current.isPortrait ? nil : .portrait
        }
        if mask == .landscapeLeft {
            return current == .landscapeLeft ? nil : .landscapeLeft
        }
        if mask == .landscapeRight {
            return current == .landscapeRight ? nil : .landscapeRight
        }
        return matches(current, mask: mask) ? nil : mask
    }

    private static func matches(
        _ orientation: UIInterfaceOrientation,
        mask: UIInterfaceOrientationMask
    ) -> Bool {
        switch orientation {
        case .portrait:
            return mask.contains(.portrait)
        case .portraitUpsideDown:
            return mask.contains(.portraitUpsideDown)
        case .landscapeLeft:
            return mask.contains(.landscapeLeft)
        case .landscapeRight:
            return mask.contains(.landscapeRight)
        case .unknown:
            return false
        @unknown default:
            return false
        }
    }
}

@MainActor
public final class PlaybackTransitionCurtain {
    public static let shared = PlaybackTransitionCurtain()

    private var curtainView: UIView?

    private init() {}

    private var activeWindow: UIWindow? {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let activeScene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
        return activeScene?.windows.first(where: \.isKeyWindow) ?? activeScene?.windows.first
    }

    public func fadeIn(duration: TimeInterval = 0.16) async {
        guard let window = activeWindow else { return }

        let view: UIView
        if let existing = curtainView, existing.superview === window {
            view = existing
            view.frame = window.bounds
            window.bringSubviewToFront(view)
        } else {
            curtainView?.removeFromSuperview()
            let overlay = UIView(frame: window.bounds)
            overlay.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            overlay.backgroundColor = .black
            overlay.alpha = 0
            overlay.isOpaque = false
            overlay.isUserInteractionEnabled = true
            overlay.isAccessibilityElement = false
            overlay.accessibilityElementsHidden = true
            overlay.layer.zPosition = 10_000
            window.addSubview(overlay)
            curtainView = overlay
            view = overlay
        }

        guard duration > 0 else {
            view.alpha = 1
            return
        }

        await withCheckedContinuation { continuation in
            UIView.animate(
                withDuration: duration,
                delay: 0,
                options: [.curveEaseOut, .beginFromCurrentState]
            ) {
                view.alpha = 1
            } completion: { _ in
                continuation.resume()
            }
        }
    }

    public func keepOnTop() {
        guard let window = activeWindow, let view = curtainView else { return }
        if view.superview !== window {
            view.frame = window.bounds
            window.addSubview(view)
        } else {
            view.frame = window.bounds
            window.bringSubviewToFront(view)
        }
    }

    public func dismissPresentedModalsWithoutAnimation() {
        guard let root = activeWindow?.rootViewController else { return }
        if root.presentedViewController != nil {
            root.dismiss(animated: false)
        }
        keepOnTop()
    }

    public func fadeOut(duration: TimeInterval = 0.22) async {
        guard let view = curtainView else { return }
        keepOnTop()

        guard duration > 0 else {
            view.removeFromSuperview()
            if curtainView === view {
                curtainView = nil
            }
            return
        }

        await withCheckedContinuation { continuation in
            UIView.animate(
                withDuration: duration,
                delay: 0,
                options: [.curveEaseInOut, .beginFromCurrentState]
            ) {
                view.alpha = 0
            } completion: { _ in
                Task { @MainActor in
                    view.removeFromSuperview()
                    if self.curtainView === view {
                        self.curtainView = nil
                    }
                    continuation.resume()
                }
            }
        }
    }
}

public final class LumenfinAppDelegate: NSObject, UIApplicationDelegate {
    @MainActor
    public func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        URLCache.shared = URLCache(
            memoryCapacity: 50 * 1024 * 1024,
            diskCapacity: 250 * 1024 * 1024,
            diskPath: "lumenfin-url-cache"
        )
        #if canImport(UserNotifications)
        UNUserNotificationCenter.current().delegate = self
        #endif
        #if canImport(BackgroundTasks)
        DigitalReleaseBackgroundRefresh.registerHandler {
            await AppStore.runBackgroundReleaseCheck()
        }
        #endif
        return true
    }

    @MainActor
    public func application(
        _ application: UIApplication,
        supportedInterfaceOrientationsFor window: UIWindow?
    ) -> UIInterfaceOrientationMask {
        OrientationManager.shared.allowedOrientations
    }
}

#if canImport(UserNotifications)
extension LumenfinAppDelegate: UNUserNotificationCenterDelegate {
    nonisolated public func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .sound, .list]
    }
}
#endif
