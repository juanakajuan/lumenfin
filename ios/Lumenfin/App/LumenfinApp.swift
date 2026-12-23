import Foundation
import Observation
import SwiftUI

@MainActor
@Observable
public final class AppNavigationRouter {
    public var selectedTab: AppTab = .home
    public var pendingDiscoverGenre: String?
    public var pendingDiscoverKind: String?
    public var pendingSearchQuery: String?
    public var pendingWatchlistView: WatchlistViewSelection?
    public var pendingOpenWatchStats: Bool = false

    public init() {}

    public func openTab(_ tab: AppTab) {
        if tab == .search {
            selectedTab = .home
        } else {
            selectedTab = tab
        }
    }

    public func openWatchlist(_ view: WatchlistViewSelection = .watchLater) {
        pendingWatchlistView = view
        selectedTab = .library
    }

    public func openDiscover(kind: String? = nil, genre: String? = nil) {
        pendingDiscoverKind = kind
        pendingDiscoverGenre = genre
        selectedTab = .discover
    }

    public func openSearch(query: String) {
        pendingSearchQuery = query
        selectedTab = .home
    }

    public func openSettings() {
        selectedTab = .addons
    }

    public func openWatchStats() {
        pendingOpenWatchStats = true
        selectedTab = .home
    }
}

@main
public struct LumenfinApp: App {
    @UIApplicationDelegateAdaptor(LumenfinAppDelegate.self) private var appDelegate
    @State private var store = AppStore()

    public init() {}

    public var body: some Scene {
        WindowGroup {
            RootTabView()
                .environment(store)
                .tint(LumenfinTheme.accent)
                .preferredColorScheme(LumenfinTheme.preferredColorScheme)
        }
    }
}

public struct RootTabView: View {
    @Environment(AppStore.self) private var store
    @Environment(\.scenePhase) private var scenePhase

    @State private var router = AppNavigationRouter()
    @State private var presentedPlayback: PlaybackSession?
    @State private var isTransitioningPlayback = false
    @State private var playbackTransitionTask: Task<Void, Never>?

    private var inactivityMonitorKey: String {
        let active = store.activeProfile
        return "\(scenePhase == .active)::\(active.id.rawValue)::\(active.hasPin)::\(active.lockTimeout.rawValue)"
    }

    public init() {}

