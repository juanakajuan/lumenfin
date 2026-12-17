import SwiftUI
import UIKit

// MARK: - Shared Sheet Styling Helpers

private struct SheetInputFieldModifier: ViewModifier {
    func body(content: Content) -> some View {
        content
            .foregroundStyle(LumenfinTheme.fgPrimary)
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            .background(
                RoundedRectangle(cornerRadius: 12, style: .continuous)
                    .fill(LumenfinTheme.surface)
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                    )
            )
    }
}

private extension View {
    func sheetInputField() -> some View {
        modifier(SheetInputFieldModifier())
    }
}

private func sheetStatusBanner(text: String, isError: Bool) -> some View {
    HStack(spacing: 8) {
        Image(systemName: isError ? "exclamationmark.circle.fill" : "checkmark.circle.fill")
            .foregroundStyle(isError ? LumenfinTheme.danger : LumenfinTheme.action)
        Text(text)
            .font(.caption)
            .foregroundStyle(LumenfinTheme.fgPrimary)
            .fixedSize(horizontal: false, vertical: true)
        Spacer(minLength: 0)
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

private func sanitizePinInput(_ raw: String) -> String {
    String(raw.filter(\.isNumber).prefix(4))
}

private struct ProfileColorSwatchesRow: View {
    @Binding var selectedColor: ProfileAvatarColor

    private let columns = Array(repeating: GridItem(.flexible(), spacing: 12), count: 4)

    var body: some View {
        LazyVGrid(columns: columns, spacing: 12) {
            ForEach(ProfileAvatarColor.allCases) { color in
                let isSelected = selectedColor == color
                Button {
                    selectedColor = color
                } label: {
                    VStack(spacing: 5) {
                        ZStack {
                            Circle()
                                .fill(color.swiftUIColor)
                                .frame(width: 40, height: 40)
                                .overlay(
                                    Circle()
                                        .strokeBorder(
                                            isSelected ? LumenfinTheme.borderActive : Color.clear,
                                            lineWidth: 2.5
                                        )
                                )

                            if isSelected {
                                Image(systemName: "checkmark")
                                    .font(.caption.weight(.bold))
                                    .foregroundStyle(.white)
                            }
                        }

                        Text(color.label)
                            .font(.caption2.weight(isSelected ? .semibold : .regular))
                            .foregroundStyle(isSelected ? LumenfinTheme.fgPrimary : LumenfinTheme.fgTertiary)
                    }
                }
                .buttonStyle(.plain)
            }
        }
    }
}

// MARK: - 1. Create Profile Sheet

public struct CreateProfileSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    @State private var name = ""
    @State private var avatarColor: ProfileAvatarColor = .accent
    @State private var copyAddons = true
    @State private var errorMessage: String?

    public init() {}

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Profile Name")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        TextField("e.g. Kids, Living Room", text: $name)
                            .textInputAutocapitalization(.words)
                            .autocorrectionDisabled()
                            .sheetInputField()
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        Text("Avatar Color")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        ProfileColorSwatchesRow(selectedColor: $avatarColor)
                    }

                    Toggle(isOn: $copyAddons) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Copy installed add-ons from active profile")
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                            Text("Start with the same catalogs and stream providers.")
                                .font(.caption)
                                .foregroundStyle(LumenfinTheme.fgTertiary)
                        }
                    }
                    .tint(LumenfinTheme.accent)
                    .padding(14)
                    .lumenfinGlassCard(cornerRadius: 14)

                    if let errorMessage {
                        sheetStatusBanner(text: errorMessage, isError: true)
                    }

                    Button {
                        submit()
                    } label: {
                        Text("Create Profile")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 13)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.accent)
                            )
                    }
                    .buttonStyle(.plain)
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .opacity(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? 0.55 : 1)
                }
                .padding(20)
            }
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("New Profile")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private func submit() {
        errorMessage = nil
        do {
            _ = try store.createProfile(name: name, color: avatarColor, copyAddons: copyAddons)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 2. Edit Profile Sheet

public struct EditProfileSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    private let profile: ProfileMeta
    @State private var name: String
    @State private var avatarColor: ProfileAvatarColor
    @State private var errorMessage: String?

    public init(profile: ProfileMeta) {
        self.profile = profile
        self._name = State(initialValue: profile.name)
        self._avatarColor = State(initialValue: profile.avatarColor)
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Profile Name")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        TextField("Profile name", text: $name)
                            .textInputAutocapitalization(.words)
                            .autocorrectionDisabled()
                            .sheetInputField()
                    }

                    VStack(alignment: .leading, spacing: 10) {
                        Text("Avatar Color")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        ProfileColorSwatchesRow(selectedColor: $avatarColor)
                    }

                    if let errorMessage {
                        sheetStatusBanner(text: errorMessage, isError: true)
                    }

                    Button {
                        submit()
                    } label: {
                        Text("Save Changes")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 13)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.accent)
                            )
                    }
                    .buttonStyle(.plain)
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .opacity(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? 0.55 : 1)
                }
                .padding(20)
            }
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("Edit Profile")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private func submit() {
        errorMessage = nil
        do {
            try store.updateProfile(id: profile.id, name: name, color: avatarColor)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 3. Delete Profile Sheet

public struct DeleteProfileSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    private let profile: ProfileMeta
    private let counts: ProfileCounts

    @State private var pinInput = ""
    @State private var errorMessage: String?

    public init(profile: ProfileMeta, counts: ProfileCounts) {
        self.profile = profile
        self.counts = counts
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    VStack(alignment: .leading, spacing: 10) {
                        HStack(spacing: 8) {
                            Image(systemName: "exclamationmark.triangle.fill")
                                .foregroundStyle(LumenfinTheme.danger)
                            Text("Delete \"\(profile.name)\"?")
                                .font(.headline.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                        }

                        Text("This permanently deletes this profile and all local data stored in it:")
                            .font(.subheadline)
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        VStack(alignment: .leading, spacing: 6) {
                            Label("\(counts.libraryCount) library item\(counts.libraryCount == 1 ? "" : "s")", systemImage: "bookmark.fill")
                            Label("\(counts.historyCount) watch history entr\(counts.historyCount == 1 ? "y" : "ies")", systemImage: "clock.fill")
                            Label("\(counts.addonCount) installed add-on\(counts.addonCount == 1 ? "" : "s")", systemImage: "puzzlepiece.extension.fill")
                        }
                        .font(.caption.weight(.medium))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                    }
                    .padding(14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .fill(LumenfinTheme.dangerSoft)
                            .overlay(
                                RoundedRectangle(cornerRadius: 14, style: .continuous)
                                    .strokeBorder(LumenfinTheme.dangerBorder, lineWidth: 1)
                            )
                    )

                    if profile.hasPin {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Enter 4-Digit Profile PIN to Confirm")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.fgSecondary)

                            SecureField("4-digit PIN", text: $pinInput)
                                .keyboardType(.numberPad)
                                .onChange(of: pinInput) { _, newValue in
                                    let sanitized = sanitizePinInput(newValue)
                                    if sanitized != newValue {
                                        pinInput = sanitized
                                    }
                                }
                                .sheetInputField()
                        }
                    }

                    if let errorMessage {
                        sheetStatusBanner(text: errorMessage, isError: true)
                    }

                    Button(role: .destructive) {
                        submit()
                    } label: {
                        Text("Delete Profile")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 13)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.danger)
                            )
                    }
                    .buttonStyle(.plain)
                    .disabled(profile.hasPin && pinInput.count != 4)
                    .opacity(profile.hasPin && pinInput.count != 4 ? 0.55 : 1)
                }
                .padding(20)
            }
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("Delete Profile")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private func submit() {
        errorMessage = nil
        do {
            try store.deleteProfile(id: profile.id, pin: profile.hasPin ? pinInput : nil)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 4. PIN Setup Sheet

public struct PinSetupSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    private enum ExistingPinMode: String, CaseIterable, Identifiable {
        case change
        case remove

        var id: String { rawValue }
        var title: String {
            switch self {
            case .change: return "Change PIN"
            case .remove: return "Remove PIN"
            }
        }
    }

    private let profile: ProfileMeta

    @State private var mode: ExistingPinMode = .change
    @State private var currentPin = ""
    @State private var newPin = ""
    @State private var confirmPin = ""
    @State private var errorMessage: String?

    public init(profile: ProfileMeta) {
        self.profile = profile
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Text("Protect \"\(profile.name)\" with a 4-digit PIN.")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgSecondary)

                    if profile.hasPin {
                        HStack(spacing: 4) {
                            ForEach(ExistingPinMode.allCases) { item in
                                let isSelected = mode == item
                                Button {
                                    mode = item
                                    errorMessage = nil
                                } label: {
                                    Text(item.title)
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

                    if profile.hasPin {
                        pinField(title: "Current 4-Digit PIN", text: $currentPin)
                    }

                    if !profile.hasPin || mode == .change {
                        pinField(title: "New 4-Digit PIN", text: $newPin)
                        pinField(title: "Confirm New PIN", text: $confirmPin)
                    }

                    if let errorMessage {
                        sheetStatusBanner(text: errorMessage, isError: true)
                    }

                    Button {
                        submit()
                    } label: {
                        Text(primaryButtonTitle)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 13)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(profile.hasPin && mode == .remove ? LumenfinTheme.danger : LumenfinTheme.accent)
                            )
                    }
                    .buttonStyle(.plain)
                }
                .padding(20)
            }
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle(profile.hasPin ? "Manage PIN" : "Set Profile PIN")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private var primaryButtonTitle: String {
        if !profile.hasPin { return "Set PIN" }
        return mode == .change ? "Update PIN" : "Remove PIN"
    }

    private func pinField(title: String, text: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(LumenfinTheme.fgSecondary)

            SecureField("••••", text: text)
                .keyboardType(.numberPad)
                .onChange(of: text.wrappedValue) { _, newValue in
                    let sanitized = sanitizePinInput(newValue)
                    if sanitized != newValue {
                        text.wrappedValue = sanitized
                    }
                }
                .sheetInputField()
        }
    }

    private func submit() {
        errorMessage = nil
        do {
            if !profile.hasPin {
                guard newPin.count == 4 else {
                    errorMessage = "PIN must be exactly 4 digits."
                    return
                }
                guard newPin == confirmPin else {
                    errorMessage = "PINs do not match."
                    return
                }
                try store.setProfilePin(id: profile.id, newPin: newPin)
            } else if mode == .change {
                guard currentPin.count == 4, newPin.count == 4 else {
                    errorMessage = "Enter 4 digits for both current and new PIN."
                    return
                }
                guard newPin == confirmPin else {
                    errorMessage = "New PINs do not match."
                    return
                }
                try store.changeProfilePin(id: profile.id, currentPin: currentPin, newPin: newPin)
            } else {
                guard currentPin.count == 4 else {
                    errorMessage = "Enter your current 4-digit PIN."
                    return
                }
                try store.removeProfilePin(id: profile.id, currentPin: currentPin)
            }
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 5. Clone Add-ons Sheet

public struct CloneAddonsSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    private let sourceProfile: ProfileMeta
    private let targetProfiles: [ProfileMeta]

    @State private var selectedTargetId: ProfileId?
    @State private var mode: AddonCloneMode = .merge
    @State private var errorMessage: String?

    public init(sourceProfile: ProfileMeta, targetProfiles: [ProfileMeta]) {
        self.sourceProfile = sourceProfile
        self.targetProfiles = targetProfiles
        self._selectedTargetId = State(initialValue: targetProfiles.first?.id)
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Text("Copy installed add-ons from \"\(sourceProfile.name)\" to another profile.")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgSecondary)

                    VStack(alignment: .leading, spacing: 8) {
                        Text("Target Profile")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        ForEach(targetProfiles) { target in
                            let isSelected = selectedTargetId == target.id
                            Button {
                                selectedTargetId = target.id
                            } label: {
                                HStack(spacing: 12) {
                                    Circle()
                                        .fill(target.avatarColor.swiftUIColor)
                                        .frame(width: 32, height: 32)
                                        .overlay {
                                            Text(target.initials)
                                                .font(.caption2.weight(.bold))
                                                .foregroundStyle(.white)
                                        }

                                    Text(target.name)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(LumenfinTheme.fgPrimary)

                                    Spacer()

                                    Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                                        .foregroundStyle(isSelected ? LumenfinTheme.accent : LumenfinTheme.fgMuted)
                                }
                                .padding(12)
                                .background(
                                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                                        .fill(isSelected ? LumenfinTheme.accentSoft : LumenfinTheme.surface)
                                        .overlay(
                                            RoundedRectangle(cornerRadius: 12, style: .continuous)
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

                    VStack(alignment: .leading, spacing: 8) {
                        Text("Clone Mode")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        HStack(spacing: 8) {
                            ForEach(AddonCloneMode.allCases) { item in
                                let isSelected = mode == item
                                Button {
                                    mode = item
                                } label: {
                                    Text(item.label)
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(isSelected ? .white : LumenfinTheme.fgSecondary)
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 10)
                                        .background(
                                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                                .fill(isSelected ? LumenfinTheme.accent : LumenfinTheme.surface)
                                                .overlay(
                                                    RoundedRectangle(cornerRadius: 12, style: .continuous)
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

                        Text(
                            mode == .merge
                                ? "Keep existing add-ons in the target profile and add any missing ones."
                                : "Overwrite the target profile's add-on list with this profile's add-ons."
                        )
                        .font(.caption)
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                    }

                    if let errorMessage {
                        sheetStatusBanner(text: errorMessage, isError: true)
                    }

                    Button {
                        submit()
                    } label: {
                        Text("Clone Add-ons")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.white)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 13)
                            .background(
                                RoundedRectangle(cornerRadius: 12, style: .continuous)
                                    .fill(LumenfinTheme.accent)
                            )
                    }
                    .buttonStyle(.plain)
                    .disabled(selectedTargetId == nil)
                    .opacity(selectedTargetId == nil ? 0.55 : 1)
                }
                .padding(20)
            }
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("Clone Add-ons")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private func submit() {
        guard let targetId = selectedTargetId else { return }
        errorMessage = nil
        do {
            try store.cloneAddons(from: sourceProfile.id, to: targetId, mode: mode)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 6. Change Password Sheet

public struct ChangePasswordSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    @State private var currentPassword = ""
    @State private var newPassword = ""
    @State private var confirmPassword = ""
    @State private var revokeOtherSessions = true
    @State private var isSubmitting = false
    @State private var errorMessage: String?

    public init() {}

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    SecureField("Current Password", text: $currentPassword)
                        .textContentType(.password)
                        .sheetInputField()

                    SecureField("New Password", text: $newPassword)
                        .textContentType(.newPassword)
                        .sheetInputField()

                    SecureField("Confirm New Password", text: $confirmPassword)
                        .textContentType(.newPassword)
                        .sheetInputField()

                    Toggle(isOn: $revokeOtherSessions) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Sign out other devices")
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                            Text("Revoke all other active sessions after updating your password.")
                                .font(.caption)
                                .foregroundStyle(LumenfinTheme.fgTertiary)
                        }
                    }
                    .tint(LumenfinTheme.accent)
                    .padding(14)
                    .lumenfinGlassCard(cornerRadius: 14)

                    if let errorMessage {
                        sheetStatusBanner(text: errorMessage, isError: true)
                    }

                    Button {
                        Task { await submit() }
                    } label: {
                        HStack(spacing: 8) {
                            if isSubmitting {
                                ProgressView()
                                    .tint(.white)
                                    .scaleEffect(0.85)
                            }
                            Text("Update Password")
                        }
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.white)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 13)
                        .background(
                            RoundedRectangle(cornerRadius: 12, style: .continuous)
                                .fill(LumenfinTheme.accent)
                        )
                    }
                    .buttonStyle(.plain)
                    .disabled(isDisabled)
                    .opacity(isDisabled ? 0.55 : 1)
                }
                .padding(20)
            }
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("Change Password")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private var isDisabled: Bool {
        isSubmitting || currentPassword.isEmpty || newPassword.isEmpty || confirmPassword.isEmpty
    }

    private func submit() async {
        guard newPassword == confirmPassword else {
            errorMessage = "New passwords do not match."
            return
        }
        isSubmitting = true
        errorMessage = nil
        defer { isSubmitting = false }

        do {
            let response = try await store.changeSyncPassword(
                currentPassword: currentPassword,
                newPassword: newPassword,
                confirmPassword: confirmPassword,
                revokeOtherSessions: revokeOtherSessions
            )
            if response.revokedSessions > 0 {
                store.syncStatusMessage = "Password updated and \(response.revokedSessions) other session(s) signed out."
            } else {
                store.syncStatusMessage = "Password updated."
            }
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 7. Active Sessions Sheet

public struct ActiveSessionsSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    @State private var sessions: [SessionInfo] = []
    @State private var isLoading = true
    @State private var isMutating = false
    @State private var errorMessage: String?
    @State private var statusMessage: String?

    public init() {}

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if let statusMessage {
                        sheetStatusBanner(text: statusMessage, isError: false)
                    }
                    if let errorMessage {
                        sheetStatusBanner(text: errorMessage, isError: true)
                    }

                    if isLoading {
                        HStack(spacing: 10) {
                            ProgressView()
                                .tint(LumenfinTheme.fgPrimary)
                            Text("Loading active sessions...")
                                .font(.subheadline)
                                .foregroundStyle(LumenfinTheme.fgSecondary)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 32)
                    } else if sessions.isEmpty {
                        Text("No active sessions found.")
                            .font(.subheadline)
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(16)
                            .lumenfinGlassCard(cornerRadius: 14)
                    } else {
                        ForEach(sessions) { session in
                            sessionRow(session)
                        }

                        if sessions.contains(where: { !$0.current }) {
                            Button(role: .destructive) {
                                Task { await revokeOthers() }
                            } label: {
                                Label("Sign Out Other Devices", systemImage: "rectangle.portrait.and.arrow.right")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(LumenfinTheme.danger)
                                    .frame(maxWidth: .infinity)
                                    .padding(.vertical, 12)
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
                            .disabled(isMutating)
                        }
                    }
                }
                .padding(20)
            }
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("Active Sessions")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
                ToolbarItem(placement: .primaryAction) {
                    Button {
                        Task { await loadSessions() }
                    } label: {
                        Image(systemName: "arrow.clockwise")
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                    }
                    .disabled(isLoading || isMutating)
                }
            }
            .task {
                await loadSessions()
            }
        }
        .preferredColorScheme(.dark)
    }

    private func sessionRow(_ session: SessionInfo) -> some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 5) {
                HStack(spacing: 6) {
                    Text("Session \(String(session.id.prefix(8)))")
                        .font(.subheadline.weight(.semibold).monospaced())
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    if session.current {
                        Text("This device")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.action)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(Capsule().fill(LumenfinTheme.actionSoft))
                            .overlay(Capsule().strokeBorder(LumenfinTheme.actionBorder, lineWidth: 1))
                    }
                }

                Text("Signed in: \(formatTimestamp(session.createdAtMs))")
                    .font(.caption)
                    .foregroundStyle(LumenfinTheme.fgSecondary)

                Text("Expires: \(formatTimestamp(session.expiresAtMs))")
                    .font(.caption2)
                    .foregroundStyle(LumenfinTheme.fgTertiary)
            }

            Spacer(minLength: 8)

            Button(role: .destructive) {
                Task { await revoke(session: session) }
            } label: {
                Text("Revoke")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(LumenfinTheme.danger)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 7)
                    .background(
                        Capsule()
                            .fill(LumenfinTheme.dangerSoft)
                            .overlay(
                                Capsule()
                                    .strokeBorder(LumenfinTheme.dangerBorder, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.plain)
            .disabled(isMutating)
        }
        .padding(14)
        .lumenfinGlassCard(cornerRadius: 14)
    }

    private func formatTimestamp(_ ms: Int64) -> String {
        guard ms > 0 else { return "Unknown" }
        let date = Date(timeIntervalSince1970: Double(ms) / 1000.0)
        return date.formatted(date: .abbreviated, time: .shortened)
    }

    private func loadSessions() async {
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }
        do {
            sessions = try await store.listSyncSessions()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func revoke(session: SessionInfo) async {
        isMutating = true
        errorMessage = nil
        statusMessage = nil
        defer { isMutating = false }
        do {
            let response = try await store.revokeSyncSession(id: session.id)
            if response.revokedCurrent {
                dismiss()
                return
            }
            sessions.removeAll { $0.id == session.id }
            statusMessage = "Session revoked."
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func revokeOthers() async {
        isMutating = true
        errorMessage = nil
        statusMessage = nil
        defer { isMutating = false }
        do {
            let response = try await store.revokeOtherSyncSessions()
            statusMessage = "Signed out \(response.revokedSessions) other device\(response.revokedSessions == 1 ? "" : "s")."
            await loadSessions()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 8. Clear Cloud History Sheet

public struct ClearCloudHistorySheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    @State private var isSubmitting = false
    @State private var errorMessage: String?

    public init() {}

    public var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 18) {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(LumenfinTheme.warning)
                        Text("Clear Cloud & Local Watch History?")
                            .font(.headline.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                    }

                    Text("This removes all watch progress and Continue Watching entries from Lumenfin Cloud Sync across all your signed-in devices, as well as on this device.")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
                .padding(14)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(LumenfinTheme.warningSoft)
                        .overlay(
                            RoundedRectangle(cornerRadius: 14, style: .continuous)
                                .strokeBorder(LumenfinTheme.warningBorder, lineWidth: 1)
                        )
                )

                if let errorMessage {
                    sheetStatusBanner(text: errorMessage, isError: true)
                }

                Button(role: .destructive) {
                    Task { await submit() }
                } label: {
                    HStack(spacing: 8) {
                        if isSubmitting {
                            ProgressView()
                                .tint(.white)
                                .scaleEffect(0.85)
                        }
                        Text("Clear Cloud History")
                    }
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 13)
                    .background(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(LumenfinTheme.danger)
                    )
                }
                .buttonStyle(.plain)
                .disabled(isSubmitting)

                Spacer()
            }
            .padding(20)
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("Clear Cloud History")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private func submit() async {
        isSubmitting = true
        errorMessage = nil
        defer { isSubmitting = false }
        do {
            let response = try await store.clearCloudHistory()
            store.syncStatusMessage = "Cleared \(response.cleared) cloud history item\(response.cleared == 1 ? "" : "s")."
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 9. Delete Account Sheet

public struct DeleteAccountSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    @State private var password = ""
    @State private var isSubmitting = false
    @State private var errorMessage: String?

    public init() {}

    public var body: some View {
        NavigationStack {
            VStack(alignment: .leading, spacing: 18) {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        Image(systemName: "trash.fill")
                            .foregroundStyle(LumenfinTheme.danger)
                        Text("Delete Lumenfin Sync Account?")
                            .font(.headline.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                    }

                    Text("This permanently deletes your cloud sync account, synced library, and synced progress on the server. Local data on this device remains untouched.")
                        .font(.subheadline)
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
                .padding(14)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .fill(LumenfinTheme.dangerSoft)
                        .overlay(
                            RoundedRectangle(cornerRadius: 14, style: .continuous)
                                .strokeBorder(LumenfinTheme.dangerBorder, lineWidth: 1)
                        )
                )

                VStack(alignment: .leading, spacing: 6) {
                    Text("Confirm Password")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(LumenfinTheme.fgSecondary)

                    SecureField("Enter your password", text: $password)
                        .textContentType(.password)
                        .sheetInputField()
                }

                if let errorMessage {
                    sheetStatusBanner(text: errorMessage, isError: true)
                }

                Button(role: .destructive) {
                    Task { await submit() }
                } label: {
                    HStack(spacing: 8) {
                        if isSubmitting {
                            ProgressView()
                                .tint(.white)
                                .scaleEffect(0.85)
                        }
                        Text("Permanently Delete Account")
                    }
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 13)
                    .background(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .fill(LumenfinTheme.danger)
                    )
                }
                .buttonStyle(.plain)
                .disabled(isSubmitting || password.isEmpty)
                .opacity(isSubmitting || password.isEmpty ? 0.55 : 1)

                Spacer()
            }
            .padding(20)
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("Delete Account")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private func submit() async {
        isSubmitting = true
        errorMessage = nil
        defer { isSubmitting = false }
        do {
            try await store.deleteSyncAccount(password: password)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - 10. Stremio Device Link Sheet

public struct StremioDeviceLinkSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    @State private var linkCode: StremioLinkCode?
    @State private var isCreating = true
    @State private var errorMessage: String?
    @State private var copiedCode = false
    @State private var linkedSuccessfully = false

    public init() {}

    public var body: some View {
        NavigationStack {
            VStack(spacing: 20) {
                if isCreating {
                    VStack(spacing: 12) {
                        ProgressView()
                            .tint(LumenfinTheme.fgPrimary)
                        Text("Generating Stremio link code...")
                            .font(.subheadline)
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let linkCode {
                    VStack(spacing: 16) {
                        Text("Open the link below in your browser and approve this device to sign in without entering your password.")
                            .font(.subheadline)
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .multilineTextAlignment(.center)

                        VStack(spacing: 8) {
                            Text("PAIRING CODE")
                                .font(.caption2.weight(.bold))
                                .tracking(1.0)
                                .foregroundStyle(LumenfinTheme.fgTertiary)

                            Text(linkCode.code)
                                .font(.system(size: 32, weight: .bold, design: .monospaced))
                                .foregroundStyle(LumenfinTheme.fgPrimary)
                                .tracking(4)

                            Button {
                                UIPasteboard.general.string = linkCode.code
                                copiedCode = true
                            } label: {
                                Label(copiedCode ? "Copied" : "Copy Code", systemImage: copiedCode ? "checkmark" : "doc.on.doc")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(LumenfinTheme.accent)
                            }
                            .buttonStyle(.plain)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 20)
                        .lumenfinGlassCard(cornerRadius: 16)

                        Button {
                            openURL(linkCode.link)
                        } label: {
                            Label("Open Stremio Link in Browser", systemImage: "safari.fill")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.white)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 13)
                                .background(
                                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                                        .fill(LumenfinTheme.accent)
                                )
                        }
                        .buttonStyle(.plain)

                        if linkedSuccessfully {
                            sheetStatusBanner(text: "Stremio account linked and synced!", isError: false)
                        } else {
                            HStack(spacing: 8) {
                                ProgressView()
                                    .controlSize(.small)
                                    .tint(LumenfinTheme.fgSecondary)
                                Text("Waiting for browser approval...")
                                    .font(.caption)
                                    .foregroundStyle(LumenfinTheme.fgTertiary)
                            }
                        }

                        if let errorMessage {
                            sheetStatusBanner(text: errorMessage, isError: true)
                        }
                    }
                    Spacer()
                } else {
                    VStack(spacing: 14) {
                        if let errorMessage {
                            sheetStatusBanner(text: errorMessage, isError: true)
                        }
                        Button {
                            Task { await createCode() }
                        } label: {
                            Label("Try Again", systemImage: "arrow.clockwise")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 20)
                                .padding(.vertical, 11)
                                .background(Capsule().fill(LumenfinTheme.accent))
                        }
                        .buttonStyle(.plain)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .padding(20)
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("Link Stremio Account")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
            .task {
                await createCode()
            }
            .task(id: linkCode?.code) {
                await pollLoop()
            }
        }
        .preferredColorScheme(.dark)
    }

    private func createCode() async {
        isCreating = true
        errorMessage = nil
        copiedCode = false
        defer { isCreating = false }
        do {
            linkCode = try await store.createStremioLinkCode()
        } catch is CancellationError {
            return
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func pollLoop() async {
        guard let code = linkCode?.code else { return }
        while !Task.isCancelled && !linkedSuccessfully {
            try? await Task.sleep(for: .seconds(3))
            if Task.isCancelled { break }
            do {
                let completed = try await store.pollStremioLinkCode(code)
                if completed {
                    linkedSuccessfully = true
                    try? await Task.sleep(for: .milliseconds(700))
                    dismiss()
                    return
                }
            } catch is CancellationError {
                return
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}

// MARK: - 11. Add-on Detail Sheet

public enum AddonDetailItem: Identifiable, Hashable, Sendable {
    case installed(Addon)
    case directory(AddonListing)

    public var id: String {
        switch self {
        case .installed(let addon): return "installed::\(addon.id)"
        case .directory(let listing): return "directory::\(listing.id)"
        }
    }
}

public struct AddonDetailSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL

    private let item: AddonDetailItem

    @State private var isWorking = false
    @State private var statusMessage: String?
    @State private var errorMessage: String?

    public init(item: AddonDetailItem) {
        self.item = item
    }

    private var installedAddon: Addon? {
        switch item {
        case .installed(let addon):
            return store.addons.first(where: { $0.id == addon.id }) ?? addon
        case .directory(let listing):
            return store.addons.first(where: { $0.url == listing.manifestURL })
        }
    }

    private var name: String {
        switch item {
        case .installed(let addon): return addon.name
        case .directory(let listing): return listing.name
        }
    }

    private var version: String? {
        switch item {
        case .installed(let addon): return addon.version
        case .directory(let listing): return listing.version
        }
    }

    private var descriptionText: String? {
        switch item {
        case .installed(let addon): return addon.description
        case .directory(let listing): return listing.description.isEmpty ? nil : listing.description
        }
    }

    private var logoURL: URL? {
        switch item {
        case .installed(let addon): return addon.logo
        case .directory(let listing): return listing.logo
        }
    }

    private var manifestURL: URL {
        switch item {
        case .installed(let addon): return addon.url
        case .directory(let listing): return listing.manifestURL
        }
    }

    private var types: [String] {
        switch item {
        case .installed(let addon): return addon.types
        case .directory(let listing): return listing.types
        }
    }

    private var resources: [AddonResource] {
        installedAddon?.resources ?? []
    }

    private var configureURL: URL? {
        switch item {
        case .installed(let addon):
            guard addon.configurable else { return nil }
            return derivedConfigureURL(from: addon.url)
        case .directory(let listing):
            if let url = listing.configureURL {
                return url
            }
            return nil
        }
    }

    private var isCore: Bool {
        installedAddon.map { store.isCoreAddon($0) } ?? false
    }

    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    HStack(alignment: .center, spacing: 14) {
                        AsyncImage(url: logoURL) { phase in
                            switch phase {
                            case .success(let image):
                                image
                                    .resizable()
                                    .scaledToFill()
                            default:
                                Image(systemName: "puzzlepiece.extension.fill")
                                    .font(.title2)
                                    .foregroundStyle(LumenfinTheme.accent)
                            }
                        }
                        .frame(width: 56, height: 56)
                        .background(LumenfinTheme.surface)
                        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                        .overlay(
                            RoundedRectangle(cornerRadius: 14, style: .continuous)
                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                        )

                        VStack(alignment: .leading, spacing: 4) {
                            Text(name)
                                .font(.title3.weight(.bold))
                                .foregroundStyle(LumenfinTheme.fgPrimary)

                            HStack(spacing: 6) {
                                if let version, !version.isEmpty {
                                    Text("v\(version)")
                                        .font(.caption.weight(.semibold).monospacedDigit())
                                        .foregroundStyle(LumenfinTheme.fgSecondary)
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 3)
                                        .background(Capsule().fill(LumenfinTheme.surface))
                                }

                                if isCore {
                                    Text("Core")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(LumenfinTheme.accent)
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 3)
                                        .background(Capsule().fill(LumenfinTheme.accentSoft))
                                        .overlay(Capsule().strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1))
                                }
                            }
                        }
                    }

                    if let descriptionText, !descriptionText.isEmpty {
                        Text(descriptionText)
                            .font(.subheadline)
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        Text("Manifest URL")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(LumenfinTheme.fgTertiary)

                        HStack(spacing: 8) {
                            Text(manifestURL.absoluteString)
                                .font(.caption.monospaced())
                                .foregroundStyle(LumenfinTheme.fgSecondary)
                                .lineLimit(2)

                            Spacer(minLength: 4)

                            Button {
                                UIPasteboard.general.string = manifestURL.absoluteString
                                statusMessage = "Copied manifest URL."
                            } label: {
                                Image(systemName: "doc.on.doc")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(LumenfinTheme.fgPrimary)
                                    .padding(8)
                                    .background(Circle().fill(LumenfinTheme.surfaceHover))
                            }
                            .buttonStyle(.plain)
                        }
                        .padding(12)
                        .lumenfinGlassCard(cornerRadius: 12)
                    }

                    if !types.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Supported Types")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.fgTertiary)

                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(spacing: 6) {
                                    ForEach(types, id: \.self) { kind in
                                        Text(kind.capitalized)
                                            .font(.caption.weight(.medium))
                                            .foregroundStyle(LumenfinTheme.fgPrimary)
                                            .padding(.horizontal, 10)
                                            .padding(.vertical, 5)
                                            .background(Capsule().fill(LumenfinTheme.surface))
                                    }
                                }
                            }
                        }
                    }

                    if !resources.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Resources")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(LumenfinTheme.fgTertiary)

                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(spacing: 6) {
                                    ForEach(resources, id: \.self) { res in
                                        Text(res.name.capitalized)
                                            .font(.caption.weight(.medium))
                                            .foregroundStyle(LumenfinTheme.accent)
                                            .padding(.horizontal, 10)
                                            .padding(.vertical, 5)
                                            .background(Capsule().fill(LumenfinTheme.accentSoft))
                                            .overlay(Capsule().strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1))
                                    }
                                }
                            }
                        }
                    }

                    if let statusMessage {
                        sheetStatusBanner(text: statusMessage, isError: false)
                    }
                    if let errorMessage {
                        sheetStatusBanner(text: errorMessage, isError: true)
                    }

                    VStack(spacing: 10) {
                        HStack(spacing: 10) {
                            if let configureURL {
                                Button {
                                    openURL(configureURL)
                                } label: {
                                    Label("Configure", systemImage: "slider.horizontal.3")
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(LumenfinTheme.fgPrimary)
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 12)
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
                            }

                            ShareLink(item: manifestURL) {
                                Label("Share", systemImage: "square.and.arrow.up")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(LumenfinTheme.fgPrimary)
                                    .frame(maxWidth: .infinity)
                                    .padding(.vertical, 12)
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
                        }

                        if let installed = installedAddon {
                            Button {
                                Task { await refresh(installed) }
                            } label: {
                                HStack(spacing: 8) {
                                    if isWorking {
                                        ProgressView()
                                            .tint(.white)
                                            .scaleEffect(0.85)
                                    } else {
                                        Image(systemName: "arrow.clockwise")
                                    }
                                    Text("Refresh Manifest")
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
                            .disabled(isWorking)

                            if !isCore {
                                Button(role: .destructive) {
                                    store.removeAddon(installed)
                                    dismiss()
                                } label: {
                                    Label("Uninstall Add-on", systemImage: "trash")
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(LumenfinTheme.danger)
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 12)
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
                        } else {
                            Button {
                                Task { await installListing() }
                            } label: {
                                HStack(spacing: 8) {
                                    if isWorking {
                                        ProgressView()
                                            .tint(.white)
                                            .scaleEffect(0.85)
                                    } else {
                                        Image(systemName: "arrow.down.circle.fill")
                                    }
                                    Text("Install Add-on")
                                }
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.white)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 12)
                                .background(
                                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                                        .fill(LumenfinTheme.action)
                                )
                            }
                            .buttonStyle(.plain)
                            .disabled(isWorking)
                        }
                    }
                }
                .padding(20)
            }
            .background(LumenfinTheme.bgPrimary.ignoresSafeArea())
            .navigationTitle("Add-on Details")
            .navigationBarTitleDisplayMode(.inline)
            .toolbarColorScheme(.dark, for: .navigationBar)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                }
            }
        }
        .preferredColorScheme(.dark)
    }

    private func derivedConfigureURL(from url: URL) -> URL? {
        let raw = url.absoluteString
        if raw.lowercased().hasSuffix("/manifest.json") {
            let prefix = String(raw.dropLast("/manifest.json".count))
            return URL(string: "\(prefix)/configure")
        }
        return url.deletingLastPathComponent().appendingPathComponent("configure")
    }

    private func refresh(_ addon: Addon) async {
        isWorking = true
        statusMessage = nil
        errorMessage = nil
        defer { isWorking = false }
        do {
            try await store.refreshAddon(id: addon.id)
            statusMessage = "Manifest refreshed."
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func installListing() async {
        isWorking = true
        statusMessage = nil
        errorMessage = nil
        defer { isWorking = false }
        await store.installAddon(from: manifestURL.absoluteString)
        if let err = store.addonErrorMessage, !err.isEmpty {
            errorMessage = err
        } else {
            statusMessage = "Installed \(name)."
        }
    }
}

// MARK: - 12. Native Share Sheet Wrapper for File Export

public struct ActivityShareSheet: UIViewControllerRepresentable {
    public let activityItems: [URL]

    public init(activityItems: [URL]) {
        self.activityItems = activityItems
    }

    public func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: activityItems, applicationActivities: nil)
    }

    public func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}
