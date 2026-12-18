import XCTest

final class PlayerTests: XCTestCase {
    private func fixtureURL() throws -> String {
        #if targetEnvironment(simulator)
        guard let value = ProcessInfo.processInfo.environment["LUMENFIN_FIXTURE_PORT"],
              let port = UInt16(value), port > 0 else {
            throw XCTSkip("Set LUMENFIN_FIXTURE_PORT to the verify-ios server port.")
        }
        return "http://127.0.0.1:\(port)/clip.mkv?test=\(UUID().uuidString)"
        #else
        throw XCTSkip("This test requires the simulator.")
        #endif
    }

    @MainActor
    func testKSPlayerPlaysAfterRelaunch() throws {
        let url = try fixtureURL()
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        app.buttons["Settings"].tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Preferred Player,'")).firstMatch.tap()
        let player = app.buttons["KSPlayer"]
        XCTAssertTrue(player.waitForExistence(timeout: 3))
        player.tap()

        app.launchArguments = ["--verify-play-url", url, "--verify-play-title", "Playback Test"]
        app.launch()
        let timeline = app.sliders["Playback timeline"]
        let playing = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "value ENDSWITH ' of 00:12' AND NOT (value BEGINSWITH '00:00')"),
            object: timeline
        )
        XCTAssertEqual(XCTWaiter.wait(for: [playing], timeout: 10), .completed)
        app.buttons["Pause"].tap()
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 3))
        app.buttons["Close Player"].tap()
        XCTAssertTrue(app.buttons["Settings"].waitForExistence(timeout: 5))
    }

    @MainActor
    private func waitForTimestamp(_ time: String, on timeline: XCUIElement) -> Bool {
        let seek = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "value == %@", "\(time) of 00:12"),
            object: timeline
        )
        return XCTWaiter.wait(for: [seek], timeout: 3) == .completed
    }

    @MainActor
    func testPlaybackControls() throws {
        let url = try fixtureURL()
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["--verify-play-url", url, "--verify-play-title", "Playback Test"]
        app.launch()
        let pause = app.buttons["Pause"]
        XCTAssertTrue(pause.waitForExistence(timeout: 10))
        pause.tap()
        let play = app.buttons["Play"]
        XCTAssertTrue(play.waitForExistence(timeout: 3))
        let screenshot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        screenshot.lifetime = .keepAlways
        add(screenshot)
        app.buttons["Audio"].tap()
        XCTAssertTrue(app.navigationBars["Audio & Subtitles"].waitForExistence(timeout: 4))
        app.buttons["Close"].tap()
        XCTAssertTrue(play.waitForExistence(timeout: 4))
        app.buttons["Time Remaining"].tap()
        XCTAssertTrue(app.buttons["Total Duration"].exists)
        app.buttons["Playback Speed"].tap()
        let fast = app.buttons["2.0x"]
        XCTAssertTrue(fast.waitForExistence(timeout: 3))
        fast.tap()
        XCTAssertEqual(app.buttons["Playback Speed"].value as? String, "2.0x")
        app.buttons["Playback Speed"].tap()
        let normal = app.buttons["1.0x"]
        XCTAssertTrue(normal.waitForExistence(timeout: 3))
        normal.tap()
        XCTAssertEqual(app.buttons["Playback Speed"].value as? String, "1.0x")
        let timeline = app.sliders["Playback timeline"]
        XCTAssertTrue(timeline.waitForExistence(timeout: 3))
        timeline.adjust(toNormalizedSliderPosition: 0.53)
        XCTAssertTrue(play.exists)
        XCTAssertTrue(waitForTimestamp("00:06", on: timeline))
        timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.5)).tap()
        XCTAssertTrue(waitForTimestamp("00:08", on: timeline))
        play.tap()
        XCTAssertTrue(pause.waitForExistence(timeout: 2))
        app.buttons["Close Player"].tap()
        XCTAssertTrue(timeline.waitForNonExistence(timeout: 3))
    }

    @MainActor
    func testNativeTabs() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.searchFields.firstMatch.waitForExistence(timeout: 5))
        for title in ["Discover", "Library", "Calendar", "Settings"] {
            let tab = app.tabBars.buttons[title].firstMatch
            XCTAssertTrue(tab.waitForExistence(timeout: 5))
            tab.tap()
            XCTAssertTrue(app.navigationBars[title].waitForExistence(timeout: 4), title)
        }
        let boardTab = app.tabBars.buttons["Board"].firstMatch
        XCTAssertTrue(boardTab.waitForExistence(timeout: 5))
        boardTab.tap()
        XCTAssertTrue(app.searchFields.firstMatch.waitForExistence(timeout: 4))
    }
}
