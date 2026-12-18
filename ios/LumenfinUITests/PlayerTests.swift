import XCTest

final class PlayerTests: XCTestCase {
    @MainActor
    func testPlaybackControls() throws {
        #if targetEnvironment(simulator)
        guard let value = ProcessInfo.processInfo.environment["LUMENFIN_FIXTURE_PORT"],
              let port = UInt16(value), port > 0 else {
            throw XCTSkip("Set LUMENFIN_FIXTURE_PORT to the verify-ios server port.")
        }
        continueAfterFailure = false
        let app = XCUIApplication()
        let url = "http://127.0.0.1:\(port)/clip.mkv?test=\(UUID().uuidString)"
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
        let timeline = app.descendants(matching: .any)["Playback timeline"].firstMatch
        XCTAssertTrue(timeline.waitForExistence(timeout: 3))
        let start = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5))
        let middle = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.51, dy: 0.5))
        start.press(forDuration: 0.2, thenDragTo: middle)
        XCTAssertTrue(play.exists)
        XCTAssertTrue((timeline.value as? String)?.contains("00:06 of") == true, "\(timeline)")
        play.tap()
        XCTAssertTrue(pause.waitForExistence(timeout: 2))
        app.buttons["Close Player"].tap()
        XCTAssertTrue(timeline.waitForNonExistence(timeout: 3))
        #else
        throw XCTSkip("This test requires the simulator.")
        #endif
    }

    @MainActor
    func testSettingsAndPlayerOmitAudioLeveler() throws {
        #if targetEnvironment(simulator)
        guard let value = ProcessInfo.processInfo.environment["LUMENFIN_FIXTURE_PORT"],
              let port = UInt16(value), port > 0 else {
            throw XCTSkip("Set LUMENFIN_FIXTURE_PORT to the verify-ios server port.")
        }
        continueAfterFailure = false

        let settingsApp = XCUIApplication()
        settingsApp.launch()
        let settingsTab = settingsApp.buttons["Settings"]
        XCTAssertTrue(settingsTab.waitForExistence(timeout: 10))
        settingsTab.tap()
        XCTAssertTrue(settingsApp.navigationBars["Settings"].waitForExistence(timeout: 10))

        let newProfileButton = settingsApp.buttons["New"]
        XCTAssertTrue(newProfileButton.waitForExistence(timeout: 3))
        newProfileButton.tap()
        let cancelButton = settingsApp.buttons["Cancel"]
        XCTAssertTrue(cancelButton.waitForExistence(timeout: 3))
        cancelButton.tap()
        XCTAssertTrue(cancelButton.waitForNonExistence(timeout: 3))

        let audioChannelsLabel = settingsApp.staticTexts["Audio Channels"]
        for _ in 0..<6 where !audioChannelsLabel.exists {
            settingsApp.swipeUp()
        }
        XCTAssertTrue(audioChannelsLabel.waitForExistence(timeout: 3))
        XCTAssertFalse(settingsApp.staticTexts["Audio Leveler"].exists)

        let playerApp = XCUIApplication()
        let url = "http://127.0.0.1:\(port)/clip.mkv?test=\(UUID().uuidString)"
        playerApp.launchArguments = ["--verify-play-url", url, "--verify-play-title", "Audio Compression Removed"]
        playerApp.launch()

        let pause = playerApp.buttons["Pause"]
        XCTAssertTrue(pause.waitForExistence(timeout: 10))
        pause.tap()
        XCTAssertTrue(playerApp.buttons["Play"].waitForExistence(timeout: 3))

        playerApp.buttons["Playback Settings"].tap()
        XCTAssertTrue(playerApp.staticTexts["Playback Settings"].waitForExistence(timeout: 3))
        XCTAssertFalse(playerApp.staticTexts["AUDIO LEVELER · NIGHT MODE"].exists)
        playerApp.buttons["Close"].tap()

        let subtitlesButton = playerApp.buttons["Subtitles"]
        XCTAssertTrue(subtitlesButton.waitForExistence(timeout: 3))
        subtitlesButton.tap()

        let audioTab = playerApp.buttons["Audio"]
        XCTAssertTrue(audioTab.waitForExistence(timeout: 3))
        audioTab.tap()

        XCTAssertTrue(playerApp.staticTexts["AUDIO CHANNELS"].waitForExistence(timeout: 3))
        XCTAssertFalse(playerApp.staticTexts["AUDIO LEVELER · NIGHT MODE"].exists)
        #else
        throw XCTSkip("This test requires the simulator.")
        #endif
    }
}
