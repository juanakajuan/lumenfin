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

    public init() {}

    public func openTab(_ tab: AppTab) {
        selectedTab = tab
    }

    public func openDiscover(kind: String? = nil, genre: String? = nil) {
        pendingDiscoverKind = kind
        pendingDiscoverGenre = genre
        selectedTab = .discover
    }

    public func openSearch(query: String) {
        pendingSearchQuery = query
        selectedTab = .search
    }

    public func openSettings() {
        selectedTab = .addons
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
                .preferredColorScheme(.dark)
        }
    }
}

public struct RootTabView: View {
    @Environment(AppStore.self) private var store
    @Environment(\.scenePhase) private var scenePhase

    @State private var router = AppNavigationRouter()
    @Namespace private var tabNamespace

    public init() {}

    public var body: some View {
        @Bindable var bindableStore = store

        ZStack(alignment: .bottom) {
            LumenfinTheme.pageBackgroundGradient
                .ignoresSafeArea()

            Group {
                switch router.selectedTab {
                case .home:
                    HomeView()
                case .discover:
                    DiscoverView()
                case .library:
                    LibraryView()
                case .calendar:
                    CalendarView()
                case .search:
                    SearchView()
                case .addons:
                    AddonsSettingsView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            floatingTabBar
                .padding(.horizontal, 12)
                .padding(.bottom, 10)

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
            if let engine = verifyOptions.engine {
                store.verifyEngineOverride = engine
            }
            if let tab = verifyOptions.tab {
                router.openTab(tab)
            }

            if let playURL = verifyOptions.playURL {
                let title = verifyOptions.playTitle ?? "Verify Stream"
                let meta = MediaMeta(
                    id: "verify::\(playURL.absoluteString)",
                    kind: "movie",
                    name: title
                )
                let stream = StreamSource(
                    addonName: "Verify Fixture",
                    name: title,
                    description: "MKV Verification Stream",
                    label: title,
                    url: playURL
                )
                OrientationManager.shared.lock(.landscape)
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

            if let addonURL = verifyOptions.addonManifestURL {
                await store.installAddon(from: addonURL)
            }
        }
        .task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(30))
                guard !Task.isCancelled else { break }
                store.checkInactivityLock(activelyPlaying: store.activePlayback != nil)
            }
        }
        .onChange(of: scenePhase, initial: true) { _, newPhase in
            guard newPhase == .active else { return }
            store.checkInactivityLock(activelyPlaying: store.activePlayback != nil)
            OrientationManager.shared.lock(store.activePlayback != nil ? .landscape : .portrait)
            store.startSyncPollingIfNeeded()
            Task {
                await store.syncNow()
            }
        }
        .onChange(of: store.activePlayback?.id) { _, newSessionId in
            OrientationManager.shared.lock(newSessionId != nil ? .landscape : .portrait)
        }
        .fullScreenCover(
            item: $bindableStore.activePlayback,
            onDismiss: {
                if store.activePlayback == nil {
                    OrientationManager.shared.lock(.portrait)
                }
            }
        ) { session in
            PlayerView(session: session)
                .id(session.id)
                .onAppear {
                    OrientationManager.shared.lock(.landscape)
                }
        }
    }

