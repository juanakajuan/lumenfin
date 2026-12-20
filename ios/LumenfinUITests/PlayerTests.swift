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

    @MainActor
    func testStreamPickerToLandscapeTransition() throws {
        #if targetEnvironment(simulator)
        guard let portValue = ProcessInfo.processInfo.environment["LUMENFIN_FIXTURE_PORT"],
              let port = UInt16(portValue), port > 0 else {
            throw XCTSkip("Set LUMENFIN_FIXTURE_PORT to the verify-ios server port.")
        }
        #else
        throw XCTSkip("This test requires the simulator.")
        #endif

        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = [
            "--verify-addon", "http://127.0.0.1:\(port)/stremio/fixture/manifest.json",
            "--verify-tab", "home"
        ]
        app.launch()

        let searchField = app.searchFields.firstMatch
        XCTAssertTrue(searchField.waitForExistence(timeout: 6))
        searchField.tap()
        searchField.typeText("Fixture")

        let fixtureRow = app.staticTexts["Fixture MKV Test"].firstMatch
        XCTAssertTrue(fixtureRow.waitForExistence(timeout: 6))
        fixtureRow.tap()

        let chooseStream = app.buttons["Choose Stream"].firstMatch
        let findStreams = app.buttons["Find Streams"].firstMatch
        if chooseStream.waitForExistence(timeout: 2) {
            chooseStream.tap()
        } else {
            XCTAssertTrue(findStreams.waitForExistence(timeout: 5))
            findStreams.tap()
        }

        // Tap the stream row directly (including badge area) to verify no ScrollView swallows taps.
        let streamRow = app.buttons.matching(NSPredicate(format: "label CONTAINS '1080p'")).firstMatch
        XCTAssertTrue(streamRow.waitForExistence(timeout: 5))
        streamRow.tap()

        let closePlayer = app.buttons["Close Player"].firstMatch
        XCTAssertTrue(closePlayer.waitForExistence(timeout: 10))

        // Verify the player settled in landscape geometry (width > height).
        let windowFrame = app.windows.firstMatch.frame
        XCTAssertGreaterThan(windowFrame.width, windowFrame.height, "Player should be in landscape orientation")

        closePlayer.tap()
        XCTAssertTrue(app.buttons["Choose Stream"].waitForExistence(timeout: 6) || app.buttons["Find Streams"].waitForExistence(timeout: 6))
        let portraitFrame = app.windows.firstMatch.frame
        XCTAssertGreaterThan(portraitFrame.height, portraitFrame.width, "Detail view should return to portrait orientation")
    }

    @MainActor
    private func saveDebugScreenshot(_ name: String) {
        let shot = XCUIScreen.main.screenshot()
        let attachment = XCTAttachment(screenshot: shot)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
        if let dir = ProcessInfo.processInfo.environment["LUMENFIN_PIP_SCREENSHOT_DIR"], !dir.isEmpty {
            let url = URL(fileURLWithPath: dir).appendingPathComponent("\(name).png")
            try? shot.pngRepresentation.write(to: url)
        }
    }

    @MainActor
    private func requirePictureInPictureSimulatorSupport() throws {
        #if targetEnvironment(simulator)
        if UIDevice.current.userInterfaceIdiom == .phone {
            throw XCTSkip("iPhone Simulator reports AVPictureInPictureController.isPictureInPictureSupported() == false; run on iPad Simulator or physical iPhone.")
        }
        #endif
    }

    @MainActor
    func testPictureInPictureAutoEnterAndAutoReturnRepeatedly() throws {
        try requirePictureInPictureSimulatorSupport()
        let url = try fixtureURL()
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["--verify-play-url", url, "--verify-play-title", "PiP Verification"]
        app.launch()

        let pipButton = app.buttons["Picture in Picture"].firstMatch
        XCTAssertTrue(pipButton.waitForExistence(timeout: 12), "PiP button should become available once playback starts")
        let pauseButton = app.buttons["Pause"].firstMatch
        XCTAssertTrue(pauseButton.waitForExistence(timeout: 6), "Playback should be actively playing")
        saveDebugScreenshot("01-fullscreen-playing")

        // Cycle 1: Switch to another app -> automatic PiP starts over that app.
        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        settings.activate()
        XCTAssertTrue(settings.wait(for: .runningForeground, timeout: 5))
        Thread.sleep(forTimeInterval: 1.5)
        saveDebugScreenshot("02-pip-auto-1")
        Thread.sleep(forTimeInterval: 2.0)
        saveDebugScreenshot("03-pip-auto-1-later")

        // Return to Lumenfin via app activation (without tapping PiP restore button).
        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 5))

        let returnButton = app.buttons["Return to Full Screen"].firstMatch
        XCTAssertTrue(
            returnButton.waitForNonExistence(timeout: 5),
            "Returning to app must automatically exit PiP back to full screen"
        )
        Thread.sleep(forTimeInterval: 1.0)
        saveDebugScreenshot("04-returned-to-app-1")

        // Reveal HUD and confirm playback is still running and PiP can be entered again.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertTrue(pauseButton.waitForExistence(timeout: 5), "Playback should still be playing after returning from PiP")
        XCTAssertTrue(pipButton.waitForExistence(timeout: 5), "PiP button should remain available after returning")

        // Cycle 2: Switch away a second time -> automatic PiP starts again -> return to app.
        settings.activate()
        XCTAssertTrue(settings.wait(for: .runningForeground, timeout: 5))
        Thread.sleep(forTimeInterval: 1.5)
        saveDebugScreenshot("05-pip-auto-2")

        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 5))
        XCTAssertTrue(
            returnButton.waitForNonExistence(timeout: 5),
            "Second return to app must also automatically exit PiP back to full screen"
        )
        Thread.sleep(forTimeInterval: 1.0)
        saveDebugScreenshot("06-returned-to-app-2")

        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertTrue(pauseButton.waitForExistence(timeout: 5), "Playback should still be playing after second PiP return")
        app.buttons["Close Player"].firstMatch.tap()
    }

    @MainActor
    func testPictureInPictureManualToggleAndBackgroundReturn() throws {
        try requirePictureInPictureSimulatorSupport()
        let url = try fixtureURL()
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["--verify-play-url", url, "--verify-play-title", "PiP Manual Test"]
        app.launch()

        let pipButton = app.buttons["Picture in Picture"].firstMatch
        XCTAssertTrue(pipButton.waitForExistence(timeout: 12), "PiP button should appear when playback starts")

        // Manual enter PiP in-app.
        pipButton.tap()
        let returnButton = app.buttons["Return to Full Screen"].firstMatch
        XCTAssertTrue(returnButton.waitForExistence(timeout: 5), "Return to Full Screen button should appear in PiP")
        Thread.sleep(forTimeInterval: 1.0)
        saveDebugScreenshot("07-pip-manual-in-app")

        // Manual return to full screen.
        returnButton.tap()
        XCTAssertTrue(returnButton.waitForNonExistence(timeout: 5), "Tapping Return to Full Screen should exit PiP")
        Thread.sleep(forTimeInterval: 0.8)

        // Manual enter PiP again, switch to another app, then return to Lumenfin -> must auto-exit PiP.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertTrue(pipButton.waitForExistence(timeout: 5))
        pipButton.tap()
        XCTAssertTrue(returnButton.waitForExistence(timeout: 5))

        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        settings.activate()
        XCTAssertTrue(settings.wait(for: .runningForeground, timeout: 5))
        Thread.sleep(forTimeInterval: 1.5)
        saveDebugScreenshot("08-pip-manual-then-bg")

        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 5))
        XCTAssertTrue(
            returnButton.waitForNonExistence(timeout: 5),
            "Returning from background after manual PiP must automatically exit PiP"
        )
        Thread.sleep(forTimeInterval: 1.0)
        saveDebugScreenshot("09-pip-manual-returned-normal")

        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        let closePlayer = app.buttons["Close Player"].firstMatch
        XCTAssertTrue(closePlayer.waitForExistence(timeout: 5))
        closePlayer.tap()
    }
}
