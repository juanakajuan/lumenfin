import SwiftUI

struct RatingSheet: View {
    @Environment(AppStore.self) private var store
    @Environment(\.dismiss) private var dismiss

    @Environment(\.dynamicTypeSize) private var textSize

    let meta: MediaMeta
    var finished = false

    var body: some View {
        let current = store.rating(for: meta)
        VStack(spacing: 14) {
            Text(L10n.tr(finished ? .ratingPrompt : .rateTitle))
                .font(.subheadline.weight(.medium))
                .foregroundStyle(LumenfinTheme.fgSecondary)
            Text(meta.name)
                .font(.title3.bold())
                .multilineTextAlignment(.center)
                .lineLimit(2)
            HStack(spacing: 8) {
                ForEach(StarRating.allCases, id: \.self) { rating in
                    Button {
                        store.setRating(rating, for: meta)
                        dismiss()
                    } label: {
                        Image(systemName: rating.rawValue <= (current?.rawValue ?? 0) ? "star.fill" : "star")
                            .font(.system(size: 32, weight: .medium))
                            .foregroundStyle(LumenfinTheme.isLight ? LumenfinTheme.action : LumenfinTheme.imdbGold)
                            .frame(width: 44, height: 48)
                            .contentShape(Rectangle())
                    }
                    .accessibilityLabel("\(rating.rawValue)/5")
                    .accessibilityAddTraits(current == rating ? .isSelected : [])
                }
            }
            AdaptiveControlRow(spacing: 16) {
                Button(L10n.tr(.downloadsCancel), role: .cancel) { dismiss() }
                if current != nil {
                    Button(L10n.tr(.removeRating), role: .destructive) {
                        store.setRating(nil, for: meta)
                        dismiss()
                    }
                }
            }
            .frame(minHeight: 44)
        }
        .padding()
        .presentationDetents(textSize >= .xxLarge ? [.large] : [.height(270), .large])
        .presentationDragIndicator(.visible)
        .presentationBackground(LumenfinTheme.surface)
    }
}
