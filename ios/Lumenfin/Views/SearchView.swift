import SwiftUI

public struct SearchView: View {
    @Environment(AppStore.self) private var store
    @FocusState private var isSearchFocused: Bool

    private static let kindFilters: [(id: String, label: String)] = [
        ("all", "All"),
        ("movie", "Movies"),
        ("series", "Series")
    ]

    private static let quickSuggestions: [String] = [
        "Supernatural",
        "Dune",
        "Breaking Bad",
        "Severance",
        "Interstellar",
        "The Bear"
    ]

    private let gridColumns: [GridItem] = [
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12),
        GridItem(.flexible(), spacing: 12)
    ]

    public init() {}

    private var trimmedQuery: String {
        store.searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    public var body: some View {
        @Bindable var bindableStore = store

        NavigationStack {
            ZStack {
                LumenfinTheme.pageBackground
                    .ignoresSafeArea()

                VStack(spacing: 0) {
                    searchHeader(query: $bindableStore.searchQuery)

                    ScrollView(.vertical, showsIndicators: false) {
                        VStack(alignment: .leading, spacing: 18) {
                            if let error = store.searchError {
                                searchErrorBanner(error)
                            }

                            if trimmedQuery.isEmpty {
                                emptyPromptState
                            } else if store.isSearching && store.searchResults.isEmpty {
                                searchingIndicator
                            } else if store.searchResults.isEmpty && store.searchError == nil {
                                noResultsState
                            } else {
                                resultsGridSection
                            }
                        }
                        .padding(.horizontal, 16)
                        .padding(.top, 14)
                        .padding(.bottom, 100)
                    }
                    .scrollDismissesKeyboard(.interactively)
                }
            }
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: MediaMeta.self) { meta in
                DetailView(meta: meta)
            }
            .task(id: store.searchQuery) {
                let query = store.searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
                if query.isEmpty {
                    await store.performSearch()
                    return
                }
                do {
                    try await Task.sleep(for: .milliseconds(350))
                } catch {
                    return
                }
                await store.performSearch()
            }
        }
    }

    private func searchHeader(query: Binding<String>) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Search")
                .font(.system(size: 28, weight: .bold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(isSearchFocused ? LumenfinTheme.accent : LumenfinTheme.fgTertiary)

                TextField(
                    "",
                    text: query,
                    prompt: Text("Movies, series, titles...")
                        .foregroundStyle(LumenfinTheme.fgTertiary)
                )
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(LumenfinTheme.fgPrimary)
                .tint(LumenfinTheme.accent)
                .focused($isSearchFocused)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.search)
                .onSubmit {
                    Task {
                        await store.performSearch()
                    }
                }

                if !store.searchQuery.isEmpty {
                    Button {
                        store.searchQuery = ""
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.system(size: 16))
                            .foregroundStyle(LumenfinTheme.fgTertiary)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Clear search")
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(LumenfinTheme.glassPanelGradient)
                    .overlay(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(
                                isSearchFocused ? LumenfinTheme.borderGlass : LumenfinTheme.borderSubtle,
                                lineWidth: 1
                            )
                    )
            )

            HStack(spacing: 8) {
                ForEach(Self.kindFilters, id: \.id) { filter in
                    let isSelected = store.searchKindFilter == filter.id
                    Button {
                        guard store.searchKindFilter != filter.id else { return }
                        store.searchKindFilter = filter.id
                        if !trimmedQuery.isEmpty {
                            Task {
                                await store.performSearch()
                            }
                        }
                    } label: {
                        Text(filter.label)
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(isSelected ? Color.white : LumenfinTheme.fgSecondary)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 7)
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

                Spacer(minLength: 0)
            }
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 10)
    }

    private var resultsGridSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                Text("\(store.searchResults.count) \(store.searchResults.count == 1 ? "result" : "results")")
                    .font(.system(size: 12.5, weight: .semibold).monospacedDigit())
                    .foregroundStyle(LumenfinTheme.fgTertiary)

                if store.isSearching {
                    ProgressView()
                        .controlSize(.mini)
                        .tint(LumenfinTheme.accent)
                }

                Spacer(minLength: 0)
            }

            LazyVGrid(columns: gridColumns, alignment: .leading, spacing: 18) {
                ForEach(store.searchResults) { meta in
                    NavigationLink(value: meta) {
                        PosterCard(meta: meta)
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }

    private var searchingIndicator: some View {
        VStack(spacing: 14) {
            ProgressView()
                .controlSize(.regular)
                .tint(LumenfinTheme.accent)

            Text("Searching catalogs...")
                .font(.system(size: 13.5, weight: .medium))
                .foregroundStyle(LumenfinTheme.fgSecondary)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 64)
    }

    private var emptyPromptState: some View {
        VStack(spacing: 18) {
            VStack(spacing: 10) {
                ZStack {
                    Circle()
                        .fill(LumenfinTheme.accentSoft)
                        .frame(width: 56, height: 56)
                        .overlay(
                            Circle()
                                .strokeBorder(LumenfinTheme.accentBorder, lineWidth: 1)
                        )

                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 22, weight: .semibold))
                        .foregroundStyle(LumenfinTheme.accent)
                }

                Text("Find Something to Watch")
                    .font(.system(size: 18, weight: .bold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)

                Text("Search movies & series like Supernatural, Dune, Breaking Bad")
                    .font(.system(size: 13.5))
                    .foregroundStyle(LumenfinTheme.fgSecondary)
                    .multilineTextAlignment(.center)
            }

            VStack(alignment: .leading, spacing: 10) {
                Text("POPULAR SEARCHES")
                    .font(.system(size: 11, weight: .bold))
                    .tracking(0.8)
                    .foregroundStyle(LumenfinTheme.fgTertiary)
                    .frame(maxWidth: .infinity, alignment: .center)

                LazyVGrid(
                    columns: [GridItem(.adaptive(minimum: 104), spacing: 8)],
                    spacing: 8
                ) {
                    ForEach(Self.quickSuggestions, id: \.self) { suggestion in
                        Button {
                            store.searchQuery = suggestion
                            isSearchFocused = false
                        } label: {
                            HStack(spacing: 5) {
                                Image(systemName: "sparkle.magnifyingglass")
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(LumenfinTheme.accent)

                                Text(suggestion)
                                    .font(.system(size: 12.5, weight: .medium))
                                    .foregroundStyle(LumenfinTheme.fgPrimary)
                                    .lineLimit(1)
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 9)
                            .background(
                                Capsule(style: .continuous)
                                    .fill(LumenfinTheme.surface)
                                    .overlay(
                                        Capsule(style: .continuous)
                                            .strokeBorder(LumenfinTheme.borderSubtle, lineWidth: 1)
                                    )
                            )
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 18)
        .padding(.vertical, 28)
        .lumenfinGlassCard(cornerRadius: 18)
        .padding(.top, 12)
    }

    private var noResultsState: some View {
        VStack(spacing: 10) {
            Image(systemName: "film.stack")
                .font(.system(size: 28, weight: .light))
                .foregroundStyle(LumenfinTheme.fgTertiary)

            Text("No Results Found")
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(LumenfinTheme.fgPrimary)

            Text("No matches for \"\(trimmedQuery)\". Try another title or switch the filter.")
                .font(.system(size: 13.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 40)
        .lumenfinGlassCard(cornerRadius: 18)
        .padding(.top, 12)
    }

    private func searchErrorBanner(_ message: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(LumenfinTheme.warning)

            Text(message)
                .font(.system(size: 12.5))
                .foregroundStyle(LumenfinTheme.fgSecondary)
                .lineLimit(2)

            Spacer(minLength: 8)

            Button {
                Task {
                    await store.performSearch()
                }
            } label: {
                Text("Retry")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(LumenfinTheme.fgPrimary)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(
                        Capsule(style: .continuous)
                            .fill(LumenfinTheme.surfaceHover)
                            .overlay(
                                Capsule(style: .continuous)
                                    .strokeBorder(LumenfinTheme.borderMedium, lineWidth: 1)
                            )
                    )
            }
            .buttonStyle(.plain)
        }
        .padding(14)
        .lumenfinGlassCard(cornerRadius: 14)
    }
}