    private var floatingTabBar: some View {
        HStack(spacing: 2) {
            ForEach(AppTab.primaryTabs) { tab in
                tabPillButton(tab: tab, compact: false)
            }

            Rectangle()
                .fill(LumenfinTheme.borderMedium)
                .frame(width: 1, height: 22)
                .padding(.horizontal, 4)

            tabPillButton(tab: .search, compact: true)
            tabPillButton(tab: .addons, compact: true)
        }
        .padding(4)
        .background(
            Capsule()
                .fill(LumenfinTheme.glassNavGradient)
                .overlay(
                    Capsule()
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.42), radius: 18, y: 8)
                .shadow(color: Color.black.opacity(0.25), radius: 5, y: 2)
        )
    }

    private func tabPillButton(tab: AppTab, compact: Bool) -> some View {
        let isSelected = router.selectedTab == tab
        return Button {
            withAnimation(.spring(response: 0.30, dampingFraction: 0.80)) {
                router.openTab(tab)
            }
        } label: {
            Group {
                if compact {
                    Image(systemName: isSelected ? tab.systemImage : tab.outlineSystemImage)
                        .font(.system(size: 16, weight: .semibold))
                        .frame(width: 44, height: 38)
                } else {
                    VStack(spacing: 2) {
                        Image(systemName: isSelected ? tab.systemImage : tab.outlineSystemImage)
                            .font(.system(size: 16, weight: .semibold))
                        Text(tab.title)
                            .font(.system(size: 9.5, weight: isSelected ? .semibold : .medium))
                            .lineLimit(1)
                            .minimumScaleFactor(0.85)
                    }
                    .frame(maxWidth: .infinity)
                    .frame(height: 38)
                    .padding(.horizontal, 4)
                }
            }
            .foregroundStyle(isSelected ? LumenfinTheme.fgPrimary : LumenfinTheme.fgSecondary)
            .background {
                if isSelected {
                    Capsule()
                        .fill(LumenfinTheme.accent)
                        .matchedGeometryEffect(id: "activeTabPill", in: tabNamespace)
                }
            }
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(tab.title)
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
                    router.openSettings()
                } label: {
                    Label("Add-ons & Settings", systemImage: "gearshape")
                }
            }
        } label: {
            ZStack(alignment: .bottomTrailing) {
                Circle()
                    .fill(active.avatarColor.swiftUIColor)
                    .frame(width: 34, height: 34)
                    .overlay {
                        Text(active.initials)
                            .font(.system(size: 12, weight: .bold))
                            .foregroundStyle(Color.white)
                    }
                    .overlay {
                        Circle()
                            .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1.5)
                    }

                if active.hasPin {
                    Circle()
                        .fill(LumenfinTheme.notice)
                        .frame(width: 10, height: 10)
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
    @State private var shakeOffset: CGFloat = 0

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

                VStack(spacing: 10) {
                    HStack(spacing: 16) {
                        ForEach(0..<4, id: \.self) { index in
                            let filled = index < enteredPin.count
                            Circle()
                                .fill(
                                    errorMessage != nil
                                        ? LumenfinTheme.danger
                                        : (filled ? LumenfinTheme.accent : LumenfinTheme.surfaceStrong)
                                )
                                .frame(width: 14, height: 14)
                                .overlay {
                                    Circle()
                                        .strokeBorder(
                                            errorMessage != nil
                                                ? LumenfinTheme.dangerBorder
                                                : LumenfinTheme.borderGlass,
                                            lineWidth: 1
                                        )
                                }
                        }
                    }
                    .offset(x: shakeOffset)

                    Text(errorMessage ?? " ")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(LumenfinTheme.danger)
                        .frame(height: 16)
                }

                VStack(spacing: 12) {
                    keypadRow(["1", "2", "3"])
                    keypadRow(["4", "5", "6"])
                    keypadRow(["7", "8", "9"])
                    HStack(spacing: 16) {
                        Color.clear
                            .frame(width: 68, height: 54)

                        digitButton("0")

                        Button {
                            deleteLastDigit()
                        } label: {
                            Image(systemName: "delete.left")
                                .font(.system(size: 19, weight: .semibold))
                                .foregroundStyle(
                                    enteredPin.isEmpty ? LumenfinTheme.fgMuted : LumenfinTheme.fgPrimary
                                )
                                .frame(width: 68, height: 54)
                                .background(
                                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                                        .fill(LumenfinTheme.surface)
                                )
                        }
                        .buttonStyle(.plain)
                        .disabled(enteredPin.isEmpty)
                        .accessibilityLabel("Backspace")
                    }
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
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 8)
                            .background(
                                Capsule()
                                    .fill(LumenfinTheme.surface)
                                    .overlay(
                                        Capsule()
                                            .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                    )
                            )
                    }
                }
            }
            .padding(.horizontal, 28)
            .padding(.vertical, 30)
            .lumenfinGlassModal(cornerRadius: 24)
            .padding(.horizontal, 24)
        }
    }

    private func keypadRow(_ digits: [String]) -> some View {
        HStack(spacing: 16) {
            ForEach(digits, id: \.self) { digit in
                digitButton(digit)
            }
        }
    }

    private func digitButton(_ digit: String) -> some View {
        Button {
            appendDigit(digit)
        } label: {
            Text(digit)
                .font(.system(size: 22, weight: .semibold).monospacedDigit())
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .frame(width: 68, height: 54)
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(LumenfinTheme.surfaceHover)
                        .overlay(
                            RoundedRectangle(cornerRadius: 14, style: .continuous)
                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                        )
                )
        }
        .buttonStyle(.plain)
    }

    private func appendDigit(_ digit: String) {
        guard enteredPin.count < 4 else { return }
        errorMessage = nil
        enteredPin.append(digit)
        guard enteredPin.count == 4 else { return }

        let candidate = enteredPin
        if store.unlockWithPin(candidate) {
            enteredPin = ""
            errorMessage = nil
        } else {
            errorMessage = "Incorrect PIN. Try again."
            triggerShake()
            Task {
                try? await Task.sleep(for: .milliseconds(320))
                enteredPin = ""
            }
        }
    }

    private func deleteLastDigit() {
        guard !enteredPin.isEmpty else { return }
        enteredPin.removeLast()
        errorMessage = nil
    }

    private func triggerShake() {
        withAnimation(.easeInOut(duration: 0.06)) {
            shakeOffset = -10
        }
        Task {
            try? await Task.sleep(for: .milliseconds(60))
            withAnimation(.easeInOut(duration: 0.06)) {
                shakeOffset = 10
            }
            try? await Task.sleep(for: .milliseconds(60))
            withAnimation(.easeInOut(duration: 0.06)) {
                shakeOffset = -6
            }
            try? await Task.sleep(for: .milliseconds(60))
            withAnimation(.spring(response: 0.2, dampingFraction: 0.7)) {
                shakeOffset = 0
            }
        }
    }
}

private struct VerifyLaunchOptions: Sendable {
    let addonManifestURL: String?
    let tab: AppTab?
    let playURL: URL?
    let playTitle: String?
    let showStats: Bool
    let engine: InternalPlayerEngine?

    static func parse(arguments: [String]) -> VerifyLaunchOptions {
        var addonManifestURL: String?
        var tab: AppTab?
        var playURL: URL?
        var playTitle: String?
        var showStats = false
        var engine: InternalPlayerEngine?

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
                    case "library":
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
            case "--verify-show-stats":
                if let inlineValue {
                    let normalized = inlineValue.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
                    showStats = !["0", "false", "no", "off"].contains(normalized)
                } else {
                    showStats = true
                }
            case "--verify-engine":
                if let rawEngine = consumeValue()?.lowercased() {
                    switch rawEngine {
                    case "ksplayer", "ks", "ks_player":
                        engine = .ksPlayer
                    case "avplayer", "av", "apple", "native":
                        engine = .avPlayer
                    default:
                        break
                    }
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
            showStats: showStats,
            engine: engine
        )
    }
}
