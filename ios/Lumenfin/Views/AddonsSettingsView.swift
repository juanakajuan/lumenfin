import SwiftUI
import UIKit

public struct AddonsSettingsView: View {
    @Environment(AppStore.self) private var store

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

    private let seekIntervalOptions: [Int] = [5, 10, 15, 30]

    @State private var manifestInput = ""
    @State private var syncAuthMode: SyncAuthMode = .signIn
    @State private var syncServerURLInput = ""
    @State private var syncEmailInput = ""
    @State private var syncPasswordInput = ""
    @State private var syncConfirmPasswordInput = ""
    @State private var isSubmittingSyncAuth = false
    @State private var isSigningOutSync = false
    @State private var stremioEmailInput = ""
    @State private var stremioPasswordInput = ""
    @State private var isStremioFormExpanded = false
    @State private var isSigningInStremio = false
    @State private var isSyncingStremio = false
    @State private var stremioStatusMessage: String?
    @State private var stremioErrorMessage: String?
    @State private var showClearHistoryAlert = false

    public init() {}

    public var body: some View {
        NavigationStack {
            ZStack {
                LumenfinTheme.pageBackground
                    .ignoresSafeArea()

                ScrollView {
                    VStack(spacing: 18) {
                        playerAndSubtitlesCard
                        installAddonCard
                        installedAddonsSection
                        lumenfinSyncCard
                        stremioAccountCard
                        clearWatchHistoryCard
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
        }
    }

    // MARK: - Install Add-on Card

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
                .background(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .fill(LumenfinTheme.surface)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )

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

    // MARK: - Lumenfin Cloud Sync Card

    private var lumenfinSyncCard: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Lumenfin Cloud Sync", systemImage: "icloud.fill")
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
                            Task {
                                await store.syncNow()
                            }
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
                            Task {
                                await signOutLumenfinSync()
                            }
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
                        Task {
                            await submitLumenfinSyncAuth()
                        }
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
        if isSubmittingSyncAuth {
            return true
        }
        if syncEmailInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || syncPasswordInput.isEmpty {
            return true
        }
        if syncAuthMode == .createAccount && syncConfirmPasswordInput.isEmpty {
            return true
        }
        return false
    }

    private var fieldBackground: some View {
        RoundedRectangle(cornerRadius: 12, style: .continuous)
            .fill(LumenfinTheme.surface)
            .overlay(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
            )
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
                        Text(isStremioFormExpanded ? "Hide" : "Sign In")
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
                            Task {
                                await syncStremio()
                            }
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
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.surface)
                            )
                            .overlay(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )

                        SecureField("Password", text: $stremioPasswordInput)
                            .textContentType(.password)
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 12)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.surface)
                            )
                            .overlay(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                            )

                        Button {
                            Task {
                                await signInStremio()
                            }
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
                                    .fill(LumenfinTheme.accent)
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
                } else {
                    Button {
                        withAnimation(.snappy) {
                            isStremioFormExpanded = true
                        }
                    } label: {
                        HStack(spacing: 8) {
                            Image(systemName: "person.badge.key.fill")
                            Text("Sign In & Import Add-ons")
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

    // MARK: - Installed Add-ons Section

    private var installedAddonsSection: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Installed Add-ons")
                    .font(.headline.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer()

                Text("\(store.addons.count)")
                    .font(.caption.weight(.semibold).monospacedDigit())
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 4)
                    .background(Capsule().fill(LumenfinTheme.surface))
            }
            .padding(.horizontal, 4)

            if store.addons.isEmpty {
                Text("No add-ons installed yet.")
                    .font(.subheadline)
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(16)
                    .lumenfinGlassCard(cornerRadius: 16)
            } else {
                ForEach(store.addons) { addon in
                    addonRow(addon)
                }
            }
        }
    }

    private func addonRow(_ addon: Addon) -> some View {
        let isCinemeta = addon.manifestId.localizedCaseInsensitiveContains("cinemeta")
            || addon.name.localizedCaseInsensitiveContains("cinemeta")

        return HStack(alignment: .top, spacing: 12) {
            AsyncImage(url: addon.logo) { phase in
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

                    if isCinemeta {
                        Text("Cinemeta · Core")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.accent)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(Capsule().fill(LumenfinTheme.accentSoft))
                            .overlay(Capsule().strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1))
                    }
                }

                if let description = addon.description, !description.isEmpty {
                    Text(description)
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                        .lineLimit(2)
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

            Spacer(minLength: 4)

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
        .padding(14)
        .lumenfinGlassCard(cornerRadius: 16)
    }

    // MARK: - Player & Subtitles Card

    private var playerAndSubtitlesCard: some View {
        VStack(alignment: .leading, spacing: 16) {
            Label("Player & Subtitles", systemImage: "play.tv.fill")
                .font(.headline.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            internalPlayerEngineSection

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Preferred Player")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Text("Choose in-app Lumenfin Player or hand off streams to an external player.")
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

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("Double-Tap Seek Interval")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    Spacer()
                    Text("\(store.seekIntervalSeconds)s")
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }

                HStack(spacing: 8) {
                    ForEach(seekIntervalOptions, id: \.self) { seconds in
                        let isSelected = store.seekIntervalSeconds == seconds
                        Button {
                            withAnimation(.snappy(duration: 0.18)) {
                                store.seekIntervalSeconds = seconds
                            }
                        } label: {
                            Text("\(seconds)s")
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
                }
            }

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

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

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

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
                        let isSelected = store.videoFillMode == mode
                        Button {
                            withAnimation(.snappy(duration: 0.18)) {
                                store.videoFillMode = mode
                            }
                        } label: {
                            Text(mode.label)
                                .font(.caption.weight(.semibold))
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
                }
            }

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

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
                        let isSelected = store.audioLeveler == level
                        Button {
                            withAnimation(.snappy(duration: 0.18)) {
                                store.audioLeveler = level
                            }
                        } label: {
                            Text(level.label)
                                .font(.caption.weight(.semibold))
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
                }
            }

            Divider()
                .overlay(LumenfinTheme.borderSubtle)

            subtitleStyleSection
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

    private var subtitleStyleSection: some View {
        let appearance = store.subtitleAppearance
        let fontSizePoints = Int(appearance.fontSize.rounded())
        let opacityPercent = Int((appearance.backgroundOpacity * 100).rounded())

        return VStack(alignment: .leading, spacing: 14) {
            HStack {
                Label("Subtitle Style", systemImage: "captions.bubble.fill")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Spacer()

                if appearance != SubtitleAppearance() {
                    Button {
                        withAnimation(.snappy(duration: 0.18)) {
                            store.subtitleAppearance = SubtitleAppearance()
                        }
                    } label: {
                        Text("Reset")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.accent)
                    }
                    .buttonStyle(.plain)
                }
            }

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
                        .accessibilityLabel("Decrease subtitle font size")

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
                        .accessibilityLabel("Increase subtitle font size")
                    }
                }

                Slider(
                    value: Binding(
                        get: { store.subtitleAppearance.fontSize },
                        set: { newValue in
                            updateSubtitleAppearance { $0.fontSize = newValue }
                        }
                    ),
                    in: SubtitleAppearance.fontSizeRange,
                    step: 1
                )
                .tint(LumenfinTheme.accent)
            }

            Toggle(
                isOn: Binding(
                    get: { store.subtitleAppearance.isBold },
                    set: { newValue in
                        updateSubtitleAppearance { $0.isBold = newValue }
                    }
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
                                    .lineLimit(1)
                                    .minimumScaleFactor(0.85)
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 9)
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
                        set: { newValue in
                            updateSubtitleAppearance { $0.backgroundOpacity = newValue }
                        }
                    ),
                    in: SubtitleAppearance.backgroundOpacityRange,
                    step: 0.05
                )
                .tint(LumenfinTheme.accent)
            }
        }
    }

    private func subtitlePreviewStrip(appearance: SubtitleAppearance) -> some View {
        let clampedOpacity = min(max(appearance.backgroundOpacity, 0.0), 0.85)
        let hasBackdrop = clampedOpacity > 0.01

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
                .shadow(color: Color.black.opacity(0.92), radius: 2, x: 0, y: 1.5)
                .shadow(color: Color.black.opacity(0.72), radius: 5, x: 0, y: 0)
                .padding(.horizontal, hasBackdrop ? 12 : 4)
                .padding(.vertical, hasBackdrop ? 5 : 2)
                .background {
                    if hasBackdrop {
                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                            .fill(Color.black.opacity(clampedOpacity))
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

    private func updateSubtitleAppearance(_ mutate: (inout SubtitleAppearance) -> Void) {
        var updated = store.subtitleAppearance
        mutate(&updated)
        store.subtitleAppearance = updated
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
                )
            }
            .buttonStyle(.plain)
        }
        .padding(16)
        .lumenfinGlassCard(cornerRadius: 18)
    }

    // MARK: - Helpers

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
                    isError ? LumenfinTheme.danger.opacity(0.4) : LumenfinTheme.actionBorder,
                    lineWidth: 1
                )
        )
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