    public var body: some View {
        @Bindable var navigation = router

        ZStack {
            TabView(selection: $navigation.selectedTab) {
                Tab(AppTab.home.localizedTitle, systemImage: "house", value: AppTab.home) {
                    HomeView()
                }
                Tab(AppTab.discover.localizedTitle, systemImage: "safari", value: AppTab.discover) {
                    DiscoverView()
                }
                Tab(AppTab.library.localizedTitle, systemImage: "bookmark", value: AppTab.library) {
                    LibraryView()
                }
                Tab(AppTab.calendar.localizedTitle, systemImage: "calendar", value: AppTab.calendar) {
                    CalendarView()
                }
                Tab(AppTab.addons.localizedTitle, systemImage: "gearshape", value: AppTab.addons) {
                    AddonsSettingsView()
                }
            }
            .tint(LumenfinTheme.accent)

            if case let .locked(profileId, reason) = store.lockState {
                PinLockGateOverlay(profileId: profileId, reason: reason)
                    .transition(.opacity)
                    .zIndex(100)
            }
        }
        .environment(router)
        .task {
            let verifyOptions = VerifyLaunchOptions.parse(arguments: ProcessInfo.processInfo.arguments)
            if verifyOptions.showStats {
                store.verifyShowTelemetry = true
            }
            if let tab = verifyOptions.tab {
                router.openTab(tab)
            }

            if let playURL = verifyOptions.playURL {
                // EXTERNAL(SwiftUI TabView / UIKit): .task runs before the root UITabBarController finishes presenting, racing fullScreenCover.
                try? await Task.sleep(for: .milliseconds(450))
                guard !Task.isCancelled else { return }
                let title = verifyOptions.playTitle ?? "Verify Stream"
                let meta = MediaMeta(
                    id: "verify::\(playURL.absoluteString)",
                    kind: "movie",
                    name: title
                )
                let verifySubs: [SubtitleTrack] = verifyOptions.subtitleURL.map {
                    [SubtitleTrack(lang: "eng", url: $0)]
                } ?? []
                let stream = StreamSource(
                    addonName: "Verify Fixture",
                    name: title,
                    description: "MKV Verification Stream",
                    label: title,
                    url: playURL,
                    subtitles: verifySubs
                )
                store.startPlayback(meta: meta, episode: nil, stream: stream)
                Task {
                    await store.bootstrap()
                    store.startSyncPollingIfNeeded()
                    if let addonURL = verifyOptions.addonManifestURL {
                        await store.installAddon(from: addonURL)
                    }
                }
                return
            }

            await store.bootstrap()
            store.startSyncPollingIfNeeded()
            Task {
                await store.evaluateReleaseNotifications(force: false)
            }

            if let addonURL = verifyOptions.addonManifestURL {
                await store.installAddon(from: addonURL)
            }
        }
        .task(id: scenePhase == .active) {
            guard scenePhase == .active else {
                return
            }
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(30 * 60))
                guard !Task.isCancelled else { break }
                await store.evaluateReleaseNotifications(force: false)
            }
        }
        .task(id: inactivityMonitorKey) {
            guard scenePhase == .active,
                  store.activeProfile.hasPin,
                  store.activeProfile.lockTimeout != .never
            else {
                return
            }
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(30))
                guard !Task.isCancelled else { break }
                store.checkInactivityLock(activelyPlaying: store.activePlayback != nil)
            }
        }
        .onChange(of: scenePhase, initial: true) { oldPhase, newPhase in
            if newPhase == .active {
                store.checkInactivityLock(activelyPlaying: store.activePlayback != nil)
                if !isTransitioningPlayback {
                    OrientationManager.shared.lock(presentedPlayback != nil ? .landscape : .portrait)
                }
                store.startSyncPollingIfNeeded()
                if oldPhase != .active {
                    if store.isSyncSignedIn {
                        Task {
                            await store.syncNow(backgroundPoll: true)
                        }
                    }
                    Task {
                        await store.evaluateReleaseNotifications(force: false)
                    }
                }
            } else {
                store.pauseSyncPolling()
                store.flushPendingSave()
                #if canImport(BackgroundTasks)
                DigitalReleaseBackgroundRefresh.scheduleIfNeeded(
                    hasPendingTargets: !store.pendingReleaseTargets().isEmpty
                )
                #endif
            }
        }
        .onChange(of: store.activePlayback?.id) { _, _ in
            handlePlaybackChange(to: store.activePlayback)
        }
        .fullScreenCover(
            item: $presentedPlayback,
            onDismiss: {
                if store.activePlayback != nil && !isTransitioningPlayback {
                    store.activePlayback = nil
                }
                if store.activePlayback == nil && !isTransitioningPlayback {
                    OrientationManager.shared.lock(.portrait)
                }
            }
        ) { session in
            PlayerView(session: session) {
                store.activePlayback = nil
            }
            .id(session.id)
            .tint(LumenfinTheme.accent)
        }
    }

    private func handlePlaybackChange(to newSession: PlaybackSession?) {
        if let newSession, presentedPlayback != nil, !isTransitioningPlayback {
            presentedPlayback = newSession
            return
        }

        playbackTransitionTask?.cancel()
        playbackTransitionTask = Task { @MainActor in
            isTransitioningPlayback = true
            defer {
                UIView.setAnimationsEnabled(true)
                isTransitioningPlayback = false
            }

            let curtain = PlaybackTransitionCurtain.shared

            if let newSession {
                await curtain.fadeIn(duration: 0.16)
                guard !Task.isCancelled else {
                    await curtain.fadeOut(duration: 0.12)
                    return
                }

                curtain.dismissPresentedModalsWithoutAnimation()
                try? await Task.sleep(for: .milliseconds(32))
                guard !Task.isCancelled else {
                    await curtain.fadeOut(duration: 0.12)
                    return
                }

                UIView.setAnimationsEnabled(false)
                var noAnim = Transaction()
                noAnim.disablesAnimations = true
                withTransaction(noAnim) {
                    presentedPlayback = newSession
                }
                try? await Task.sleep(for: .milliseconds(50))
                curtain.keepOnTop()
                UIView.setAnimationsEnabled(true)

                await OrientationManager.shared.lockAndWait(.landscape)
                guard !Task.isCancelled else {
                    await curtain.fadeOut(duration: 0.12)
                    return
                }
                curtain.keepOnTop()

                await curtain.fadeOut(duration: 0.22)
            } else {
                guard presentedPlayback != nil else {
                    OrientationManager.shared.lock(.portrait)
                    return
                }

                await curtain.fadeIn(duration: 0.15)
                guard !Task.isCancelled else {
                    await curtain.fadeOut(duration: 0.12)
                    return
                }

                UIView.setAnimationsEnabled(false)
                var noAnim = Transaction()
                noAnim.disablesAnimations = true
                withTransaction(noAnim) {
                    presentedPlayback = nil
                }
                try? await Task.sleep(for: .milliseconds(50))
                curtain.keepOnTop()
                UIView.setAnimationsEnabled(true)

                await OrientationManager.shared.lockAndWait(.portrait)
                guard !Task.isCancelled else {
                    await curtain.fadeOut(duration: 0.12)
                    return
                }
                curtain.keepOnTop()

                await curtain.fadeOut(duration: 0.20)
            }
        }
    }

}

