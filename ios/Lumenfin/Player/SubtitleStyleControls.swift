import SwiftUI

// MARK: - Live Cinema Subtitle Preview Stage

public struct SubtitlePreviewStage: View {
    public let appearance: SubtitleAppearance
    public let backgroundColor: SubtitleBackgroundColor
    public let outlineColor: SubtitleOutlineColor
    public let assStyling: Bool
    public let compact: Bool

    public init(
        appearance: SubtitleAppearance,
        backgroundColor: SubtitleBackgroundColor,
        outlineColor: SubtitleOutlineColor,
        assStyling: Bool = true,
        compact: Bool = false
    ) {
        self.appearance = appearance
        self.backgroundColor = backgroundColor
        self.outlineColor = outlineColor
        self.assStyling = assStyling
        self.compact = compact
    }

    private var sampleCueLines: [SubtitleCueLine] {
        if compact {
            return [
                SubtitleCueLine(spans: [
                    SubtitleCueSpan(text: "The spice must "),
                    SubtitleCueSpan(text: "flow", isItalic: true),
                    SubtitleCueSpan(text: "."),
                ])
            ]
        }
        return [
            SubtitleCueLine(spans: [
                SubtitleCueSpan(text: "The spice must "),
                SubtitleCueSpan(text: "flow", isItalic: true),
                SubtitleCueSpan(text: "."),
            ]),
            SubtitleCueLine(plainText: "He who controls it controls the universe.")
        ]
    }

    private var previewScale: CGFloat {
        compact ? 0.72 : 0.84
    }

    private var normalizedVerticalPadding: CGFloat {
        let range = SubtitleAppearance.verticalMarginRange
        let fraction = (appearance.verticalMargin - range.lowerBound) / (range.upperBound - range.lowerBound)
        let clamped = min(max(fraction, 0.0), 1.0)
        return compact
            ? CGFloat(8.0 + clamped * 20.0)
            : CGFloat(10.0 + clamped * 34.0)
    }

    public var body: some View {
        ZStack(alignment: .bottom) {
            // Subtle cinematic scene backdrop (mix of dark shadow & warm highlights to test contrast)
            LinearGradient(
                stops: [
                    .init(color: Color(hex: 0x1E2233), location: 0.0),
                    .init(color: Color(hex: 0x191B26), location: 0.42),
                    .init(color: Color(hex: 0x26211C), location: 0.74),
                    .init(color: Color(hex: 0x0C0D12), location: 1.0)
                ],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            .overlay {
                RadialGradient(
                    colors: [Color(hex: 0xD4A36A, alpha: 0.20), Color.clear],
                    center: UnitPoint(x: 0.72, y: 0.35),
                    startRadius: 8,
                    endRadius: compact ? 130 : 190
                )
            }
            .overlay(alignment: .topLeading) {
                    HStack(spacing: 5) {
                        Circle()
                            .fill(LumenfinTheme.accent)
                            .frame(width: 5, height: 5)
                        Text("PREVIEW")
                            .font(.system(size: 8.5, weight: .bold))
                            .tracking(0.8)
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                    }
                    .padding(.horizontal, 9)
                    .padding(.top, 6)
            }

            SubtitleRenderView(
                cueLines: sampleCueLines,
                appearance: appearance,
                backgroundColor: backgroundColor,
                outlineColor: outlineColor,
                assStyling: assStyling,
                fontScale: previewScale
            )
            .padding(.horizontal, 12)
            .padding(.top, compact ? 20 : 28)
            .padding(.bottom, compact ? 10 : normalizedVerticalPadding)
        }
        .frame(maxWidth: .infinity)
        .frame(minHeight: compact ? 62 : 118)
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
        )
        .animation(.easeOut(duration: 0.14), value: appearance)
        .animation(.easeOut(duration: 0.14), value: backgroundColor)
        .animation(.easeOut(duration: 0.14), value: outlineColor)
    }
}

// MARK: - Quick 1-Tap Subtitle Style Presets

public struct SubtitlePresetStrip: View {
    @Environment(AppStore.self) private var store

    public init() {}

    private func isPresetActive(_ preset: SubtitleStylePreset) -> Bool {
        let current = store.subtitleAppearance
        let target = preset.appearance
        return current.color == target.color
            && current.fontFamily == target.fontFamily
            && current.outlineThickness == target.outlineThickness
            && current.dropShadow == target.dropShadow
            && store.subtitleBackgroundColor == preset.backgroundColor
            && store.subtitleOutlineColor == preset.outlineColor
            && abs(current.backgroundOpacity - target.backgroundOpacity) < 0.08
    }

