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
    func testScrubBarDrag() throws {
        let url = try fixtureURL()
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["--verify-play-url", url, "--verify-play-title", "Drag Scrub Test"]
        app.launch()

        let pause = app.buttons["Pause"]
        XCTAssertTrue(pause.waitForExistence(timeout: 10))
        pause.tap()
        let play = app.buttons["Play"]
        XCTAssertTrue(play.waitForExistence(timeout: 3))

        let timeline = app.sliders["Playback timeline"]
        XCTAssertTrue(timeline.waitForExistence(timeout: 3))

        timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.5)).tap()
        XCTAssertTrue(waitForTimestamp("00:03", on: timeline))

        let thumbStart = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.5))
        let dragEnd = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.5))
        thumbStart.press(forDuration: 0.02, thenDragTo: dragEnd)
        XCTAssertTrue(waitForTimestamp("00:09", on: timeline) || waitForTimestamp("00:08", on: timeline))
        let bubbleTexts = app.staticTexts.allElementsBoundByIndex.map(\.label)
        XCTAssertFalse(
            bubbleTexts.contains(where: { $0.contains("+00:") || $0.contains("-00:") }),
            "Scrub bubble should dismiss after release, texts=\(bubbleTexts)"
        )

        let dragUpStart = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.5))
        let dragUpEnd = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.35, dy: -1.5))
        dragUpStart.press(forDuration: 0.15, thenDragTo: dragUpEnd)
        XCTAssertTrue(waitForTimestamp("00:04", on: timeline) || waitForTimestamp("00:03", on: timeline))

        let trackStart = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.50, dy: 0.5))
        let backEnd = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.17, dy: 0.5))
        trackStart.press(forDuration: 0.15, thenDragTo: backEnd)
        XCTAssertTrue(waitForTimestamp("00:02", on: timeline) || waitForTimestamp("00:01", on: timeline))

        play.tap()
        XCTAssertTrue(pause.waitForExistence(timeout: 3))
        let playDragStart = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.20, dy: 0.5))
        let playDragEnd = timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.65, dy: 0.5))
        playDragStart.press(forDuration: 0.05, thenDragTo: playDragEnd)
        let advancedAfterDrag = XCTNSPredicateExpectation(
            predicate: NSPredicate(format: "value == '00:08 of 00:12' OR value == '00:09 of 00:12' OR value == '00:10 of 00:12'"),
            object: timeline
        )
        XCTAssertEqual(XCTWaiter.wait(for: [advancedAfterDrag], timeout: 4), .completed)

        app.buttons["Close Player"].tap()
        XCTAssertTrue(timeline.waitForNonExistence(timeout: 3))
    }

    @MainActor
    private func waitQuickly(timeout: TimeInterval = 1.5, condition: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if condition() { return true }
            RunLoop.current.run(until: Date().addingTimeInterval(0.05))
        }
        return condition()
    }

    @MainActor
    func testDoubleTapSeekAndNoVerticalMeters() throws {
        let url = try fixtureURL()
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["--verify-play-url", url, "--verify-play-title", "Gesture Test"]
        app.launch()

        let pause = app.buttons["Pause"]
        XCTAssertTrue(pause.waitForExistence(timeout: 10))
        pause.tap()
        let play = app.buttons["Play"]
        XCTAssertTrue(play.waitForExistence(timeout: 3))

        let window = app.windows.firstMatch
        let windowFrame = window.frame
        XCTAssertGreaterThan(windowFrame.width, windowFrame.height)

        window.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5)).tap()
        XCTAssertTrue(play.waitForNonExistence(timeout: 3))

        let percentPredicate = NSPredicate(format: "label MATCHES '^[0-9]{1,3}%$'")
        let leftStart = window.coordinate(withNormalizedOffset: CGVector(dx: 0.10, dy: 0.72))
        let leftEnd = window.coordinate(withNormalizedOffset: CGVector(dx: 0.10, dy: 0.28))
        leftStart.press(forDuration: 0.05, thenDragTo: leftEnd)
        XCTAssertFalse(app.staticTexts.matching(percentPredicate).firstMatch.waitForExistence(timeout: 0.6))

        let rightStart = window.coordinate(withNormalizedOffset: CGVector(dx: 0.90, dy: 0.72))
        let rightEnd = window.coordinate(withNormalizedOffset: CGVector(dx: 0.90, dy: 0.28))
        rightStart.press(forDuration: 0.05, thenDragTo: rightEnd)
        XCTAssertFalse(app.staticTexts.matching(percentPredicate).firstMatch.waitForExistence(timeout: 0.6))

        let seekFeedback = app.descendants(matching: .any)["player-seek-feedback"].firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.5)).doubleTap()
        XCTAssertTrue(waitQuickly { seekFeedback.exists && seekFeedback.label == "+10s" })
        let forwardFrame = seekFeedback.frame
        XCTAssertLessThan(forwardFrame.width, windowFrame.width * 0.25)
        XCTAssertLessThan(forwardFrame.height, windowFrame.height * 0.25)

        let forwardShot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        forwardShot.name = "seek-forward"
        forwardShot.lifetime = .keepAlways
        add(forwardShot)

        window.coordinate(withNormalizedOffset: CGVector(dx: 0.15, dy: 0.5)).doubleTap()
        XCTAssertTrue(waitQuickly { seekFeedback.exists && seekFeedback.label == "-10s" })
        let backwardFrame = seekFeedback.frame
        XCTAssertLessThan(backwardFrame.width, windowFrame.width * 0.25)
        XCTAssertLessThan(backwardFrame.height, windowFrame.height * 0.25)

        let backwardShot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        backwardShot.name = "seek-backward"
        backwardShot.lifetime = .keepAlways
        add(backwardShot)
    }

    @MainActor
    func testNativeTabs() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launch()
        XCTAssertTrue(app.searchFields.firstMatch.waitForExistence(timeout: 5))
        for title in ["Discover", "Watchlist", "Calendar", "Settings"] {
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

        let streamRow = app.buttons.matching(NSPredicate(format: "label CONTAINS '1080p'")).firstMatch
        XCTAssertTrue(streamRow.waitForExistence(timeout: 5))
        streamRow.tap()

        let closePlayer = app.buttons["Close Player"].firstMatch
        XCTAssertTrue(closePlayer.waitForExistence(timeout: 10))

        let windowFrame = app.windows.firstMatch.frame
        XCTAssertGreaterThan(windowFrame.width, windowFrame.height, "Player should be in landscape orientation")

        closePlayer.tap()
        XCTAssertTrue(app.buttons["Choose Stream"].waitForExistence(timeout: 6) || app.buttons["Find Streams"].waitForExistence(timeout: 6))
        let portraitFrame = app.windows.firstMatch.frame
        XCTAssertGreaterThan(portraitFrame.height, portraitFrame.width, "Detail view should return to portrait orientation")
    }

    @MainActor
    func testSkipIntroAndRecap() throws {
        #if targetEnvironment(simulator)
        guard let url = ProcessInfo.processInfo.environment["LUMENFIN_SKIP_FIXTURE_URL"],
              !url.isEmpty else {
            throw XCTSkip("Set LUMENFIN_SKIP_FIXTURE_URL to a chaptered MKV stream URL.")
        }
        #else
        throw XCTSkip("This test requires the simulator.")
        #endif

        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments = ["--verify-play-url", url, "--verify-play-title", "Skip Test"]
        app.launch()

        let pause = app.buttons["Pause"]
        XCTAssertTrue(pause.waitForExistence(timeout: 10))
        pause.tap()

        let timeline = app.sliders["Playback timeline"]
        XCTAssertTrue(timeline.waitForExistence(timeout: 3))

        timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.12, dy: 0.5)).tap()
        let skipRecap = app.buttons["Skip Recap"]
        XCTAssertTrue(skipRecap.waitForExistence(timeout: 4))
        skipRecap.tap()
        XCTAssertTrue(waitForTimestamp("00:03", on: timeline))
        XCTAssertTrue(skipRecap.waitForNonExistence(timeout: 3))

        timeline.coordinate(withNormalizedOffset: CGVector(dx: 0.55, dy: 0.5)).tap()
        let skipIntro = app.buttons["Skip Intro"]
        XCTAssertTrue(skipIntro.waitForExistence(timeout: 4))
        skipIntro.tap()
        XCTAssertTrue(waitForTimestamp("00:09", on: timeline))
        XCTAssertTrue(skipIntro.waitForNonExistence(timeout: 3))

        app.buttons["Close Player"].tap()
        XCTAssertTrue(timeline.waitForNonExistence(timeout: 3))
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

        let settings = XCUIApplication(bundleIdentifier: "com.apple.Preferences")
        settings.activate()
        XCTAssertTrue(settings.wait(for: .runningForeground, timeout: 5))
        Thread.sleep(forTimeInterval: 1.5)
        saveDebugScreenshot("02-pip-auto-1")
        Thread.sleep(forTimeInterval: 2.0)
        saveDebugScreenshot("03-pip-auto-1-later")

        app.activate()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 5))

        let returnButton = app.buttons["Return to Full Screen"].firstMatch
        XCTAssertTrue(
            returnButton.waitForNonExistence(timeout: 5),
            "Returning to app must automatically exit PiP back to full screen"
        )
        Thread.sleep(forTimeInterval: 1.0)
        saveDebugScreenshot("04-returned-to-app-1")

        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        XCTAssertTrue(pauseButton.waitForExistence(timeout: 5), "Playback should still be playing after returning from PiP")
        XCTAssertTrue(pipButton.waitForExistence(timeout: 5), "PiP button should remain available after returning")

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

        pipButton.tap()
        let returnButton = app.buttons["Return to Full Screen"].firstMatch
        XCTAssertTrue(returnButton.waitForExistence(timeout: 5), "Return to Full Screen button should appear in PiP")
        Thread.sleep(forTimeInterval: 1.0)
        saveDebugScreenshot("07-pip-manual-in-app")

        returnButton.tap()
        XCTAssertTrue(returnButton.waitForNonExistence(timeout: 5), "Tapping Return to Full Screen should exit PiP")
        Thread.sleep(forTimeInterval: 0.8)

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

    @MainActor
    func testSubtitleDrawerAndPlaybackSettings() throws {
        let url = try fixtureURL()
        let subURL = ProcessInfo.processInfo.environment["LUMENFIN_SUB_FIXTURE_URL"]
        let captureDir = ProcessInfo.processInfo.environment["LUMENFIN_CAPTURE_DIR"]

        func saveShot(_ name: String) {
            let shot = XCUIScreen.main.screenshot()
            let attachment = XCTAttachment(screenshot: shot)
            attachment.name = name
            attachment.lifetime = .keepAlways
            add(attachment)
            if let captureDir, !captureDir.isEmpty {
                let path = URL(fileURLWithPath: captureDir).appendingPathComponent("\(name).png")
                try? shot.pngRepresentation.write(to: path)
            }
        }

        continueAfterFailure = false
        let app = XCUIApplication()
        var args = ["--verify-play-url", url, "--verify-play-title", "Dune: Part Two"]
        if let subURL, !subURL.isEmpty {
            args += ["--verify-sub-url", subURL]
        }
        app.launchArguments = args
        app.launch()

        let pause = app.buttons["Pause"]
        XCTAssertTrue(pause.waitForExistence(timeout: 10))
        RunLoop.current.run(until: Date().addingTimeInterval(1.5))
        pause.tap()
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 3))

        let window = app.windows.firstMatch
        window.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.45)).tap()
        XCTAssertTrue(app.buttons["Play"].waitForNonExistence(timeout: 3))
        RunLoop.current.run(until: Date().addingTimeInterval(0.35))
        saveShot("01-live-subtitles-classic-default")

        window.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.45)).tap()
        let subtitlesBtn = app.buttons["Subtitles"]
        XCTAssertTrue(subtitlesBtn.waitForExistence(timeout: 4))
        subtitlesBtn.tap()

        XCTAssertTrue(app.navigationBars["Audio & Subtitles"].waitForExistence(timeout: 4))
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        saveShot("02-player-subtitles-tracks-drawer")

        let styleTab = app.buttons["Style"]
        XCTAssertTrue(styleTab.waitForExistence(timeout: 3))
        styleTab.tap()
        RunLoop.current.run(until: Date().addingTimeInterval(0.35))
        saveShot("03-player-subtitles-style-drawer")

        let cinemaPreset = app.buttons["Cinema"]
        XCTAssertTrue(cinemaPreset.waitForExistence(timeout: 3))
        cinemaPreset.tap()
        RunLoop.current.run(until: Date().addingTimeInterval(0.35))
        saveShot("04-player-subtitles-style-cinema-live")

        let syncTab = app.buttons["Sync"]
        XCTAssertTrue(syncTab.waitForExistence(timeout: 3))
        syncTab.tap()
        RunLoop.current.run(until: Date().addingTimeInterval(0.35))
        saveShot("05-player-subtitles-sync-drawer")

        styleTab.tap()
        let classicPreset = app.buttons["Classic"]
        if classicPreset.waitForExistence(timeout: 2) {
            classicPreset.tap()
        }

        app.buttons["Close"].tap()
        let settingsBtn = app.buttons["Playback Settings"]
        XCTAssertTrue(settingsBtn.waitForExistence(timeout: 4))
        settingsBtn.tap()
        XCTAssertTrue(app.navigationBars["Playback Settings"].waitForExistence(timeout: 4))
        RunLoop.current.run(until: Date().addingTimeInterval(0.35))
        saveShot("06-player-settings-drawer")

        app.buttons["Close"].tap()
        app.buttons["Close Player"].tap()

        let settingsTab = app.tabBars.buttons["Settings"].firstMatch
        XCTAssertTrue(settingsTab.waitForExistence(timeout: 6))
        settingsTab.tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 4))

        let subtitlesHeader = app.staticTexts["Subtitles"].firstMatch
        for _ in 0..<5 {
            if subtitlesHeader.exists && subtitlesHeader.isHittable {
                break
            }
            app.swipeUp()
            RunLoop.current.run(until: Date().addingTimeInterval(0.35))
        }
        let startCoord = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.65))
        let endCoord = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.35))
        startCoord.press(forDuration: 0.05, thenDragTo: endCoord)
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        saveShot("07-app-settings-subtitles-top")

        app.swipeUp()
        RunLoop.current.run(until: Date().addingTimeInterval(0.4))
        saveShot("08-app-settings-subtitles-scrolled")
    }
}
