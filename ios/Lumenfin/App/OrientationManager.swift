import UIKit

@MainActor
public final class OrientationManager {
    public static let shared = OrientationManager()

    public private(set) var allowedOrientations: UIInterfaceOrientationMask = .portrait

    private init() {}

    public func lock(_ mask: UIInterfaceOrientationMask) {
        allowedOrientations = mask

        let windowScenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        for scene in windowScenes {
            for window in scene.windows {
                var visited = Set<ObjectIdentifier>()
                notifySupportedOrientationsChanged(from: window.rootViewController, visited: &visited)
            }

            guard let targetOrientations = Self.targetOrientations(for: mask, current: scene.interfaceOrientation) else {
                continue
            }

            scene.requestGeometryUpdate(.iOS(interfaceOrientations: targetOrientations)) { _ in }
        }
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

public final class LumenfinAppDelegate: NSObject, UIApplicationDelegate {
    @MainActor
    public func application(
        _ application: UIApplication,
        supportedInterfaceOrientationsFor window: UIWindow?
    ) -> UIInterfaceOrientationMask {
        OrientationManager.shared.allowedOrientations
    }
}
