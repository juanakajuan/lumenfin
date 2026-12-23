import Foundation
import Observation

public enum CatalogPagination: Sendable {
    public static let fullPageHeuristicCount = 20

    public static func deduplicated(_ metas: [MediaMeta]) -> [MediaMeta] {
        var seen = Set<String>()
        var result: [MediaMeta] = []
        result.reserveCapacity(metas.count)
        for meta in metas where seen.insert(meta.id).inserted {
            result.append(meta)
        }
        return result
    }

    public static func appendUnique(
        _ page: [MediaMeta],
        to existing: [MediaMeta]
    ) -> (items: [MediaMeta], addedCount: Int) {
        var seen = Set(existing.map(\.id))
        var merged = existing
        var addedCount = 0
        for meta in page where seen.insert(meta.id).inserted {
            merged.append(meta)
            addedCount += 1
        }
        return (merged, addedCount)
    }

    public static func shouldOfferNextPage(
        catalog: AddonCatalog,
        rawPageCount: Int,
        addedCount: Int
    ) -> Bool {
        guard rawPageCount > 0, addedCount > 0 else { return false }
        return catalog.paginate || rawPageCount >= fullPageHeuristicCount
    }
}

@MainActor
@Observable
public final class PaginatedCatalogLoader<QueryKey: Hashable & Sendable> {
    public private(set) var items: [MediaMeta]
    public private(set) var skip: Int
    public private(set) var canLoadMore: Bool
    public private(set) var isLoadingInitial: Bool
    public private(set) var isLoadingMore: Bool = false
    public private(set) var errorMessage: String?
    public private(set) var loadMoreError: String?

    @ObservationIgnored private var requestGeneration: Int = 0
    @ObservationIgnored private var loadMoreTask: Task<Void, Never>?
    @ObservationIgnored private var loadState: CatalogQueryLoadState<QueryKey>

    public init(
        seededKey: QueryKey? = nil,
        seededCatalog: AddonCatalog? = nil,
        initialItems: [MediaMeta] = []
    ) {
        let seeded = CatalogPagination.deduplicated(initialItems)
        let hasSeed = seededKey != nil && seededCatalog != nil && !seeded.isEmpty
        self.loadState = CatalogQueryLoadState(seededKey: hasSeed ? seededKey : nil)
        self.items = hasSeed ? seeded : []
        self.skip = hasSeed ? initialItems.count : 0
        if let seededCatalog, hasSeed {
            self.canLoadMore = CatalogPagination.shouldOfferNextPage(
                catalog: seededCatalog,
                rawPageCount: initialItems.count,
                addedCount: seeded.count
            )
        } else {
            self.canLoadMore = false
        }
        self.isLoadingInitial = !hasSeed && seededCatalog != nil
    }

    public func action(for queryKey: QueryKey) -> CatalogQueryLoadAction {
        loadState.action(for: queryKey)
    }

    public func reset() {
        loadMoreTask?.cancel()
        loadMoreTask = nil
        requestGeneration += 1
        loadState.reset()
        items = []
        skip = 0
        canLoadMore = false
        errorMessage = nil
        loadMoreError = nil
        isLoadingInitial = false
        isLoadingMore = false
    }

    public func cancelPendingLoadMore() {
        loadMoreTask?.cancel()
        loadMoreTask = nil
        isLoadingMore = false
    }

    public func loadInitialPage(
        catalog: AddonCatalog,
        queryKey: QueryKey,
        showSkeleton: Bool,
        fetchPage: @escaping @MainActor (Int) async throws -> [MediaMeta]
    ) async {
        loadMoreTask?.cancel()
        loadMoreTask = nil
        requestGeneration += 1
        let generation = requestGeneration

        loadState.beginLoad(for: queryKey, clearsExistingItems: showSkeleton)
        if showSkeleton {
            items = []
        }
        isLoadingInitial = true
        isLoadingMore = false
        errorMessage = nil
        loadMoreError = nil

        do {
            let page = try await fetchPage(0)
            guard !Task.isCancelled, generation == requestGeneration else { return }

            let unique = CatalogPagination.deduplicated(page)
            items = unique
            skip = page.count
            canLoadMore = CatalogPagination.shouldOfferNextPage(
                catalog: catalog,
                rawPageCount: page.count,
                addedCount: unique.count
            )
            loadState.markLoaded(queryKey)
        } catch is CancellationError {
            if generation == requestGeneration {
                isLoadingInitial = false
            }
            return
        } catch {
            guard generation == requestGeneration else { return }
            errorMessage = error.localizedDescription
            canLoadMore = false
        }

        if generation == requestGeneration {
            isLoadingInitial = false
        }
    }

    public func triggerPaginationIfNeeded(
        for meta: MediaMeta,
        catalog: AddonCatalog,
        fetchPage: @escaping @MainActor (Int) async throws -> [MediaMeta]
    ) {
        guard canLoadMore, !isLoadingInitial, !isLoadingMore, loadMoreError == nil else { return }
        if items.suffix(6).contains(where: { $0.id == meta.id }) {
            startLoadMore(catalog: catalog, fetchPage: fetchPage)
        }
    }

    public func startLoadMore(
        catalog: AddonCatalog,
        fetchPage: @escaping @MainActor (Int) async throws -> [MediaMeta]
    ) {
        guard canLoadMore, !isLoadingInitial, !isLoadingMore else { return }
        let nextSkip = skip
        let generation = requestGeneration

        isLoadingMore = true
        loadMoreError = nil

        loadMoreTask?.cancel()
        loadMoreTask = Task { [weak self] in
            guard let self else { return }
            await self.performLoadMore(
                catalog: catalog,
                nextSkip: nextSkip,
                generation: generation,
                fetchPage: fetchPage
            )
        }
    }

    public func loadNextPage(
        catalog: AddonCatalog,
        fetchPage: @escaping @MainActor (Int) async throws -> [MediaMeta]
    ) async {
        guard canLoadMore, !isLoadingInitial, !isLoadingMore else { return }
        let nextSkip = skip
        let generation = requestGeneration

        isLoadingMore = true
        loadMoreError = nil
        loadMoreTask?.cancel()
        loadMoreTask = nil

        await performLoadMore(
            catalog: catalog,
            nextSkip: nextSkip,
            generation: generation,
            fetchPage: fetchPage
        )
    }

    private func performLoadMore(
        catalog: AddonCatalog,
        nextSkip: Int,
        generation: Int,
        fetchPage: @escaping @MainActor (Int) async throws -> [MediaMeta]
    ) async {
        do {
            let page = try await fetchPage(nextSkip)
            guard !Task.isCancelled, generation == requestGeneration else { return }

            let merged = CatalogPagination.appendUnique(page, to: items)
            items = merged.items
            skip = nextSkip + page.count
            canLoadMore = CatalogPagination.shouldOfferNextPage(
                catalog: catalog,
                rawPageCount: page.count,
                addedCount: merged.addedCount
            )
        } catch is CancellationError {
            if generation == requestGeneration {
                isLoadingMore = false
            }
            return
        } catch {
            guard generation == requestGeneration else { return }
            loadMoreError = error.localizedDescription
        }

        if generation == requestGeneration {
            isLoadingMore = false
        }
    }
}