public struct ProfileMenuButton: View {
    @Environment(AppStore.self) private var store
    @Environment(AppNavigationRouter.self) private var router

    public init() {}

    public var body: some View {
        let active = store.activeProfile
        Menu {
            Section(active.name) {
                Menu {
                    ForEach(store.profiles) { stored in
                        Button {
                            store.switchProfile(to: stored.id)
                        } label: {
                            HStack {
                                Text(stored.meta.name)
                                if stored.id == store.activeProfileId {
                                    Image(systemName: "checkmark")
                                } else if stored.meta.hasPin {
                                    Image(systemName: "lock.fill")
                                }
                            }
                        }
                    }
                } label: {
                    Label("Switch Profile", systemImage: "person.2")
                }

                if active.hasPin {
                    Button {
                        store.lockActiveProfile()
                    } label: {
                        Label("Lock Profile", systemImage: "lock.fill")
                    }
                }

                Button {
                    router.openWatchStats()
                } label: {
                    Label("Watch Stats", systemImage: "chart.bar.xaxis")
                }

                Button {
                    router.openSettings()
                } label: {
                    Label("Add-ons & Settings", systemImage: "gearshape")
                }
            }
        } label: {
            ZStack(alignment: .bottomTrailing) {
                Circle()
                    .fill(active.avatarColor.swiftUIColor)
                    .frame(width: 30, height: 30)
                    .overlay {
                        Text(active.initials)
                            .font(.system(size: 11, weight: .bold))
                            .foregroundStyle(Color.white)
                    }

                if active.hasPin {
                    Circle()
                        .fill(LumenfinTheme.notice)
                        .frame(width: 9, height: 9)
                        .overlay {
                            Circle()
                                .strokeBorder(LumenfinTheme.bgPrimary, lineWidth: 1.5)
                        }
                        .offset(x: 1, y: 1)
                }
            }
            .contentShape(Circle())
        }
        .accessibilityLabel("\(active.name) profile menu")
    }
}

private struct PinLockGateOverlay: View {
    @Environment(AppStore.self) private var store

    let profileId: ProfileId
    let reason: ProfileLockReason

    @State private var enteredPin = ""
    @State private var errorMessage: String?
    @FocusState private var pinFocused: Bool

    private var lockedProfile: ProfileMeta {
        store.profiles.first(where: { $0.id == profileId })?.meta ?? store.activeProfile
    }

    private var reasonSubtitle: String {
        switch reason {
        case .appLaunch:
            return "Enter PIN to unlock"
        case .inactivityTimeout:
            return "Locked due to inactivity"
        case .manualLock:
            return "Profile locked · Enter PIN"
        }
    }

