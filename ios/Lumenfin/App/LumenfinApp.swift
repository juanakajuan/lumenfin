import Foundation
import SwiftUI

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

    @State private var selectedTab: AppTab = .home
    @Namespace private var tabNamespace

    public init() {}

    public var body: some View {
        @Bindable var bindableStore = store

        ZStack(alignment: .bottom) {
            LumenfinTheme.bgPrimary
                .ignoresSafeArea()

            Group {
                switch selectedTab {
                case .home:
                    HomeView()
                case .discover:
                    DiscoverView()
                case .search:
                    SearchView()
                case .library:
                    LibraryView()
                case .addons:
                    AddonsSettingsView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            floatingTabBar
                .padding(.horizontal, 12)
                .padding(.bottom, 10)
        }
        .task {
            let verifyOptions = VerifyLaunchOptions.parse(arguments: ProcessInfo.processInfo.arguments)
            if verifyOptions.showStats {
                store.verifyShowTelemetry = true
            }
            if let engine = verifyOptions.engine {
                store.verifyEngineOverride = engine
            }
            if let tab = verifyOptions.tab {
                selectedTab = tab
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
        .onChange(of: scenePhase, initial: true) { _, newPhase in
            guard newPhase == .active else { return }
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
            ForEach(AppTab.allCases) { tab in
                let isSelected = selectedTab == tab
                Button {
                    withAnimation(.spring(response: 0.32, dampingFraction: 0.78)) {
                        selectedTab = tab
                    }
                } label: {
                    VStack(spacing: 3) {
                        Image(systemName: tab.systemImage)
                            .font(.system(size: 15, weight: .semibold))
                        Text(tab.title)
                            .font(.system(size: 10, weight: isSelected ? .semibold : .medium))
                            .lineLimit(1)
                            .minimumScaleFactor(0.85)
                    }
                    .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgSecondary)
                    .frame(maxWidth: .infinity)
                    .padding(.horizontal, 4)
                    .padding(.vertical, 8)
                    .background {
                        if isSelected {
                            Capsule()
                                .fill(LumenfinTheme.accent)
                                .matchedGeometryEffect(id: "activeTabPill", in: tabNamespace)
                                .shadow(color: LumenfinTheme.accent.opacity(0.4), radius: 10, y: 2)
                        }
                    }
                    .contentShape(Capsule())
                }
                .buttonStyle(.plain)
            }
        }
        .padding(5)
        .background(
            Capsule()
                .fill(LumenfinTheme.glassNavGradient)
                .overlay(
                    Capsule()
                        .strokeBorder(LumenfinTheme.borderGlass, lineWidth: 1)
                )
                .shadow(color: Color.black.opacity(0.45), radius: 18, y: 8)
        )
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
                    case "search":
                        tab = .search
                    case "library":
                        tab = .library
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
