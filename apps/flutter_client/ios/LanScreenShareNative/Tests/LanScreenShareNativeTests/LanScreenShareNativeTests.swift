import Foundation
import XCTest
@testable import LanScreenShareNative

final class LanScreenShareNativeTests: XCTestCase {
    func testReplayKitCoordinatorEnforcesIosRemoteControlPolicyAndAudioToggles() {
        let coordinator = ReplayKitBroadcastCoordinator(
            captureAppAudio: true,
            captureMicrophone: false
        )
        XCTAssertFalse(coordinator.isRemoteControlAllowed)
        XCTAssertEqual(coordinator.appGroupId, IosAppGroupKeychain.defaultAppGroupId)
        XCTAssertFalse(coordinator.recordSample(.video))

        coordinator.broadcastStarted()
        XCTAssertTrue(coordinator.recordSample(.video))
        XCTAssertTrue(coordinator.recordSample(.audioApp))
        XCTAssertFalse(coordinator.recordSample(.audioMic))
        XCTAssertEqual(coordinator.videoFramesForwarded, 1)
        XCTAssertEqual(coordinator.audioBuffersForwarded, 1)

        coordinator.broadcastFinished()
        XCTAssertFalse(coordinator.isBroadcasting)
    }

    func testVideoToolboxSurfaceAndAnnexBValidator() {
        let surface = MetalTextureSurfaceDescriptor(width: 2560, height: 1440)
        let attrs = surface.pixelBufferAttributes()
        XCTAssertEqual(attrs[kCVPixelBufferMetalCompatibilityKey as String] as? Bool, true)

        XCTAssertTrue(AnnexBFrameValidator.hasStartCode(Data([0x00, 0x00, 0x00, 0x01, 0x67])))
        XCTAssertTrue(AnnexBFrameValidator.hasStartCode(Data([0x00, 0x00, 0x01, 0x65])))
        XCTAssertFalse(AnnexBFrameValidator.hasStartCode(Data([0x67, 0x42, 0x00])))
    }

    func testAudioEngineFormatAndKeychainQuery() {
        let audio = AvAudioEngineConfig()
        let format = audio.makePcm16Format()
        XCTAssertNotNil(format)
        XCTAssertEqual(format?.sampleRate, 48_000.0)

        let keychain = IosAppGroupKeychain()
        let query = keychain.buildBaseQuery(account: "mtls_identity")
        XCTAssertEqual(
            query[kSecAttrAccessGroup as String] as? String,
            IosAppGroupKeychain.defaultAppGroupId
        )
    }
}