    var body: some View {
        ZStack {
            LumenfinTheme.bgPrimary.opacity(0.97)
                .ignoresSafeArea()

            VStack(spacing: 24) {
                VStack(spacing: 12) {
                    ZStack(alignment: .bottomTrailing) {
                        Circle()
                            .fill(lockedProfile.avatarColor.swiftUIColor)
                            .frame(width: 68, height: 68)
                            .overlay {
                                Text(lockedProfile.initials)
                                    .font(.system(size: 24, weight: .bold))
                                    .foregroundStyle(Color.white)
                            }
                            .overlay {
                                Circle()
                                    .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 2)
                            }

                        Circle()
                            .fill(LumenfinTheme.bgElevated)
                            .frame(width: 24, height: 24)
                            .overlay {
                                Image(systemName: "lock.fill")
                                    .font(.system(size: 11, weight: .bold))
                                    .foregroundStyle(LumenfinTheme.notice)
                            }
                            .overlay {
                                Circle()
                                    .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                            }
                    }

                    Text(lockedProfile.name)
                        .font(.system(size: 20, weight: .bold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Text(reasonSubtitle)
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }

                SecureField("PIN", text: $enteredPin)
                    .keyboardType(.numberPad)
                    .textFieldStyle(.roundedBorder)
                    .multilineTextAlignment(.center)
                    .focused($pinFocused)
                    .onAppear { pinFocused = true }
                    .onChange(of: enteredPin) { _, value in
                        let digits = String(value.filter { $0.isASCII && $0.isNumber }.prefix(4))
                        if digits != value {
                            enteredPin = digits
                            return
                        }
                        guard digits.count == 4 else { return }
                        enteredPin = ""
                        errorMessage = store.unlockWithPin(digits) ? nil : "Incorrect PIN. Try again."
                    }

                if let errorMessage {
                    Text(errorMessage).foregroundStyle(.red)
                }

                if store.profiles.count > 1 {
                    Menu {
                        ForEach(store.profiles) { stored in
                            if stored.id != profileId {
                                Button {
                                    enteredPin = ""
                                    errorMessage = nil
                                    store.switchProfile(to: stored.id)
                                } label: {
                                    HStack {
                                        Text(stored.meta.name)
                                        if stored.meta.hasPin {
                                            Image(systemName: "lock.fill")
                                        }
                                    }
                                }
                            }
                        }
                    } label: {
                        Label("Switch Profile", systemImage: "person.2")
                    }
                    .lumenfinButton(.secondary)
                }
            }
            .padding(.horizontal, 28)
            .padding(.vertical, 30)
            .nativeGlassSurface(in: RoundedRectangle(cornerRadius: 24))
            .padding(.horizontal, 24)
        }
    }

}

private struct VerifyLaunchOptions: Sendable {
    let addonManifestURL: String?
    let tab: AppTab?
    let playURL: URL?
    let playTitle: String?
    let subtitleURL: URL?
    let showStats: Bool

    static func parse(arguments: [String]) -> VerifyLaunchOptions {
        var addonManifestURL: String?
        var tab: AppTab?
        var playURL: URL?
        var playTitle: String?
        var subtitleURL: URL?
        var showStats = false

        var index = 1
        while index < arguments.count {
            let arg = arguments[index]
            let (flag, inlineValue): (String, String?) = {
                guard let eqIndex = arg.firstIndex(of: "=") else {
                    return (arg, nil)
                }
                let key = String(arg[..<eqIndex])
                let val = String(arg[arg.index(after: eqIndex)...])
                return (key, val)
            }()

            func consumeValue() -> String? {
                if let inlineValue {
                    let trimmed = inlineValue.trimmingCharacters(in: .whitespacesAndNewlines)
                    return trimmed.isEmpty ? nil : trimmed
                }
                guard index + 1 < arguments.count else { return nil }
                let next = arguments[index + 1]
                guard !next.hasPrefix("--") else { return nil }
                index += 1
                let trimmed = next.trimmingCharacters(in: .whitespacesAndNewlines)
                return trimmed.isEmpty ? nil : trimmed
            }

            switch flag {
            case "--verify-addon":
                addonManifestURL = consumeValue()
            case "--verify-tab":
                if let rawTab = consumeValue()?.lowercased() {
                    switch rawTab {
                    case "board", "home":
                        tab = .home
                    case "discover":
                        tab = .discover
                    case "library", "watchlist":
                        tab = .library
                    case "calendar":
                        tab = .calendar
                    case "search":
                        tab = .search
                    case "addons", "add-ons", "settings":
                        tab = .addons
                    default:
                        break
                    }
                }
            case "--verify-play-url":
                if let rawURL = consumeValue(), let parsed = URL(string: rawURL), parsed.scheme != nil {
                    playURL = parsed
                }
            case "--verify-play-title":
                playTitle = consumeValue()
            case "--verify-sub-url":
                if let rawURL = consumeValue(), let parsed = URL(string: rawURL), parsed.scheme != nil {
                    subtitleURL = parsed
                }
            case "--verify-show-stats":
                if let inlineValue {
                    let normalized = inlineValue.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                    showStats = !["0", "false", "no", "off"].contains(normalized)
                } else {
                    showStats = true
                }
            default:
                break
            }

            index += 1
        }

        return VerifyLaunchOptions(
            addonManifestURL: addonManifestURL,
            tab: tab,
            playURL: playURL,
            playTitle: playTitle,
            subtitleURL: subtitleURL,
            showStats: showStats
        )
    }
}