    public var body: some View {
        HStack(spacing: 6) {
            ForEach(SubtitleStylePreset.allCases) { preset in
                let active = isPresetActive(preset)
                Button {
                    withAnimation(.snappy(duration: 0.18)) {
                        var next = preset.appearance
                        // Keep the user's preferred font size and vertical offset when switching style presets
                        next.fontSize = store.subtitleAppearance.fontSize
                        next.verticalMargin = store.subtitleAppearance.verticalMargin
                        store.subtitleAppearance = next
                        store.subtitleBackgroundColor = preset.backgroundColor
                        store.subtitleOutlineColor = preset.outlineColor
                    }
                } label: {
                    Text(preset.label)
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(active ? Color.white : LumenfinTheme.fgSecondary)
                        .lineLimit(1)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 7)
                        .background(
                            RoundedRectangle(cornerRadius: 9, style: .continuous)
                                .fill(active ? LumenfinTheme.accent : LumenfinTheme.surface)
                                .overlay(
                                    RoundedRectangle(cornerRadius: 9, style: .continuous)
                                        .strokeBorder(
                                            active ? LumenfinTheme.accentHover : LumenfinTheme.borderSubtle,
                                            lineWidth: 1
                                        )
                                )
                        )
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(active ? .isSelected : [])
            }
        }
    }
}

// MARK: - Shared Subtitle Style Editor

public struct SubtitleStyleEditor: View {
    @Environment(AppStore.self) private var store

    public let compact: Bool
    public let onAssStylingChanged: (@MainActor (Bool) -> Void)?

    public init(
        compact: Bool = false,
        onAssStylingChanged: (@MainActor (Bool) -> Void)? = nil
    ) {
        self.compact = compact
        self.onAssStylingChanged = onAssStylingChanged
    }

    private var appearance: SubtitleAppearance {
        store.subtitleAppearance
    }

    private var effectiveOutlineThickness: SubtitleOutlineThickness {
        store.subtitleOutlineColor == .none ? .none : appearance.outlineThickness
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: compact ? 10 : 12) {
            // Quick 1-tap style presets
            SubtitlePresetStrip()

            // Typography Card (Size, Font Family, Bold)
            groupedSection {
                // Font Size
                VStack(alignment: .leading, spacing: 7) {
                    HStack(spacing: 8) {
                        Text("Font Size")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)

                        Spacer()

                        compactStepButton(systemImage: "minus", disabled: appearance.fontSize <= SubtitleAppearance.fontSizeRange.lowerBound) {
                            updateAppearance { $0.fontSize = ($0.fontSize - 2).rounded() }
                        }

                        Text("\(Int(appearance.fontSize.rounded()))pt")
                            .font(.system(size: 12.5, weight: .bold).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.accent)
                            .frame(minWidth: 38, alignment: .center)

                        compactStepButton(systemImage: "plus", disabled: appearance.fontSize >= SubtitleAppearance.fontSizeRange.upperBound) {
                            updateAppearance { $0.fontSize = ($0.fontSize + 2).rounded() }
                        }
                    }

                    Slider(
                        value: Binding(
                            get: { store.subtitleAppearance.fontSize },
                            set: { newValue in
                                updateAppearance { $0.fontSize = newValue.rounded() }
                            }
                        ),
                        in: SubtitleAppearance.fontSizeRange,
                        step: 1.0
                    )
                    .tint(LumenfinTheme.accent)
                }

                hairlineDivider

                // Font Family
                VStack(alignment: .leading, spacing: 7) {
                    Text("Font")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)

                    Picker(
                        "Font",
                        selection: Binding(
                            get: { store.subtitleAppearance.fontFamily },
                            set: { family in updateAppearance { $0.fontFamily = family } }
                        )
                    ) {
                        ForEach(SubtitleFontFamily.allCases) { family in
                            Text(family.label).tag(family)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                }

                hairlineDivider

                // Bold Weight
                Toggle(
                    isOn: Binding(
                        get: { store.subtitleAppearance.isBold },
                        set: { bold in updateAppearance { $0.isBold = bold } }
                    )
                ) {
                    Text("Bold Text")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                }
                .tint(LumenfinTheme.accent)
            }

            // Colors & Edge Card
            groupedSection {
                // Direct 1-tap Text Color swatches
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text("Text Color")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        Text(appearance.color.title)
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                    }

                    HStack(spacing: 12) {
                        ForEach(SubtitleColorPreset.allCases) { preset in
                            let selected = appearance.color == preset
                            Button {
                                updateAppearance { $0.color = preset }
                            } label: {
                                ZStack {
                                    Circle()
                                        .fill(Color(hex: preset.hexRGB))
                                        .frame(width: 26, height: 26)
                                        .overlay(
                                            Circle()
                                                .strokeBorder(Color.white.opacity(0.24), lineWidth: 1)
                                        )

                                    if selected {
                                        Circle()
                                            .strokeBorder(LumenfinTheme.accent, lineWidth: 2.5)
                                            .frame(width: 34, height: 34)
                                    }
                                }
                                .frame(width: 34, height: 34)
                                .contentShape(Circle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("Text Color \(preset.title)")
                            .accessibilityAddTraits(selected ? .isSelected : [])
                        }
                        Spacer(minLength: 0)
                    }
                }

                hairlineDivider

                // Outline Thickness + Color
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text("Outline")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        if effectiveOutlineThickness != .none {
                            HStack(spacing: 6) {
                                outlineColorDot(.black, label: "Black")
                                outlineColorDot(.darkGray, label: "Dark Gray")
                            }
                        }
                    }

                    Picker(
                        "Outline Thickness",
                        selection: Binding(
                            get: { effectiveOutlineThickness },
                            set: { thickness in
                                if thickness == .none {
                                    store.subtitleOutlineColor = .none
                                    updateAppearance { $0.outlineThickness = .none }
                                } else {
                                    if store.subtitleOutlineColor == .none {
                                        store.subtitleOutlineColor = .black
                                    }
                                    updateAppearance { $0.outlineThickness = thickness }
                                }
                            }
                        )
                    ) {
                        ForEach(SubtitleOutlineThickness.allCases) { thickness in
                            Text(thickness.label).tag(thickness)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                }

                hairlineDivider

                // Drop Shadow Toggle
                Toggle(
                    isOn: Binding(
                        get: { store.subtitleAppearance.dropShadow },
                        set: { enabled in updateAppearance { $0.dropShadow = enabled } }
                    )
                ) {
                    Text("Drop Shadow")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.fgPrimary)
                }
                .tint(LumenfinTheme.accent)
            }

