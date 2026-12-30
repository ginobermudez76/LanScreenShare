import CoreVideo
import FlutterMacOS
import Testing

@testable import LanScreenShare

private final class FakeTextureRegistry: NSObject, FlutterTextureRegistry {
  private(set) var registered: [Int64: FlutterTexture] = [:]
  private(set) var framesAvailable: [Int64] = []

  func register(_ texture: FlutterTexture) -> Int64 {
    let textureId = Int64(registered.count + 1)
    registered[textureId] = texture
    return textureId
  }

  func textureFrameAvailable(_ textureId: Int64) {
    framesAvailable.append(textureId)
  }

  func unregisterTexture(_ textureId: Int64) {
    registered.removeValue(forKey: textureId)
  }
}

struct RunnerTests {
  private let registry = FakeTextureRegistry()

  private func makePixelBuffer() throws -> CVPixelBuffer {
    var buffer: CVPixelBuffer?
    CVPixelBufferCreate(nil, 64, 32, kCVPixelFormatType_32BGRA, nil, &buffer)
    return try #require(buffer)
  }

  private func invoke(_ channel: MacosNativeChannel, _ method: String, _ arguments: Any? = nil) -> Any? {
    var response: Any?
    channel.handle(FlutterMethodCall(methodName: method, arguments: arguments)) { response = $0 }
    return response
  }

  @Test func textureIsEmptyUntilAFrameArrives() throws {
    let texture = VideoTexture()
    #expect(texture.copyPixelBuffer() == nil)

    let frame = try makePixelBuffer()
    texture.present(frame)
    #expect(texture.copyPixelBuffer()?.takeRetainedValue() === frame)
  }

  @Test func channelRegistersPresentsAndReleasesTextures() throws {
    let channel = MacosNativeChannel(registry: registry)
    let textureId = try #require(invoke(channel, "registerVideoTexture") as? Int64)
    let frame = try makePixelBuffer()

    #expect(channel.present(frame, on: textureId))
    #expect(registry.framesAvailable == [textureId])

    #expect(invoke(channel, "releaseVideoTexture", textureId) as? Bool == true)
    #expect(registry.registered.isEmpty)
    #expect(!channel.present(frame, on: textureId))
    #expect(invoke(channel, "releaseVideoTexture", textureId) as? Bool == false)
  }

  @Test func ffiBridgeIsLinkedIntoTheExecutable() {
    let handle = dlopen(nil, RTLD_NOW)
    for symbol in ["lss_ffi_alloc", "lss_ffi_dealloc", "lss_ffi_call_json", "lss_ffi_free_string"] {
      #expect(dlsym(handle, symbol) != nil, "missing \(symbol)")
    }
  }
}
