import Foundation
import XCTest

final class CatalogQueryLoadStateTests: XCTestCase {
    private struct TestQueryKey: Equatable, Sendable {
        let catalogId: String
        let genre: String?
        let reloadToken: Int
    }

    func testInitialLoadThenBackNavigationSkipsReload() {
        let popular = TestQueryKey(catalogId: "cinemeta::movie::top", genre: nil, reloadToken: 0)
        var state = CatalogQueryLoadState<TestQueryKey>()

        XCTAssertEqual(state.action(for: popular), .load(resetScrollToTop: false))

        state.beginLoad(for: popular, clearsExistingItems: true)
        state.markLoaded(popular)

        XCTAssertEqual(state.loadedKey, popular)
        XCTAssertEqual(state.action(for: popular), .skipAlreadyLoaded)
        XCTAssertEqual(state.action(for: popular), .skipAlreadyLoaded)
    }

    func testSeededCatalogSkipsInitialAndRepeatedAppearancesUntilFilterChanges() {
        let seededAll = TestQueryKey(catalogId: "cinemeta::series::featured", genre: nil, reloadToken: 0)
        let actionGenre = TestQueryKey(catalogId: "cinemeta::series::featured", genre: "Action", reloadToken: 0)
        var state = CatalogQueryLoadState<TestQueryKey>(seededKey: seededAll)

        XCTAssertEqual(state.action(for: seededAll), .skipAlreadyLoaded)
        XCTAssertEqual(state.action(for: seededAll), .skipAlreadyLoaded)

        XCTAssertEqual(state.action(for: actionGenre), .load(resetScrollToTop: true))
        state.beginLoad(for: actionGenre, clearsExistingItems: true)
        state.markLoaded(actionGenre)

        XCTAssertEqual(state.action(for: actionGenre), .skipAlreadyLoaded)
        XCTAssertEqual(state.action(for: seededAll), .load(resetScrollToTop: true))
    }

    func testFilterOrReloadTokenChangeTriggersLoadWithScrollReset() {
        let moviePopular = TestQueryKey(catalogId: "cinemeta::movie::top", genre: nil, reloadToken: 0)
        let movieAction = TestQueryKey(catalogId: "cinemeta::movie::top", genre: "Action", reloadToken: 0)
        let seriesPopular = TestQueryKey(catalogId: "cinemeta::series::top", genre: nil, reloadToken: 0)
        let retrySeries = TestQueryKey(catalogId: "cinemeta::series::top", genre: nil, reloadToken: 1)

        var state = CatalogQueryLoadState<TestQueryKey>()
        state.beginLoad(for: moviePopular, clearsExistingItems: true)
        state.markLoaded(moviePopular)

        XCTAssertEqual(state.action(for: movieAction), .load(resetScrollToTop: true))
        state.beginLoad(for: movieAction, clearsExistingItems: true)
        state.markLoaded(movieAction)

        XCTAssertEqual(state.action(for: seriesPopular), .load(resetScrollToTop: true))
        state.beginLoad(for: seriesPopular, clearsExistingItems: true)
        state.markLoaded(seriesPopular)

        XCTAssertEqual(state.action(for: retrySeries), .load(resetScrollToTop: true))
    }

    func testCancelledInitialLoadRetriesOnNextAppearance() {
        let popular = TestQueryKey(catalogId: "cinemeta::movie::top", genre: nil, reloadToken: 0)
        var state = CatalogQueryLoadState<TestQueryKey>()

        XCTAssertEqual(state.action(for: popular), .load(resetScrollToTop: false))
        state.beginLoad(for: popular, clearsExistingItems: true)

        XCTAssertNil(state.loadedKey)
        XCTAssertEqual(state.action(for: popular), .load(resetScrollToTop: false))
    }

    func testRapidSwitchBackDuringInFlightClearReloadsOriginalQuery() {
        let allGenres = TestQueryKey(catalogId: "cinemeta::movie::top", genre: nil, reloadToken: 0)
        let sciFi = TestQueryKey(catalogId: "cinemeta::movie::top", genre: "Sci-Fi", reloadToken: 0)

        var state = CatalogQueryLoadState<TestQueryKey>()
        state.beginLoad(for: allGenres, clearsExistingItems: true)
        state.markLoaded(allGenres)

        XCTAssertEqual(state.action(for: sciFi), .load(resetScrollToTop: true))
        state.beginLoad(for: sciFi, clearsExistingItems: true)

        XCTAssertNil(state.loadedKey)
        XCTAssertEqual(state.action(for: allGenres), .load(resetScrollToTop: true))
    }

    func testPullToRefreshPreservesLoadedStateIfCancelled() {
        let popular = TestQueryKey(catalogId: "cinemeta::movie::top", genre: nil, reloadToken: 0)
        var state = CatalogQueryLoadState<TestQueryKey>()
        state.beginLoad(for: popular, clearsExistingItems: true)
        state.markLoaded(popular)

        state.beginLoad(for: popular, clearsExistingItems: false)
        XCTAssertEqual(state.loadedKey, popular)
        XCTAssertEqual(state.action(for: popular), .skipAlreadyLoaded)

        state.markLoaded(popular)
        XCTAssertEqual(state.action(for: popular), .skipAlreadyLoaded)
    }

    func testResetClearsLoadedStateForSubsequentLoad() {
        let popular = TestQueryKey(catalogId: "cinemeta::movie::top", genre: nil, reloadToken: 0)
        var state = CatalogQueryLoadState<TestQueryKey>(seededKey: popular)
        XCTAssertEqual(state.action(for: popular), .skipAlreadyLoaded)

        state.reset()
        XCTAssertNil(state.loadedKey)
        XCTAssertEqual(state.action(for: popular), .load(resetScrollToTop: false))
    }
}
