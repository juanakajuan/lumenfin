import Foundation
import XCTest

final class BackgroundPlaybackTests: XCTestCase {
    private func makeTempProfileURL() -> URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("lumenfin-bgplay-tests-\(UUID().uuidString)", isDirectory: true)
            .appendingPathComponent("profile.json", isDirectory: false)
    }

    func testBackgroundPlayDefaultsToEnabledOnProfileDataAndLegacyDecode() throws {
        let defaultProfile = ProfileData()
        XCTAssertTrue(defaultProfile.backgroundPlayEnabled)

        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        let legacyDecoded = try decoder.decode(ProfileData.self, from: Data("{}".utf8))
        XCTAssertTrue(legacyDecoded.backgroundPlayEnabled)

        let disabledJSON = #"{"backgroundPlayEnabled":false}"#
        let disabledDecoded = try decoder.decode(ProfileData.self, from: Data(disabledJSON.utf8))
        XCTAssertFalse(disabledDecoded.backgroundPlayEnabled)
    }

    @MainActor
    func testAppStorePersistsBackgroundPlayPerProfile() async throws {
        let profileURL = makeTempProfileURL()
        let store = AppStore(profileURL: profileURL)
        XCTAssertTrue(store.backgroundPlayEnabled)

        let secondProfile = try store.createProfile(name: "Guest", color: .ocean, copyAddons: false)
        store.backgroundPlayEnabled = false
        store.flushPendingSave()
        try await Task.sleep(for: .milliseconds(200))

        store.switchProfile(to: secondProfile.id)
        XCTAssertTrue(store.backgroundPlayEnabled)

        store.switchProfile(to: .main)
        XCTAssertFalse(store.backgroundPlayEnabled)

        let reloaded = AppStore(profileURL: profileURL)
        XCTAssertFalse(reloaded.backgroundPlayEnabled)
        reloaded.switchProfile(to: secondProfile.id)
        XCTAssertTrue(reloaded.backgroundPlayEnabled)
    }

    func testBackgroundPlaybackPolicyDecisions() {
        XCTAssertEqual(
            BackgroundPlaybackPolicy.actionOnBackground(
                backgroundPlayEnabled: true,
                isPipActiveOrStarting: true,
                hasAudioTrack: true
            ),
            .keepPictureInPicture
        )
        XCTAssertEqual(
            BackgroundPlaybackPolicy.actionOnBackground(
                backgroundPlayEnabled: false,
                isPipActiveOrStarting: true,
                hasAudioTrack: true
            ),
            .keepPictureInPicture
        )
        XCTAssertEqual(
            BackgroundPlaybackPolicy.actionOnBackground(
                backgroundPlayEnabled: true,
                isPipActiveOrStarting: false,
                hasAudioTrack: true
            ),
            .continueAudioOnly
        )
        XCTAssertEqual(
            BackgroundPlaybackPolicy.actionOnBackground(
                backgroundPlayEnabled: true,
                isPipActiveOrStarting: false,
                hasAudioTrack: false
            ),
            .pause
        )
        XCTAssertEqual(
            BackgroundPlaybackPolicy.actionOnBackground(
                backgroundPlayEnabled: false,
                isPipActiveOrStarting: false,
                hasAudioTrack: true
            ),
            .pause
        )

        XCTAssertFalse(
            BackgroundPlaybackPolicy.shouldProhibitBackgroundAudioPlayback(backgroundPlayEnabled: true)
        )
        XCTAssertTrue(
            BackgroundPlaybackPolicy.shouldProhibitBackgroundAudioPlayback(backgroundPlayEnabled: false)
        )

        XCTAssertTrue(
            BackgroundPlaybackPolicy.shouldDeferBackgroundActionForAutoPiP(
                canAutoStartPiP: true,
                isPipPossible: true
            )
        )
        XCTAssertFalse(
            BackgroundPlaybackPolicy.shouldDeferBackgroundActionForAutoPiP(
                canAutoStartPiP: true,
                isPipPossible: false
            )
        )
        XCTAssertFalse(
            BackgroundPlaybackPolicy.shouldDeferBackgroundActionForAutoPiP(
                canAutoStartPiP: false,
                isPipPossible: true
            )
        )
    }
}
