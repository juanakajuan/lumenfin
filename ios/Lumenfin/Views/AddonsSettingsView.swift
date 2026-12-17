import SwiftUI
import UIKit

public struct AddonsSettingsView: View {
    @Environment(AppStore.self) private var store
    @Environment(\.openURL) private var openURL

    private enum SyncAuthMode: String, CaseIterable, Identifiable {
        case signIn
        case createAccount

        var id: String { rawValue }

        var title: String {
            switch self {
            case .signIn: return "Sign In"
            case .createAccount: return "Create Account"
            }
        }
    }

    private enum AddonCatalogTab: String, CaseIterable, Identifiable {
        case installed
        case official
        case community

        var id: String { rawValue }

        var title: String {
            switch self {
            case .installed: return "Installed"
            case .official: return "Official"
            case .community: return "Community"
            }
        }
    }

    private enum AddonTypeFilter: String, CaseIterable, Identifiable {
        case all
        case movie
        case series
        case channel
        case subtitles

        var id: String { rawValue }

        var title: String {
            switch self {
            case .all: return "All"
            case .movie: return "Movie"
            case .series: return "Series"
            case .channel: return "Channel"
            case .subtitles: return "Subtitles"
            }
        }
    }

    private struct LanguageOption: Identifiable, Hashable {
        let code: String
        let label: String
        var id: String { code.isEmpty ? "default" : code }
    }

    private struct ExportedFileItem: Identifiable {
        let id = UUID()
        let url: URL
    }

    private static let openSubtitlesManifestURL = "https://opensubtitles-v3.strem.io/manifest.json"
    private static let stremioTermsURL = URL(string: "https://www.stremio.com/tos")!
    private static let stremioPrivacyURL = URL(string: "https://www.stremio.com/privacy")!