            // Background & Position Card
            groupedSection {
                // Background Style Chips
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text("Background")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        Text(
                            store.subtitleBackgroundColor == .none || appearance.backgroundOpacity <= 0.01
                                ? "Off"
                                : "\(store.subtitleBackgroundColor.label) · \(Int((appearance.backgroundOpacity * 100).rounded()))%"
                        )
                        .font(.system(size: 12, weight: .medium).monospacedDigit())
                        .foregroundStyle(LumenfinTheme.fgSecondary)
                    }

                    HStack(spacing: 6) {
                        ForEach(SubtitleBackgroundColor.allCases) { bg in
                            let isSelected = (bg == .none)
                                ? (store.subtitleBackgroundColor == .none || appearance.backgroundOpacity <= 0.01)
                                : (store.subtitleBackgroundColor == bg && appearance.backgroundOpacity > 0.01)

                            Button {
                                selectBackgroundColor(bg)
                            } label: {
                                Text(bg.label)
                                    .font(.system(size: 11.5, weight: .semibold))
                                    .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgSecondary)
                                    .lineLimit(1)
                                    .frame(maxWidth: .infinity)
                                    .padding(.vertical, 6.5)
                                    .background(
                                        RoundedRectangle(cornerRadius: 8, style: .continuous)
                                            .fill(isSelected ? LumenfinTheme.accent : LumenfinTheme.surface)
                                            .overlay(
                                                RoundedRectangle(cornerRadius: 8, style: .continuous)
                                                    .strokeBorder(
                                                        isSelected ? LumenfinTheme.accentHover : LumenfinTheme.borderSubtle,
                                                        lineWidth: 1
                                                    )
                                            )
                                    )
                            }
                            .buttonStyle(.plain)
                            .accessibilityAddTraits(isSelected ? .isSelected : [])
                        }
                    }

                    HStack(spacing: 8) {
                        Text("Opacity")
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(LumenfinTheme.fgSecondary)

                        Slider(
                            value: Binding(
                                get: {
                                    store.subtitleBackgroundColor == .none ? 0.0 : store.subtitleAppearance.backgroundOpacity
                                },
                                set: { newValue in
                                    let snapped = (newValue * 20).rounded() / 20
                                    if snapped <= 0.01 {
                                        store.subtitleBackgroundColor = .none
                                        updateAppearance { $0.backgroundOpacity = 0.0 }
                                    } else {
                                        if store.subtitleBackgroundColor == .none {
                                            store.subtitleBackgroundColor = .translucentBlack
                                        }
                                        updateAppearance { $0.backgroundOpacity = snapped }
                                    }
                                }
                            ),
                            in: SubtitleAppearance.backgroundOpacityRange,
                            step: 0.05
                        )
                        .tint(LumenfinTheme.accent)

                        Text("\(Int(((store.subtitleBackgroundColor == .none ? 0.0 : appearance.backgroundOpacity) * 100).rounded()))%")
                            .font(.system(size: 11.5, weight: .semibold).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .frame(width: 34, alignment: .trailing)
                    }
                }

                hairlineDivider

                // Vertical Offset
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Text("Bottom Offset")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Spacer()
                        Text("\(Int(appearance.verticalMargin.rounded()))pt")
                            .font(.system(size: 12, weight: .bold).monospacedDigit())
                            .foregroundStyle(LumenfinTheme.accent)

                        if abs(appearance.verticalMargin - 28.0) > 1.0 {
                            Button("Reset") {
                                updateAppearance { $0.verticalMargin = 28.0 }
                            }
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgSecondary)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(LumenfinTheme.surface)
                            )
                            .buttonStyle(.plain)
                        }
                    }

                    Slider(
                        value: Binding(
                            get: { store.subtitleAppearance.verticalMargin },
                            set: { newValue in
                                updateAppearance { $0.verticalMargin = newValue.rounded() }
                            }
                        ),
                        in: SubtitleAppearance.verticalMarginRange,
                        step: 2.0
                    )
                    .tint(LumenfinTheme.accent)
                }

                hairlineDivider

                // ASS / Styled Subtitles
                Toggle(
                    isOn: Binding(
                        get: { store.assStyling },
                        set: { newValue in
                            store.assStyling = newValue
                            onAssStylingChanged?(newValue)
                        }
                    )
                ) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("ASS / Styled Subtitles")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(LumenfinTheme.fgPrimary)
                        Text("Keep custom colors & styles on ASS tracks")
                            .font(.system(size: 11))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .tint(LumenfinTheme.accent)
            }
        }
    }

    private func selectBackgroundColor(_ bg: SubtitleBackgroundColor) {
        switch bg {
        case .none:
            store.subtitleBackgroundColor = .none
            updateAppearance { $0.backgroundOpacity = 0.0 }
        case .translucentBlack:
            store.subtitleBackgroundColor = .translucentBlack
            if appearance.backgroundOpacity < 0.05 {
                updateAppearance { $0.backgroundOpacity = 0.55 }
            }
        case .charcoal:
            store.subtitleBackgroundColor = .charcoal
            if appearance.backgroundOpacity < 0.05 {
                updateAppearance { $0.backgroundOpacity = 0.65 }
            }
        case .solidBlack:
            store.subtitleBackgroundColor = .solidBlack
            updateAppearance { $0.backgroundOpacity = 0.85 }
        }
    }

    private func outlineColorDot(_ option: SubtitleOutlineColor, label: String) -> some View {
        let selected = store.subtitleOutlineColor == option
        return Button {
            store.subtitleOutlineColor = option
            if appearance.outlineThickness == .none {
                updateAppearance { $0.outlineThickness = .medium }
            }
        } label: {
            HStack(spacing: 4) {
                Circle()
                    .fill(Color(hex: option.hexRGBA >> 8))
                    .frame(width: 12, height: 12)
                    .overlay(
                        Circle()
                            .strokeBorder(Color.white.opacity(0.35), lineWidth: 1)
                    )
                Text(label)
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundStyle(selected ? LumenfinTheme.fgPrimary : LumenfinTheme.fgTertiary)
            }
            .padding(.horizontal, 7)
            .padding(.vertical, 3.5)
            .background(
                Capsule(style: .continuous)
                    .fill(selected ? LumenfinTheme.surfaceStrong : LumenfinTheme.surface)
                    .overlay(
                        Capsule(style: .continuous)
                            .strokeBorder(selected ? LumenfinTheme.accentBorder : Color.clear, lineWidth: 1)
                    )
            )
        }
        .buttonStyle(.plain)
    }

    private func compactStepButton(
        systemImage: String,
        disabled: Bool,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: systemImage)
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(disabled ? LumenfinTheme.fgMuted : LumenfinTheme.fgPrimary)
                .frame(width: 26, height: 26)
                .background(
                    Circle()
                        .fill(LumenfinTheme.surface)
                        .overlay(
                            Circle()
                                .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                        )
                )
        }
        .buttonStyle(.plain)
        .disabled(disabled)
    }

    private func groupedSection<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: compact ? 10 : 12) {
            content()
        }
        .padding(compact ? 11 : 13)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Color.white.opacity(0.055))
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                )
        )
    }

    private var hairlineDivider: some View {
        Divider()
            .overlay(LumenfinTheme.borderSubtle)
    }

    private func updateAppearance(_ mutate: (inout SubtitleAppearance) -> Void) {
        var updated = store.subtitleAppearance
        mutate(&updated)
        store.subtitleAppearance = updated
    }
}