    private let seekIntervalOptions: [Int] = [5, 10, 15, 20, 30]
    private let playbackSpeedOptions: [Double] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5]
    private let nextVideoCountdownOptions: [Int] = [0, 5, 10, 15, 20, 30]
    private let languageOptions: [LanguageOption] = [
        LanguageOption(code: "", label: "Default"),
        LanguageOption(code: "eng", label: "English"),
        LanguageOption(code: "spa", label: "Spanish"),
        LanguageOption(code: "fra", label: "French"),
        LanguageOption(code: "deu", label: "German"),
        LanguageOption(code: "jpn", label: "Japanese"),
        LanguageOption(code: "por", label: "Portuguese"),
        LanguageOption(code: "ita", label: "Italian"),
        LanguageOption(code: "kor", label: "Korean"),
        LanguageOption(code: "zho", label: "Chinese"),
    ]

    // Settings Search
    @State private var settingsSearchQuery = ""

    // Add-ons state
    @State private var manifestInput = ""
    @State private var addonTab: AddonCatalogTab = .installed
    @State private var addonSearchQuery = ""
    @State private var addonTypeFilter: AddonTypeFilter = .all
    @State private var officialListings: [AddonListing] = []
    @State private var communityListings: [AddonListing] = []
    @State private var isLoadingDirectory = false
    @State private var directoryError: String?
    @State private var selectedAddonDetail: AddonDetailItem?

    // Lumenfin Sync state
    @State private var syncAuthMode: SyncAuthMode = .signIn
    @State private var syncServerURLInput = ""
    @State private var syncEmailInput = ""
    @State private var syncPasswordInput = ""
    @State private var syncConfirmPasswordInput = ""
    @State private var isSubmittingSyncAuth = false
    @State private var isSigningOutSync = false
    @State private var isExportingData = false
    @State private var exportErrorMessage: String?
    @State private var exportedFile: ExportedFileItem?

    // Stremio state
    @State private var stremioEmailInput = ""
    @State private var stremioPasswordInput = ""
    @State private var isStremioFormExpanded = false
    @State private var isSigningInStremio = false
    @State private var isSyncingStremio = false
    @State private var stremioStatusMessage: String?
    @State private var stremioErrorMessage: String?

    // Sheets & Alerts
    @State private var showCreateProfileSheet = false
    @State private var editingProfile: ProfileMeta?
    @State private var deletingProfile: ProfileMeta?
    @State private var pinSetupProfile: ProfileMeta?
    @State private var showCloneAddonsSheet = false
    @State private var showChangePasswordSheet = false
    @State private var showActiveSessionsSheet = false
    @State private var showClearCloudHistorySheet = false
    @State private var showDeleteAccountSheet = false
    @State private var showStremioDeviceLinkSheet = false
    @State private var showClearHistoryAlert = false
    @State private var diagnosticsCopied = false

    public init() {}

    private var trimmedSettingsQuery: String {
        settingsSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func matchesSearch(_ keywords: String...) -> Bool {
        let query = trimmedSettingsQuery
        guard !query.isEmpty else { return true }
        return keywords.contains { $0.localizedCaseInsensitiveContains(query) }
    }

    private var showProfilesCard: Bool {
        matchesSearch("profile", "profiles", "pin", "lock", "timeout", "clone", "admin", "switch", "avatar")
    }

    private var showInterfaceCard: Bool {
        matchesSearch("interface", "spotlight", "autoplay", "blur", "spoiler", "unwatched", "appearance")
    }

    private var showAudioPlaybackCard: Bool {
        matchesSearch(
            "audio", "playback", "player", "engine", "ksplayer", "avplayer", "preferred",
            "infuse", "vlc", "seek", "interval", "hdr", "aspect", "fill", "leveler",
            "channels", "stereo", "surround", "5.1", "7.1", "speed", "clock", "debug",
            "stats", "telemetry", "next episode", "countdown", "language"
        )
    }

    private var showSubtitlesCard: Bool {
        matchesSearch(
            "subtitles", "captions", "language", "font", "size", "bold", "color", "silver",
            "background", "opacity", "outline", "vertical", "position", "ass", "styling"
        )
    }

    private var showAddonsCard: Bool {
        matchesSearch(
            "add-ons", "addons", "install", "manifest", "cinemeta", "opensubtitles",
            "official", "community", "directory", "catalog", "stream", "presets"
        )
    }

    private var showSyncCard: Bool {
        matchesSearch(
            "account", "sync", "cloud", "lumenfin", "password", "sessions", "devices",
            "export", "json", "delete account", "clear cloud history", "server"
        )
    }

    private var showStremioCard: Bool {
        matchesSearch("stremio", "link", "device", "code", "import", "library")
    }

    private var showWatchHistoryCard: Bool {
        matchesSearch("watch history", "clear history", "continue watching", "progress")
    }

    private var showHelpAboutCard: Bool {
        matchesSearch(
            "help", "about", "version", "build", "diagnostic", "copy", "protocol",
            "terms", "privacy", "legal", "ksplayer", "avplayer"
        )
    }

    private var anySectionVisible: Bool {
        showProfilesCard || showInterfaceCard || showAudioPlaybackCard || showSubtitlesCard
            || showAddonsCard || showSyncCard || showStremioCard || showWatchHistoryCard
            || showHelpAboutCard
    }

    public var body: some View {
        NavigationStack {
            ZStack {
                LumenfinTheme.pageBackgroundGradient
                    .ignoresSafeArea()

                ScrollView {
                    VStack(spacing: 18) {
                        settingsSearchBar

                        if showProfilesCard {
                            profilesCard
                        }
                        if showInterfaceCard {
                            interfaceCard
                        }
                        if showAudioPlaybackCard {
                            audioAndPlaybackCard
                        }
                        if showSubtitlesCard {
                            subtitlesCard
                        }
                        if showAddonsCard {
                            addonsManagementSection
                        }
                        if showSyncCard {
                            lumenfinSyncCard
                        }
                        if showStremioCard {
                            stremioAccountCard
                        }
                        if showWatchHistoryCard {
                            clearWatchHistoryCard
                        }
                        if showHelpAboutCard {
                            helpAndAboutCard
                        }

                        if !anySectionVisible {
                            Text("No settings match \"\(trimmedSettingsQuery)\".")
                                .font(.subheadline)
                                .foregroundStyle(LumenfinTheme.fgTertiary)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(16)
                                .lumenfinGlassCard(cornerRadius: 16)
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 12)
                    .padding(.bottom, 120)
                }
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.large)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .onAppear {
                if syncServerURLInput.isEmpty {
                    syncServerURLInput = store.syncServerURL
                }
            }
            .alert("Clear Watch History?", isPresented: $showClearHistoryAlert) {
                Button("Cancel", role: .cancel) {}
                Button("Clear History", role: .destructive) {
                    store.clearHistory()
                }
            } message: {
                Text("This removes all saved playback positions and Continue Watching items on this device.")
            }
            .sheet(isPresented: $showCreateProfileSheet) {
                CreateProfileSheet()
            }
            .sheet(item: $editingProfile) { profile in
                EditProfileSheet(profile: profile)
            }
            .sheet(item: $deletingProfile) { profile in
                DeleteProfileSheet(profile: profile, counts: store.profileCounts(for: profile.id))
            }
            .sheet(item: $pinSetupProfile) { profile in
                PinSetupSheet(profile: profile)
            }
            .sheet(isPresented: $showCloneAddonsSheet) {
                let targets = store.profiles
                    .map(\.meta)
                    .filter { $0.id != store.activeProfileId }
                CloneAddonsSheet(sourceProfile: store.activeProfile, targetProfiles: targets)
            }
            .sheet(isPresented: $showChangePasswordSheet) {
                ChangePasswordSheet()
            }
            .sheet(isPresented: $showActiveSessionsSheet) {
                ActiveSessionsSheet()
            }
            .sheet(isPresented: $showClearCloudHistorySheet) {
                ClearCloudHistorySheet()
            }
            .sheet(isPresented: $showDeleteAccountSheet) {
                DeleteAccountSheet()
            }
            .sheet(isPresented: $showStremioDeviceLinkSheet) {
                StremioDeviceLinkSheet()
            }
            .sheet(item: $selectedAddonDetail) { item in
                AddonDetailSheet(item: item)
            }
            .sheet(item: $exportedFile) { file in
                ActivityShareSheet(activityItems: [file.url])
            }
        }
    }

    // MARK: - Settings Search Bar

    private var settingsSearchBar: some View {
        HStack(spacing: 10) {
            Image(systemName: "magnifyingglass")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgTertiary)

            TextField("Search settings, add-ons, sync, profiles...", text: $settingsSearchQuery)
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()

            if !settingsSearchQuery.isEmpty {
                Button {
                    settingsSearchQuery = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Clear settings search")
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 11)
        .lumenfinGlassCard(cornerRadius: 14)
    }

    // MARK: - Manage Profiles Card

    private var profilesCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Manage Profiles", systemImage: "person.2.fill")
                    .font(.headline.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer()

                Button {
                    showCreateProfileSheet = true
                } label: {
                    Label("New", systemImage: "plus")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(Capsule().fill(LumenfinTheme.accent))
                }
                .buttonStyle(.plain)
            }

            VStack(spacing: 10) {
                ForEach(store.profiles) { stored in
                    profileRow(stored.meta)
                }
            }

            Divider().overlay(LumenfinTheme.borderSubtle)

            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    Button {
                        pinSetupProfile = store.activeProfile
                    } label: {
                        Label(
                            store.activeProfile.hasPin ? "Manage PIN" : "Set PIN",
                            systemImage: store.activeProfile.hasPin ? "lock.fill" : "lock.open"
                        )
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 10)
                        .background(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .fill(LumenfinTheme.surfaceHover)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                )
                        )
                    }
                    .buttonStyle(.plain)

                    if store.activeProfile.hasPin {
                        Button {
                            store.lockActiveProfile()
                        } label: {
                            Label("Lock Now", systemImage: "lock.shield.fill")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.notice)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 10)
                                .background(
                                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                                        .fill(LumenfinTheme.warningSoft)
                                        .overlay(
                                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                                .strokeBorder(LumenfinTheme.warningBorder, lineWidth: 1)
                                        )
                                )
                        }
                        .buttonStyle(.plain)
                    }

                    if store.profiles.count > 1 {
                        Button {
                            showCloneAddonsSheet = true
                        } label: {
                            Label("Clone Add-ons", systemImage: "doc.on.doc")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 10)
                                .background(
                                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                                        .fill(LumenfinTheme.surfaceHover)
                                        .overlay(
                                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                        )
                                )
                        }
                        .buttonStyle(.plain)
                    }
                }

                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Auto-Lock Timeout")
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Text("Lock PIN-protected active profile after inactivity.")
                            .font(.caption)
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                    }

                    Spacer(minLength: 8)

                    Picker(
                        "Auto-Lock Timeout",
                        selection: Binding(
                            get: { store.activeProfile.lockTimeout },
                            set: { store.setProfileLockTimeout(id: store.activeProfileId, timeout: $0) }
                        )
                    ) {
                        ForEach(ProfileLockTimeout.allCases) { timeout in
                            Text(timeout.label).tag(timeout)
                        }
                    }
                    .pickerStyle(.menu)
                    .tint(LumenfinTheme.accent)
                }
            }
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private func profileRow(_ profile: ProfileMeta) -> some View {
        let isActive = profile.id == store.activeProfileId
        let counts = store.profileCounts(for: profile.id)

        return HStack(alignment: .center, spacing: 12) {
            Circle()
                .fill(profile.avatarColor.swiftUIColor)
                .frame(width: 40, height: 40)
                .overlay {
                    Text(profile.initials)
                        .font(.caption.weight(.bold))
                        .foregroundStyle(.white)
                }
                .overlay(
                    Circle()
                        .strokeBorder(isActive ? LumenfinTheme.borderActive : Color.clear, lineWidth: 2)
                )

            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text(profile.name)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .lineLimit(1)

                    if isActive {
                        badgePill("Active", fg: LumenfinTheme.action, bg: LumenfinTheme.actionSoft, border: LumenfinTheme.actionBorder)
                    }
                    if profile.isAdmin {
                        badgePill("Admin", fg: LumenfinTheme.accent, bg: LumenfinTheme.accentSoft, border: LumenfinTheme.accentBorder)
                    }
                    if profile.hasPin {
                        badgePill("PIN", fg: LumenfinTheme.notice, bg: LumenfinTheme.warningSoft, border: LumenfinTheme.warningBorder)
                    }
                }

                Text("\(counts.libraryCount) library · \(counts.historyCount) history · \(counts.addonCount) add-ons")
                    .font(.caption2)
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }

            Spacer(minLength: 4)

            HStack(spacing: 6) {
                if !isActive {
                    Button {
                        store.switchProfile(to: profile.id)
                    } label: {
                        Text("Switch")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.white)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(Capsule().fill(LumenfinTheme.accent))
                    }
                    .buttonStyle(.plain)
                }

                Button {
                    editingProfile = profile
                } label: {
                    Image(systemName: "pencil")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .frame(width: 30, height: 30)
                        .background(Circle().fill(LumenfinTheme.surfaceHover))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Edit \(profile.name)")

                if store.profiles.count > 1 {
                    Button(role: .destructive) {
                        deletingProfile = profile
                    } label: {
                        Image(systemName: "trash")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.danger)
                            .frame(width: 30, height: 30)
                            .background(Circle().fill(LumenfinTheme.dangerSoft))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Delete \(profile.name)")
                }
            }
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(isActive ? LumenfinTheme.surfaceHover : LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(isActive ? LumenfinTheme.borderGlass : LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    // MARK: - Interface Card

    private var interfaceCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("Interface", systemImage: "sparkles.rectangle.stack")
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Toggle(
                isOn: Binding(
                    get: { store.showSpotlight },
                    set: { store.showSpotlight = $0 }
                )
            ) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Show Spotlight")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text("Display the featured hero banner at the top of Board.")
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
            }
            .tint(LumenfinTheme.accent)

            Divider().overlay(LumenfinTheme.borderSubtle)

            Toggle(
                isOn: Binding(
                    get: { store.spotlightAutoplay },
                    set: { store.spotlightAutoplay = $0 }
                )
            ) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Spotlight Autoplay")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text("Automatically rotate featured titles on Board.")
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
            }
            .tint(LumenfinTheme.accent)

            Divider().overlay(LumenfinTheme.borderSubtle)

            Toggle(
                isOn: Binding(
                    get: { store.blurUnwatched },
                    set: { store.blurUnwatched = $0 }
                )
            ) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Blur unwatched episode images")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text("Hide episode thumbnail spoilers until marked watched.")
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
            }
            .tint(LumenfinTheme.accent)
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    // MARK: - Audio & Playback Card

    private var audioAndPlaybackCard: some View {
        VStack(alignment: .leading, spacing: 16) {
            Label("Audio & Playback", systemImage: "play.tv.fill")
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            internalPlayerEngineSection

            Divider().overlay(LumenfinTheme.borderSubtle)

            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Preferred Player")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text("Use in-app Lumenfin Player or hand off to an external app.")
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
                Spacer(minLength: 12)
                Picker(
                    "Preferred Player",
                    selection: Binding(
                        get: { store.preferredPlayer },
                        set: { store.preferredPlayer = $0 }
                    )
                ) {
                    ForEach(PreferredPlayer.allCases) { player in
                        Text(player.label).tag(player)
                    }
                }
                .pickerStyle(.menu)
                .tint(LumenfinTheme.accent)
            }

            Divider().overlay(LumenfinTheme.borderSubtle)

            languagePickerRow(
                title: "Primary Audio Language",
                selection: Binding(
                    get: { store.primaryAudioLanguage },
                    set: { store.primaryAudioLanguage = $0 }
                )
            )

            languagePickerRow(
                title: "Secondary Audio Language",
                selection: Binding(
                    get: { store.secondaryAudioLanguage },
                    set: { store.secondaryAudioLanguage = $0 }
                )
            )

            Divider().overlay(LumenfinTheme.borderSubtle)

            VStack(alignment: .leading, spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Audio Channels")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text(store.audioChannels.summary)
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }

                HStack(spacing: 8) {
                    ForEach(AudioChannels.allCases) { channels in
                        let isSelected = store.audioChannels == channels
                        selectableCapsuleButton(
                            title: channels.label,
                            isSelected: isSelected
                        ) {
                            withAnimation(.snappy(duration: 0.18)) {
                                store.audioChannels = channels
                            }
                        }
                    }
                }
            }

            Divider().overlay(LumenfinTheme.borderSubtle)

            VStack(alignment: .leading, spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Audio Leveler")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text(store.audioLeveler.summary)
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }

                HStack(spacing: 8) {
                    ForEach(AudioLeveler.allCases) { level in
                        selectableCapsuleButton(
                            title: level.label,
                            isSelected: store.audioLeveler == level
                        ) {
                            withAnimation(.snappy(duration: 0.18)) {
                                store.audioLeveler = level
                            }
                        }
                    }
                }
            }

            Divider().overlay(LumenfinTheme.borderSubtle)

            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("HDR Output Mode")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text(store.hdrMode.summary)
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
                Spacer(minLength: 12)
                Picker(
                    "HDR Output Mode",
                    selection: Binding(
                        get: { store.hdrMode },
                        set: { store.hdrMode = $0 }
                    )
                ) {
                    ForEach(HDRMode.allCases) { mode in
                        Text(mode.label).tag(mode)
                    }
                }
                .pickerStyle(.menu)
                .tint(LumenfinTheme.accent)
            }

            Divider().overlay(LumenfinTheme.borderSubtle)

            VStack(alignment: .leading, spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Video Aspect")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text("Fit full frame with letterboxing or fill the entire screen.")
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }

                HStack(spacing: 8) {
                    ForEach(VideoFillMode.allCases) { mode in
                        selectableCapsuleButton(
                            title: mode.label,
                            isSelected: store.videoFillMode == mode
                        ) {
                            withAnimation(.snappy(duration: 0.18)) {
                                store.videoFillMode = mode
                            }
                        }
                    }
                }
            }

            Divider().overlay(LumenfinTheme.borderSubtle)

            HStack {
                Text("Default Playback Speed")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                Spacer()
                Picker(
                    "Default Playback Speed",
                    selection: Binding(
                        get: { store.defaultPlaybackSpeed },
                        set: { store.defaultPlaybackSpeed = $0 }
                    )
                ) {
                    ForEach(playbackSpeedOptions, id: \.self) { speed in
                        Text(formattedSpeed(speed)).tag(speed)
                    }
                }
                .pickerStyle(.menu)
                .tint(LumenfinTheme.accent)
            }

            Divider().overlay(LumenfinTheme.borderSubtle)

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("Seek Interval")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Spacer()
                    Text("\(store.seekIntervalSeconds)s")
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }

                HStack(spacing: 8) {
                    ForEach(seekIntervalOptions, id: \.self) { seconds in
                        selectableCapsuleButton(
                            title: "\(seconds)s",
                            isSelected: store.seekIntervalSeconds == seconds
                        ) {
                            withAnimation(.snappy(duration: 0.18)) {
                                store.seekIntervalSeconds = seconds
                            }
                        }
                    }
                }
            }

            Divider().overlay(LumenfinTheme.borderSubtle)

            Toggle(
                isOn: Binding(
                    get: { store.showPlayerClock },
                    set: { store.showPlayerClock = $0 }
                )
            ) {
                Text("Show Clock in Player")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
            }
            .tint(LumenfinTheme.accent)

            Toggle(
                isOn: Binding(
                    get: { store.showPlayerStats },
                    set: { store.showPlayerStats = $0 }
                )
            ) {
                Text("Show Debug Overlay by Default")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
            }
            .tint(LumenfinTheme.accent)

            Toggle(
                isOn: Binding(
                    get: { store.autoplayNextEpisode },
                    set: { store.autoplayNextEpisode = $0 }
                )
            ) {
                Text("Auto-Play Next Episode")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
            }
            .tint(LumenfinTheme.accent)

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("Next Video Popup Duration")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Spacer()
                    Text(store.nextVideoCountdownSecs == 0 ? "Off" : "\(store.nextVideoCountdownSecs)s")
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }

                HStack(spacing: 6) {
                    ForEach(nextVideoCountdownOptions, id: \.self) { seconds in
                        selectableCapsuleButton(
                            title: seconds == 0 ? "Off" : "\(seconds)s",
                            isSelected: store.nextVideoCountdownSecs == seconds
                        ) {
                            withAnimation(.snappy(duration: 0.18)) {
                                store.nextVideoCountdownSecs = seconds
                            }
                        }
                    }
                }
            }
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private var internalPlayerEngineSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Internal Player Engine")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                Text("Choose the video engine used for in-app playback.")
                    .font(.caption)
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }

            VStack(spacing: 8) {
                ForEach(InternalPlayerEngine.allCases) { engine in
                    let isSelected = store.internalPlayerEngine == engine
                    Button {
                        withAnimation(.snappy(duration: 0.18)) {
                            store.internalPlayerEngine = engine
                        }
                    } label: {
                        HStack(spacing: 12) {
                            Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                                .font(.system(size: 18, weight: .semibold))
                                .foregroundStyle(isSelected ? LumenfinTheme.accent : LumenfinTheme.fgMuted)

                            VStack(alignment: .leading, spacing: 3) {
                                HStack(spacing: 6) {
                                    Text(engine.title)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(LumenfinTheme.fgPrimary)

                                    Text(engine.badge)
                                        .font(.caption2.weight(.semibold))
                                        .foregroundStyle(
                                            engine == .ksPlayer ? LumenfinTheme.accent : LumenfinTheme.fgSecondary
                                        )
                                        .padding(.horizontal, 7)
                                        .padding(.vertical, 2)
                                        .background(
                                            Capsule(style: .continuous)
                                                .fill(
                                                    engine == .ksPlayer
                                                        ? LumenfinTheme.accentSoft
                                                        : LumenfinTheme.surfaceStrong
                                                )
                                        )
                                        .overlay(
                                            Capsule(style: .continuous)
                                                .strokeBorder(
                                                    engine == .ksPlayer
                                                        ? LumenfinTheme.accentBorder
                                                        : LumenfinTheme.borderSubtle,
                                                    lineWidth: 1
                                                )
                                        )
                                }

                                Text(engine.subtitle)
                                    .font(.caption)
                                    .foregroundStyle(LumenfinTheme.fgSecondary)
                                    .lineLimit(1)
                            }

                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 11)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(isSelected ? LumenfinTheme.accentSoft : LumenfinTheme.surface)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(
                                    isSelected ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                    lineWidth: 1
                                )
                        )
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    // MARK: - Subtitles Card

    private var subtitlesCard: some View {
        let appearance = store.subtitleAppearance
        let fontSizePoints = Int(appearance.fontSize.rounded())
        let opacityPercent = Int((appearance.backgroundOpacity * 100).rounded())
        let verticalPos = Int(appearance.verticalMargin.rounded())

        return VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Subtitles", systemImage: "captions.bubble.fill")
                    .font(.headline.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer()

                if appearance != SubtitleAppearance()
                    || store.subtitleBackgroundColor != .translucentBlack
                    || store.subtitleOutlineColor != .black
                {
                    Button {
                        withAnimation(.snappy(duration: 0.18)) {
                            store.subtitleAppearance = SubtitleAppearance()
                            store.subtitleBackgroundColor = .translucentBlack
                            store.subtitleOutlineColor = .black
                        }
                    } label: {
                        Text("Reset")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.accent)
                    }
                    .buttonStyle(.plain)
                }
            }

            languagePickerRow(
                title: "Primary Subtitle Language",
                selection: Binding(
                    get: { store.primarySubLanguage },
                    set: { store.primarySubLanguage = $0 }
                )
            )

            languagePickerRow(
                title: "Secondary Subtitle Language",
                selection: Binding(
                    get: { store.secondarySubLanguage },
                    set: { store.secondarySubLanguage = $0 }
                )
            )

            Divider().overlay(LumenfinTheme.borderSubtle)

            subtitlePreviewStrip(appearance: appearance)

            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 8) {
                    Text("Font Size")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Spacer()

                    HStack(spacing: 6) {
                        Button {
                            updateSubtitleAppearance { $0.fontSize -= 2 }
                        } label: {
                            Image(systemName: "minus")
                                .font(.system(size: 11, weight: .bold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .frame(width: 26, height: 26)
                                .background(Circle().fill(LumenfinTheme.surfaceHover))
                        }
                        .buttonStyle(.plain)
                        .disabled(appearance.fontSize <= SubtitleAppearance.fontSizeRange.lowerBound)
                        .opacity(appearance.fontSize <= SubtitleAppearance.fontSizeRange.lowerBound ? 0.4 : 1)

                        Text("\(fontSizePoints) pt")
                            .font(.caption.weight(.semibold).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .frame(minWidth: 42)

                        Button {
                            updateSubtitleAppearance { $0.fontSize += 2 }
                        } label: {
                            Image(systemName: "plus")
                                .font(.system(size: 11, weight: .bold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .frame(width: 26, height: 26)
                                .background(Circle().fill(LumenfinTheme.surfaceHover))
                        }
                        .buttonStyle(.plain)
                        .disabled(appearance.fontSize >= SubtitleAppearance.fontSizeRange.upperBound)
                        .opacity(appearance.fontSize >= SubtitleAppearance.fontSizeRange.upperBound ? 0.4 : 1)
                    }
                }

                Slider(
                    value: Binding(
                        get: { store.subtitleAppearance.fontSize },
                        set: { newValue in updateSubtitleAppearance { $0.fontSize = newValue } }
                    ),
                    in: SubtitleAppearance.fontSizeRange,
                    step: 1
                )
                .tint(LumenfinTheme.accent)
            }

            Toggle(
                isOn: Binding(
                    get: { store.subtitleAppearance.isBold },
                    set: { newValue in updateSubtitleAppearance { $0.isBold = newValue } }
                )
            ) {
                Text("Bold Subtitles")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
            }
            .tint(LumenfinTheme.accent)

            VStack(alignment: .leading, spacing: 8) {
                Text("Text Color")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(SubtitleColorPreset.allCases) { preset in
                            let isSelected = appearance.color == preset
                            Button {
                                withAnimation(.snappy(duration: 0.18)) {
                                    updateSubtitleAppearance { $0.color = preset }
                                }
                            } label: {
                                HStack(spacing: 5) {
                                    Circle()
                                        .fill(Color(hex: preset.hexRGB))
                                        .frame(width: 10, height: 10)
                                        .overlay(
                                            Circle()
                                                .strokeBorder(Color.black.opacity(0.35), lineWidth: 0.75)
                                        )

                                    Text(preset.title)
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgSecondary)
                                }
                                .padding(.horizontal, 11)
                                .padding(.vertical, 8)
                                .background(
                                    Capsule(style: .continuous)
                                        .fill(isSelected ? LumenfinTheme.accentSoft : LumenfinTheme.surface)
                                        .overlay(
                                            Capsule(style: .continuous)
                                                .strokeBorder(
                                                    isSelected ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                                    lineWidth: 1
                                                )
                                        )
                                )
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }

            VStack(alignment: .leading, spacing: 8) {
                Text("Background Color")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(SubtitleBackgroundColor.allCases) { bgColor in
                            let isSelected = store.subtitleBackgroundColor == bgColor
                            Button {
                                withAnimation(.snappy(duration: 0.18)) {
                                    store.subtitleBackgroundColor = bgColor
                                }
                            } label: {
                                Text(bgColor.label)
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgSecondary)
                                    .padding(.horizontal, 12)
                                    .padding(.vertical, 8)
                                    .background(
                                        Capsule(style: .continuous)
                                            .fill(isSelected ? LumenfinTheme.accentSoft : LumenfinTheme.surface)
                                            .overlay(
                                                Capsule(style: .continuous)
                                                    .strokeBorder(
                                                        isSelected ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                                        lineWidth: 1
                                                    )
                                            )
                                    )
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }

            VStack(alignment: .leading, spacing: 8) {
                Text("Outline Color")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                HStack(spacing: 8) {
                    ForEach(SubtitleOutlineColor.allCases) { outline in
                        selectableCapsuleButton(
                            title: outline.label,
                            isSelected: store.subtitleOutlineColor == outline
                        ) {
                            withAnimation(.snappy(duration: 0.18)) {
                                store.subtitleOutlineColor = outline
                            }
                        }
                    }
                }
            }

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("Background Opacity")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Spacer()
                    Text("\(opacityPercent)%")
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }

                Slider(
                    value: Binding(
                        get: { store.subtitleAppearance.backgroundOpacity },
                        set: { newValue in updateSubtitleAppearance { $0.backgroundOpacity = newValue } }
                    ),
                    in: SubtitleAppearance.backgroundOpacityRange,
                    step: 0.05
                )
                .tint(LumenfinTheme.accent)
            }

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("Vertical Position")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Spacer()
                    Text("\(verticalPos) pt")
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }

                Slider(
                    value: Binding(
                        get: { store.subtitleAppearance.verticalMargin },
                        set: { newValue in updateSubtitleAppearance { $0.verticalMargin = newValue } }
                    ),
                    in: SubtitleAppearance.verticalMarginRange,
                    step: 2
                )
                .tint(LumenfinTheme.accent)
            }

            Toggle(
                isOn: Binding(
                    get: { store.assStyling },
                    set: { store.assStyling = $0 }
                )
            ) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("ASS Subtitles Styling")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text("Preserve embedded ASS/SSA fonts, colors, and positioning.")
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                }
            }
            .tint(LumenfinTheme.accent)
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private func subtitlePreviewStrip(appearance: SubtitleAppearance) -> some View {
        let clampedOpacity = min(max(appearance.backgroundOpacity, 0.0), 0.85)
        let hasBackdrop = store.subtitleBackgroundColor != .none && clampedOpacity > 0.01

        return ZStack(alignment: .bottom) {
            LinearGradient(
                colors: [
                    Color(hex: 0x1A1B24),
                    Color(hex: 0x0F1016),
                    Color(hex: 0x08080B)
                ],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            .overlay(alignment: .topLeading) {
                Text("PREVIEW")
                    .font(.system(size: 9.5, weight: .bold))
                    .tracking(0.8)
                    .foregroundStyle(LumenfinTheme.fgMuted)
                    .padding(.horizontal, 10)
                    .padding(.top, 8)
            }

            Text("The spice must flow.")
                .font(.system(size: CGFloat(appearance.fontSize), weight: appearance.isBold ? .bold : .medium))
                .foregroundStyle(Color(hex: appearance.color.hexRGB))
                .multilineTextAlignment(.center)
                .lineLimit(2)
                .minimumScaleFactor(0.65)
                .shadow(
                    color: store.subtitleOutlineColor == .none ? .clear : Color.black.opacity(0.92),
                    radius: 2,
                    x: 0,
                    y: 1.5
                )
                .padding(.horizontal, hasBackdrop ? 12 : 4)
                .padding(.vertical, hasBackdrop ? 5 : 2)
                .background {
                    if hasBackdrop {
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(subtitlePreviewBackgroundColor(opacity: clampedOpacity))
                    }
                }
                .padding(.horizontal, 12)
                .padding(.top, 22)
                .padding(.bottom, 12)
        }
        .frame(maxWidth: .infinity, minHeight: 88)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
        )
    }

    private func subtitlePreviewBackgroundColor(opacity: Double) -> Color {
        switch store.subtitleBackgroundColor {
        case .none:
            return .clear
        case .charcoal:
            return Color(hex: 0x151515, alpha: opacity)
        case .solidBlack:
            return Color.black
        case .translucentBlack:
            return Color.black.opacity(opacity)
        }
    }

    private func updateSubtitleAppearance(_ mutate: (inout SubtitleAppearance) -> Void) {
        var updated = store.subtitleAppearance
        mutate(&updated)
        store.subtitleAppearance = updated
    }

    // MARK: - Add-ons Management

    private var addonsManagementSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            installAddonCard

            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text("Add-ons")
                        .font(.headline.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Spacer()

                    Text("\(store.addons.count) installed")
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 4)
                        .background(Capsule().fill(LumenfinTheme.surface))
                }
                .padding(.horizontal, 4)

                addonCatalogTabPicker
                addonFilterControls

                switch addonTab {
                case .installed:
                    installedAddonsList
                case .official:
                    directoryAddonsList(listings: filteredListings(officialListings), official: true)
                case .community:
                    directoryAddonsList(listings: filteredListings(communityListings), official: false)
                }
            }
        }
    }

    private var installAddonCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("Install Add-on", systemImage: "plus.app.fill")
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("Paste any Stremio manifest URL (`https://.../manifest.json` or `stremio://.../manifest.json`).")
                .font(.caption)
                .foregroundStyle(LumenfinTheme.fgSecondary)

            TextField("https://.../manifest.json", text: $manifestInput)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.URL)
                .submitLabel(.go)
                .onSubmit {
                    submitAddonInstall()
                }
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .padding(.horizontal, 14)
                .padding(.vertical, 12)
                .background(fieldBackground)

            HStack(spacing: 8) {
                Text("Quick Presets:")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgTertiary)

                Button {
                    manifestInput = StremioClient.defaultCinemetaManifestURL
                } label: {
                    Text("Cinemeta")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(
                            Capsule()
                                .fill(LumenfinTheme.surfaceHover)
                                .overlay(Capsule().strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1))
                        )
                }
                .buttonStyle(.plain)

                Button {
                    manifestInput = Self.openSubtitlesManifestURL
                } label: {
                    Text("OpenSubtitles v3")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(
                            Capsule()
                                .fill(LumenfinTheme.surfaceHover)
                                .overlay(Capsule().strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1))
                        )
                }
                .buttonStyle(.plain)

                Spacer(minLength: 0)
            }

            HStack(spacing: 10) {
                Button {
                    if let clipboard = UIPasteboard.general.string {
                        manifestInput = clipboard.trimmingCharacters(in: .whitespacesAndNewlines)
                    }
                } label: {
                    Label("Paste", systemImage: "doc.on.clipboard")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 11)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(LumenfinTheme.surfaceHover)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                        )
                }
                .buttonStyle(.plain)

                Button {
                    submitAddonInstall()
                } label: {
                    HStack(spacing: 8) {
                        if store.isInstallingAddon {
                            ProgressView()
                                .progressViewStyle(.circular)
                                .tint(.white)
                                .scaleEffect(0.85)
                        } else {
                            Image(systemName: "arrow.down.circle.fill")
                        }
                        Text("Install")
                    }
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 11)
                    .background(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(LumenfinTheme.action)
                    )
                }
                .buttonStyle(.plain)
                .disabled(store.isInstallingAddon || manifestInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .opacity(manifestInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? 0.55 : 1)
            }

            if let status = store.addonStatusMessage, !status.isEmpty {
                statusBanner(text: status, isError: false)
            }

            if let error = store.addonErrorMessage, !error.isEmpty {
                statusBanner(text: error, isError: true)
            }
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private var addonCatalogTabPicker: some View {
        HStack(spacing: 4) {
            ForEach(AddonCatalogTab.allCases) { tab in
                let isSelected = addonTab == tab
                Button {
                    withAnimation(.snappy(duration: 0.2)) {
                        addonTab = tab
                    }
                    if tab == .official && officialListings.isEmpty {
                        Task { await loadAddonDirectory(official: true) }
                    } else if tab == .community && communityListings.isEmpty {
                        Task { await loadAddonDirectory(official: false) }
                    }
                } label: {
                    Text(tab.title)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(isSelected ? .white : LumenfinTheme.fgSecondary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 9)
                        .background(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .fill(isSelected ? LumenfinTheme.accent : Color.clear)
                        )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(4)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private var addonFilterControls: some View {
        VStack(spacing: 8) {
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                    .font(.caption)
                    .foregroundStyle(LumenfinTheme.fgTertiary)

                TextField("Filter add-ons...", text: $addonSearchQuery)
                    .font(.caption)
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()

                if !addonSearchQuery.isEmpty {
                    Button {
                        addonSearchQuery = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.caption)
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(fieldBackground)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(AddonTypeFilter.allCases) { filter in
                        let isSelected = addonTypeFilter == filter
                        Button {
                            addonTypeFilter = filter
                        } label: {
                            Text(filter.title)
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(isSelected ? .white : LumenfinTheme.fgSecondary)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(
                                    Capsule()
                                        .fill(isSelected ? LumenfinTheme.accent : LumenfinTheme.surface)
                                        .overlay(
                                            Capsule()
                                                .strokeBorder(
                                                    isSelected ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                                    lineWidth: 1
                                                )
                                        )
                                )
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
    }

    private var filteredInstalledAddons: [Addon] {
        let query = addonSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        return store.addons.filter { addon in
            let matchesType: Bool
            switch addonTypeFilter {
            case .all:
                matchesType = true
            case .subtitles:
                matchesType = addon.resources.contains { $0.name.localizedCaseInsensitiveContains("subtitles") }
                    || addon.types.contains { $0.localizedCaseInsensitiveContains("subtitles") }
            default:
                matchesType = addon.types.contains { $0.caseInsensitiveCompare(addonTypeFilter.rawValue) == .orderedSame }
            }
            guard matchesType else { return false }
            guard !query.isEmpty else { return true }
            return addon.name.localizedCaseInsensitiveContains(query)
                || (addon.description?.localizedCaseInsensitiveContains(query) ?? false)
        }
    }

    private func filteredListings(_ listings: [AddonListing]) -> [AddonListing] {
        let query = addonSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        return listings.filter { listing in
            let matchesType: Bool
            switch addonTypeFilter {
            case .all:
                matchesType = true
            default:
                matchesType = listing.types.contains { $0.caseInsensitiveCompare(addonTypeFilter.rawValue) == .orderedSame }
            }
            guard matchesType else { return false }
            guard !query.isEmpty else { return true }
            return listing.name.localizedCaseInsensitiveContains(query)
                || listing.description.localizedCaseInsensitiveContains(query)
        }
    }

    @ViewBuilder
    private var installedAddonsList: some View {
        let items = filteredInstalledAddons
        if items.isEmpty {
            Text(store.addons.isEmpty ? "No add-ons installed yet." : "No installed add-ons match your filter.")
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgTertiary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(16)
                .lumenfinGlassCard(cornerRadius: 16)
        } else {
            ForEach(items) { addon in
                addonRow(addon)
            }
        }
    }

    @ViewBuilder
    private func directoryAddonsList(listings: [AddonListing], official: Bool) -> some View {
        if isLoadingDirectory && listings.isEmpty {
            HStack(spacing: 10) {
                ProgressView()
                    .tint(LumenfinTheme.fgPrimary)
                Text("Loading \(official ? "official" : "community") add-ons...")
                    .font(.subheadline)
                    .foregroundStyle(LumenfinTheme.fgSecondary)
            }
            .frame(maxWidth: .infinity)
            .padding(24)
            .lumenfinGlassCard(cornerRadius: 16)
        } else if let directoryError, listings.isEmpty {
            VStack(alignment: .leading, spacing: 10) {
                statusBanner(text: directoryError, isError: true)
                Button {
                    Task { await loadAddonDirectory(official: official) }
                } label: {
                    Label("Retry", systemImage: "arrow.clockwise")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        .background(Capsule().fill(LumenfinTheme.accent))
                }
                .buttonStyle(.plain)
            }
            .padding(14)
            .lumenfinGlassCard(cornerRadius: 16)
        } else if listings.isEmpty {
            Text("No directory add-ons match your filter.")
                .font(.subheadline)
                .foregroundStyle(LumenfinTheme.fgTertiary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(16)
                .lumenfinGlassCard(cornerRadius: 16)
        } else {
            ForEach(listings) { listing in
                directoryListingRow(listing)
            }
        }
    }

    private func addonRow(_ addon: Addon) -> some View {
        let isCore = store.isCoreAddon(addon)

        return HStack(alignment: .top, spacing: 12) {
            Button {
                selectedAddonDetail = .installed(addon)
            } label: {
                HStack(alignment: .top, spacing: 12) {
                    addonLogoView(url: addon.logo)

                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 6) {
                            Text(addon.name)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .lineLimit(1)

                            if let version = addon.version, !version.isEmpty {
                                Text("v\(version)")
                                    .font(.caption2.weight(.medium).monospacedDigit())
                                    .foregroundStyle(LumenfinTheme.fgSecondary)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Capsule().fill(LumenfinTheme.surface))
                            }
                        }

                        if let description = addon.description, !description.isEmpty {
                            Text(description)
                                .font(.caption)
                                .foregroundStyle(LumenfinTheme.fgTertiary)
                                .lineLimit(2)
                                .multilineTextAlignment(.leading)
                        }

                        if !addon.types.isEmpty {
                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(spacing: 6) {
                                    ForEach(addon.types, id: \.self) { type in
                                        Text(type.capitalized)
                                            .font(.caption2.weight(.medium))
                                            .foregroundStyle(LumenfinTheme.fgSecondary)
                                            .padding(.horizontal, 8)
                                            .padding(.vertical, 3)
                                            .background(Capsule().fill(LumenfinTheme.surface))
                                    }
                                }
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if isCore {
                Text("Core")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.accent)
                    .padding(.horizontal, 9)
                    .padding(.vertical, 5)
                    .background(Capsule().fill(LumenfinTheme.accentSoft))
                    .overlay(Capsule().strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1))
            } else {
                Button(role: .destructive) {
                    store.removeAddon(addon)
                } label: {
                    Image(systemName: "trash")
                        .font(.system(size: 14, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.danger)
                        .frame(width: 34, height: 34)
                        .background(Circle().fill(LumenfinTheme.dangerSoft))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Remove \(addon.name)")
            }
        }
        .padding(14)
        .lumenfinGlassCard(cornerRadius: 16)
    }

    private func directoryListingRow(_ listing: AddonListing) -> some View {
        let isInstalled = store.addons.contains { $0.url == listing.manifestURL }

        return HStack(alignment: .top, spacing: 12) {
            Button {
                selectedAddonDetail = .directory(listing)
            } label: {
                HStack(alignment: .top, spacing: 12) {
                    addonLogoView(url: listing.logo)

                    VStack(alignment: .leading, spacing: 5) {
                        HStack(spacing: 6) {
                            Text(listing.name)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .lineLimit(1)

                            if let version = listing.version, !version.isEmpty {
                                Text("v\(version)")
                                    .font(.caption2.weight(.medium).monospacedDigit())
                                    .foregroundStyle(LumenfinTheme.fgSecondary)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Capsule().fill(LumenfinTheme.surface))
                            }
                        }

                        if !listing.description.isEmpty {
                            Text(listing.description)
                                .font(.caption)
                                .foregroundStyle(LumenfinTheme.fgTertiary)
                                .lineLimit(2)
                                .multilineTextAlignment(.leading)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if isInstalled {
                Text("Installed")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.action)
                    .padding(.horizontal, 9)
                    .padding(.vertical, 5)
                    .background(Capsule().fill(LumenfinTheme.actionSoft))
                    .overlay(Capsule().strokeBorder(LumenfinTheme.actionBorder, lineWidth: 1))
            } else {
                Button {
                    Task {
                        await store.installAddon(from: listing.manifestURL.absoluteString)
                    }
                } label: {
                    Text("Install")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.white)
                        .padding(.horizontal, 11)
                        .padding(.vertical, 6)
                        .background(Capsule().fill(LumenfinTheme.action))
                }
                .buttonStyle(.plain)
                .disabled(store.isInstallingAddon)
            }
        }
        .padding(14)
        .lumenfinGlassCard(cornerRadius: 16)
    }

    private func addonLogoView(url: URL?) -> some View {
        AsyncImage(url: url) { phase in
            switch phase {
            case .success(let image):
                image
                    .resizable()
                    .scaledToFill()
            default:
                Image(systemName: "puzzlepiece.extension.fill")
                    .font(.system(size: 18, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.accent)
            }
        }
        .frame(width: 44, height: 44)
        .background(LumenfinTheme.surface)
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
        )
    }

    // MARK: - Lumenfin Cloud Sync Card

    private var lumenfinSyncCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Account & Cloud Sync", systemImage: "icloud.fill")
                    .font(.headline.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer()

                if store.isSyncSignedIn {
                    HStack(spacing: 5) {
                        if store.isSyncing {
                            ProgressView()
                                .progressViewStyle(.circular)
                                .tint(LumenfinTheme.accent)
                                .scaleEffect(0.65)
                        } else {
                            Circle()
                                .fill(LumenfinTheme.action)
                                .frame(width: 6, height: 6)
                        }
                        Text(store.isSyncing ? "Syncing" : "Connected")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(store.isSyncing ? LumenfinTheme.accent : LumenfinTheme.action)
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(Capsule().fill(store.isSyncing ? LumenfinTheme.accentSoft : LumenfinTheme.actionSoft))
                    .overlay(
                        Capsule().strokeBorder(
                            store.isSyncing ? LumenfinTheme.accentBorder : LumenfinTheme.actionBorder,
                            lineWidth: 1
                        )
                    )
                }
            }

            accountSummaryRow

            if store.isSyncSignedIn {
                VStack(alignment: .leading, spacing: 12) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(store.syncEmail ?? "Connected Lumenfin Account")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)

                        HStack(spacing: 6) {
                            Text(syncLiveStatusText)
                                .font(.caption)
                                .foregroundStyle(LumenfinTheme.fgSecondary)

                            if let host = URL(string: store.syncServerURL)?.host, !host.isEmpty {
                                Text("·")
                                    .font(.caption.weight(.bold))
                                    .foregroundStyle(LumenfinTheme.fgMuted)
                                Text(host)
                                    .font(.caption)
                                    .foregroundStyle(LumenfinTheme.fgTertiary)
                                    .lineLimit(1)
                            }
                        }
                    }

                    HStack(spacing: 10) {
                        Button {
                            Task { await store.syncNow() }
                        } label: {
                            HStack(spacing: 8) {
                                if store.isSyncing {
                                    ProgressView()
                                        .progressViewStyle(.circular)
                                        .tint(.white)
                                        .scaleEffect(0.85)
                                } else {
                                    Image(systemName: "arrow.triangle.2.circlepath")
                                }
                                Text("Sync Now")
                            }
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 11)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.accent)
                            )
                        }
                        .buttonStyle(.plain)
                        .disabled(store.isSyncing || isSigningOutSync)

                        Button {
                            Task { await signOutLumenfinSync() }
                        } label: {
                            HStack(spacing: 6) {
                                if isSigningOutSync {
                                    ProgressView()
                                        .progressViewStyle(.circular)
                                        .tint(LumenfinTheme.danger)
                                        .scaleEffect(0.8)
                                }
                                Text("Sign Out")
                            }
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.danger)
                            .padding(.horizontal, 16)
                            .padding(.vertical, 11)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.dangerSoft)
                            )
                        }
                        .buttonStyle(.plain)
                        .disabled(isSigningOutSync)
                    }

                    Divider().overlay(LumenfinTheme.borderSubtle)

                    VStack(spacing: 8) {
                        HStack(spacing: 8) {
                            accountActionButton(title: "Change Password", systemImage: "key.fill") {
                                showChangePasswordSheet = true
                            }
                            accountActionButton(title: "Active Sessions", systemImage: "laptopcomputer.and.iphone") {
                                showActiveSessionsSheet = true
                            }
                        }

                        HStack(spacing: 8) {
                            accountActionButton(title: "Clear Cloud History", systemImage: "clock.badge.xmark", isDestructive: true) {
                                showClearCloudHistorySheet = true
                            }
                            accountActionButton(title: "Delete Account", systemImage: "person.crop.circle.badge.xmark", isDestructive: true) {
                                showDeleteAccountSheet = true
                            }
                        }
                    }
                }
            } else {
                Text("Keep exact playback positions and your library synced across desktop and iOS.")
                    .font(.caption)
                    .foregroundStyle(LumenfinTheme.fgSecondary)

                syncModePicker

                VStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 5) {
                        Text("Server URL")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgTertiary)

                        TextField(AppStore.defaultSyncServerURL, text: $syncServerURLInput)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .keyboardType(.URL)
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 12)
                            .background(fieldBackground)
                    }

                    TextField("Email", text: $syncEmailInput)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .keyboardType(.emailAddress)
                        .textContentType(.emailAddress)
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 12)
                        .background(fieldBackground)

                    SecureField("Password", text: $syncPasswordInput)
                        .textContentType(syncAuthMode == .createAccount ? .newPassword : .password)
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 12)
                        .background(fieldBackground)

                    if syncAuthMode == .createAccount {
                        SecureField("Confirm Password", text: $syncConfirmPasswordInput)
                            .textContentType(.newPassword)
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 12)
                            .background(fieldBackground)
                    }

                    Button {
                        Task { await submitLumenfinSyncAuth() }
                    } label: {
                        HStack(spacing: 8) {
                            if isSubmittingSyncAuth {
                                ProgressView()
                                    .progressViewStyle(.circular)
                                    .tint(.white)
                                    .scaleEffect(0.85)
                            } else {
                                Image(systemName: syncAuthMode == .signIn ? "arrow.right.circle.fill" : "person.badge.plus.fill")
                            }
                            Text(syncAuthMode.title)
                        }
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 12)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(LumenfinTheme.accent)
                        )
                    }
                    .buttonStyle(.plain)
                    .disabled(isSyncAuthSubmitDisabled)
                    .opacity(isSyncAuthSubmitDisabled ? 0.55 : 1)
                }
            }

            Divider().overlay(LumenfinTheme.borderSubtle)

            Button {
                Task { await exportAccountData() }
            } label: {
                HStack(spacing: 8) {
                    if isExportingData {
                        ProgressView()
                            .tint(LumenfinTheme.fgPrimary)
                            .scaleEffect(0.8)
                    } else {
                        Image(systemName: "square.and.arrow.up")
                    }
                    Text("Export Account Data (JSON)")
                }
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 11)
                .background(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(LumenfinTheme.surfaceHover)
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                        )
                )
            }
            .buttonStyle(.plain)
            .disabled(isExportingData)

            if let exportErrorMessage {
                statusBanner(text: exportErrorMessage, isError: true)
            }

            if let status = store.syncStatusMessage, !status.isEmpty {
                statusBanner(text: status, isError: false)
            }

            if let error = store.syncErrorMessage, !error.isEmpty {
                statusBanner(text: error, isError: true)
            }
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private var accountSummaryRow: some View {
        HStack(spacing: 8) {
            summaryStatCell(title: "Profiles", value: "\(store.profiles.count)")
            summaryStatCell(title: "Library", value: "\(store.library.count)")
            summaryStatCell(title: "History", value: "\(store.history.count)")
            summaryStatCell(title: "Add-ons", value: "\(store.addons.count)")
        }
    }

    private func summaryStatCell(title: String, value: String) -> some View {
        VStack(spacing: 2) {
            Text(value)
                .font(.subheadline.weight(.bold).monospacedDigit())
                .foregroundStyle(LumenfinTheme.fgPrimary)
            Text(title)
                .font(.caption2)
                .foregroundStyle(LumenfinTheme.fgTertiary)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 8)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private func accountActionButton(
        title: String,
        systemImage: String,
        isDestructive: Bool = false,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Label(title, systemImage: systemImage)
                .font(.caption.weight(.semibold))
                .foregroundStyle(isDestructive ? LumenfinTheme.danger : LumenfinTheme.fgPrimary)
                .lineLimit(1)
                .minimumScaleFactor(0.85)
                .frame(maxWidth: .infinity)
                .padding(.horizontal, 8)
                .padding(.vertical, 10)
                .background(
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(isDestructive ? LumenfinTheme.dangerSoft : LumenfinTheme.surfaceHover)
                        .overlay(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .strokeBorder(
                                    isDestructive ? LumenfinTheme.dangerBorder : LumenfinTheme.borderSubtle,
                                    lineWidth: 1
                                )
                        )
                )
        }
        .buttonStyle(.plain)
    }

    private var syncModePicker: some View {
        HStack(spacing: 4) {
            ForEach(SyncAuthMode.allCases) { mode in
                let isSelected = syncAuthMode == mode
                Button {
                    withAnimation(.snappy(duration: 0.2)) {
                        syncAuthMode = mode
                        store.syncErrorMessage = nil
                        store.syncStatusMessage = nil
                    }
                } label: {
                    Text(mode.title)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgSecondary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 9)
                        .background(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .fill(isSelected ? LumenfinTheme.accent : Color.clear)
                        )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(4)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(LumenfinTheme.surface)
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private var syncLiveStatusText: String {
        if store.isSyncing {
            return "Syncing now..."
        }
        if let lastSync = store.lastSyncDate {
            return "Last synced \(lastSync.formatted(.relative(presentation: .named)))"
        }
        return "Ready to sync"
    }

    private var isSyncAuthSubmitDisabled: Bool {
        if isSubmittingSyncAuth { return true }
        if syncEmailInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || syncPasswordInput.isEmpty {
            return true
        }
        if syncAuthMode == .createAccount && syncConfirmPasswordInput.isEmpty {
            return true
        }
        return false
    }

    // MARK: - Stremio Account Card

    private var stremioAccountCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Stremio Account", systemImage: "person.crop.circle.badge.checkmark")
                    .font(.headline.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer()

                if store.isStremioLinked {
                    Text("Linked")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.action)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 4)
                        .background(Capsule().fill(LumenfinTheme.actionSoft))
                        .overlay(Capsule().strokeBorder(LumenfinTheme.actionBorder, lineWidth: 1))
                } else {
                    Button {
                        withAnimation(.snappy) {
                            isStremioFormExpanded.toggle()
                        }
                    } label: {
                        Text(isStremioFormExpanded ? "Hide" : "Email Sign In")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.accent)
                    }
                    .buttonStyle(.plain)
                }
            }

            if store.isStremioLinked {
                VStack(alignment: .leading, spacing: 12) {
                    Text(store.stremioEmail ?? "Connected Stremio Account")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgSecondary)

                    HStack(spacing: 10) {
                        Button {
                            Task { await syncStremio() }
                        } label: {
                            HStack(spacing: 8) {
                                if isSyncingStremio {
                                    ProgressView()
                                        .progressViewStyle(.circular)
                                        .tint(.white)
                                        .scaleEffect(0.85)
                                } else {
                                    Image(systemName: "arrow.triangle.2.circlepath")
                                }
                                Text("Sync Now")
                            }
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 11)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.accent)
                            )
                        }
                        .buttonStyle(.plain)
                        .disabled(isSyncingStremio)

                        Button {
                            stremioStatusMessage = nil
                            stremioErrorMessage = nil
                            store.unlinkStremio()
                        } label: {
                            Text("Unlink")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.danger)
                                .padding(.horizontal, 16)
                                .padding(.vertical, 11)
                                .background(
                                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                                        .fill(LumenfinTheme.dangerSoft)
                                )
                        }
                        .buttonStyle(.plain)
                    }
                }
            } else {
                Text("Sign in to import your installed add-ons (AIOStreams, TorBox, etc.) and library in one step.")
                    .font(.caption)
                    .foregroundStyle(LumenfinTheme.fgSecondary)

                Button {
                    showStremioDeviceLinkSheet = true
                } label: {
                    Label("Link via Browser / Device Code", systemImage: "qrcode")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 12)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(LumenfinTheme.accent)
                        )
                }
                .buttonStyle(.plain)

                if isStremioFormExpanded {
                    VStack(spacing: 10) {
                        TextField("Email", text: $stremioEmailInput)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                            .keyboardType(.emailAddress)
                            .textContentType(.emailAddress)
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 12)
                            .background(fieldBackground)

                        SecureField("Password", text: $stremioPasswordInput)
                            .textContentType(.password)
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 12)
                            .background(fieldBackground)

                        Button {
                            Task { await signInStremio() }
                        } label: {
                            HStack(spacing: 8) {
                                if isSigningInStremio {
                                    ProgressView()
                                        .progressViewStyle(.circular)
                                        .tint(.white)
                                        .scaleEffect(0.85)
                                } else {
                                    Image(systemName: "arrow.down.doc.fill")
                                }
                                Text("Sign In & Import Add-ons")
                            }
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 12)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.surfaceStrong)
                            )
                        }
                        .buttonStyle(.plain)
                        .disabled(
                            isSigningInStremio
                                || stremioEmailInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                                || stremioPasswordInput.isEmpty
                        )
                        .opacity(
                            (stremioEmailInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                                || stremioPasswordInput.isEmpty) ? 0.55 : 1
                        )
                    }
                }
            }

            if let status = stremioStatusMessage, !status.isEmpty {
                statusBanner(text: status, isError: false)
            }

            if let error = stremioErrorMessage, !error.isEmpty {
                statusBanner(text: error, isError: true)
            }
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    // MARK: - Clear Watch History Card

    private var clearWatchHistoryCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 3) {
                Label("Watch History", systemImage: "clock.arrow.circlepath")
                    .font(.headline.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Text("Remove saved playback positions and Continue Watching items on this device.")
                    .font(.caption)
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }

            Button(role: .destructive) {
                showClearHistoryAlert = true
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: "trash")
                    Text("Clear Watch History")
                }
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.danger)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 11)
                .background(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(LumenfinTheme.dangerSoft)
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(LumenfinTheme.dangerBorder, lineWidth: 1)
                        )
                )
            }
            .buttonStyle(.plain)
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    // MARK: - Help & About Card

    private var helpAndAboutCard: some View {
        let appVersion = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "1.0"
        let appBuild = Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "1"

        return VStack(alignment: .leading, spacing: 14) {
            Label("Help & About", systemImage: "info.circle.fill")
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            VStack(spacing: 8) {
                infoRow(label: "Version", value: "\(appVersion) (\(appBuild))")
                infoRow(label: "Playback Engines", value: "KSPlayer + AVPlayer")
                infoRow(label: "Active Engine", value: store.effectivePlayerEngine.title)
                infoRow(label: "Protocol", value: "Stremio Protocol v3")
            }

            Text("Lumenfin is an independent Stremio Protocol v3 client and is not affiliated with Stremio. Content is provided by third-party add-ons you install.")
                .font(.caption)
                .foregroundStyle(LumenfinTheme.fgTertiary)

            Button {
                copyDiagnosticInfo(version: appVersion, build: appBuild)
            } label: {
                Label(
                    diagnosticsCopied ? "Diagnostic Info Copied" : "Copy Diagnostic Info",
                    systemImage: diagnosticsCopied ? "checkmark.circle.fill" : "doc.on.clipboard"
                )
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(diagnosticsCopied ? LumenfinTheme.action : LumenfinTheme.fgPrimary)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 11)
                .background(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(diagnosticsCopied ? LumenfinTheme.actionSoft : LumenfinTheme.surfaceHover)
                        .overlay(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .strokeBorder(
                                    diagnosticsCopied ? LumenfinTheme.actionBorder : LumenfinTheme.borderSubtle,
                                    lineWidth: 1
                                )
                        )
                )
            }
            .buttonStyle(.plain)

            HStack(spacing: 10) {
                Button {
                    openURL(Self.stremioTermsURL)
                } label: {
                    Label("Stremio Terms", systemImage: "arrow.up.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 9)
                        .background(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .fill(LumenfinTheme.surface)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                )
                        )
                }
                .buttonStyle(.plain)

                Button {
                    openURL(Self.stremioPrivacyURL)
                } label: {
                    Label("Stremio Privacy", systemImage: "arrow.up.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 9)
                        .background(
                            RoundedRectangle(cornerRadius: 10, style: .continuous)
                                .fill(LumenfinTheme.surface)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                )
                        )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    private func infoRow(label: String, value: String) -> some View {
        HStack {
            Text(label)
                .font(.caption.weight(.medium))
                .foregroundStyle(LumenfinTheme.fgTertiary)
            Spacer()
            Text(value)
                .font(.caption.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)
        }
    }

    // MARK: - Shared UI Helpers

    private var fieldBackground: some View {
        RoundedRectangle(cornerRadius: 12, style: .continuous)
            .fill(LumenfinTheme.surface)
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
            )
    }

    private func badgePill(_ text: String, fg: Color, bg: Color, border: Color) -> some View {
        Text(text)
            .font(.system(size: 10, weight: .semibold))
            .foregroundStyle(fg)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(Capsule().fill(bg))
            .overlay(Capsule().strokeBorder(border, lineWidth: 1))
    }

    private func selectableCapsuleButton(
        title: String,
        isSelected: Bool,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Text(title)
                .font(.caption.weight(.semibold).monospacedDigit())
                .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgSecondary)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 9)
                .background(
                    Capsule(style: .continuous)
                        .fill(isSelected ? LumenfinTheme.accent : LumenfinTheme.surface)
                        .overlay(
                            Capsule(style: .continuous)
                                .strokeBorder(
                                    isSelected ? LumenfinTheme.accentBorder : LumenfinTheme.borderSubtle,
                                    lineWidth: 1
                                )
                        )
                )
        }
        .buttonStyle(.plain)
    }

    private func languagePickerRow(title: String, selection: Binding<String>) -> some View {
        HStack {
            Text(title)
                .font(.subheadline.weight(.medium))
                .foregroundStyle(LumenfinTheme.fgPrimary)
            Spacer(minLength: 12)
            Picker(title, selection: selection) {
                ForEach(languageOptions) { option in
                    Text(option.label).tag(option.code)
                }
            }
            .pickerStyle(.menu)
            .tint(LumenfinTheme.accent)
        }
    }

    private func formattedSpeed(_ speed: Double) -> String {
        if speed == floor(speed) {
            return String(format: "%.1fx", speed)
        }
        if (speed * 10).rounded() == speed * 10 {
            return String(format: "%.1fx", speed)
        }
        return String(format: "%.2fx", speed)
    }

    private func statusBanner(text: String, isError: Bool) -> some View {
        HStack(spacing: 8) {
            Image(systemName: isError ? "exclamationmark.circle.fill" : "checkmark.circle.fill")
                .foregroundStyle(isError ? LumenfinTheme.danger : LumenfinTheme.action)
            Text(text)
                .font(.caption)
                .foregroundStyle(LumenfinTheme.fgPrimary)
            Spacer()
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .fill(isError ? LumenfinTheme.dangerSoft : LumenfinTheme.actionSoft)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10, style: .continuous)
                .strokeBorder(
                    isError ? LumenfinTheme.dangerBorder : LumenfinTheme.actionBorder,
                    lineWidth: 1
                )
        )
    }

    // MARK: - Actions

    private func loadAddonDirectory(official: Bool) async {
        isLoadingDirectory = true
        directoryError = nil
        defer { isLoadingDirectory = false }
        do {
            let listings = try await store.fetchAddonDirectory(official: official)
            if official {
                officialListings = listings
            } else {
                communityListings = listings
            }
        } catch is CancellationError {
            return
        } catch {
            directoryError = error.localizedDescription
        }
    }

    private func exportAccountData() async {
        isExportingData = true
        exportErrorMessage = nil
        defer { isExportingData = false }
        do {
            let data = try await store.exportAccountDataJSON()
            let fileURL = FileManager.default.temporaryDirectory
                .appendingPathComponent("lumenfin-account-export.json")
            try data.write(to: fileURL, options: .atomic)
            exportedFile = ExportedFileItem(url: fileURL)
        } catch {
            exportErrorMessage = error.localizedDescription
        }
    }

    private func copyDiagnosticInfo(version: String, build: String) {
        let iosVersion = UIDevice.current.systemVersion
        let deviceModel = UIDevice.current.model
        let info = """
        Lumenfin iOS \(version) (\(build))
        Device: \(deviceModel) · iOS \(iosVersion)
        Player Engine: \(store.effectivePlayerEngine.title) (Preferred: \(store.preferredPlayer.label))
        Profiles: \(store.profiles.count) (Active: \(store.activeProfile.name))
        Add-ons: \(store.addons.count) · Library: \(store.library.count) · History: \(store.history.count)
        Cloud Sync: \(store.isSyncSignedIn ? "Connected" : "Signed Out") · Stremio: \(store.isStremioLinked ? "Linked" : "Unlinked")
        """
        UIPasteboard.general.string = info
        withAnimation(.snappy(duration: 0.2)) {
            diagnosticsCopied = true
        }
        Task {
            try? await Task.sleep(for: .seconds(2))
            withAnimation(.easeOut(duration: 0.2)) {
                diagnosticsCopied = false
            }
        }
    }

    private func submitLumenfinSyncAuth() async {
        isSubmittingSyncAuth = true
        defer { isSubmittingSyncAuth = false }

        let serverURL = syncServerURLInput.trimmingCharacters(in: .whitespacesAndNewlines)
        let email = syncEmailInput.trimmingCharacters(in: .whitespacesAndNewlines)

        do {
            switch syncAuthMode {
            case .signIn:
                try await store.loginLumenfinSync(
                    serverURL: serverURL,
                    email: email,
                    password: syncPasswordInput
                )
            case .createAccount:
                try await store.registerLumenfinSync(
                    serverURL: serverURL,
                    email: email,
                    password: syncPasswordInput,
                    confirmPassword: syncConfirmPasswordInput
                )
            }
            syncServerURLInput = store.syncServerURL
            syncPasswordInput = ""
            syncConfirmPasswordInput = ""
        } catch {
            store.syncErrorMessage = error.localizedDescription
        }
    }

    private func signOutLumenfinSync() async {
        isSigningOutSync = true
        defer { isSigningOutSync = false }
        await store.logoutLumenfinSync()
        syncServerURLInput = store.syncServerURL
    }

    private func submitAddonInstall() {
        let trimmed = manifestInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        Task {
            await store.installAddon(from: trimmed)
            if store.addonErrorMessage == nil {
                manifestInput = ""
            }
        }
    }

    private func signInStremio() async {
        isSigningInStremio = true
        stremioStatusMessage = nil
        stremioErrorMessage = nil
        defer { isSigningInStremio = false }

        do {
            let imported = try await store.loginStremio(
                email: stremioEmailInput.trimmingCharacters(in: .whitespacesAndNewlines),
                password: stremioPasswordInput
            )
            stremioPasswordInput = ""
            isStremioFormExpanded = false
            stremioStatusMessage = "Signed in and imported \(imported) add-on\(imported == 1 ? "" : "s")."
        } catch {
            stremioErrorMessage = error.localizedDescription
        }
    }

    private func syncStremio() async {
        isSyncingStremio = true
        stremioStatusMessage = nil
        stremioErrorMessage = nil
        defer { isSyncingStremio = false }

        do {
            let result = try await store.syncStremioAccount()
            stremioStatusMessage = "Synced \(result.addonsAdded) add-on\(result.addonsAdded == 1 ? "" : "s") and \(result.libraryAdded) library item\(result.libraryAdded == 1 ? "" : "s")."
        } catch {
            stremioErrorMessage = error.localizedDescription
        }
    }
}
