import CoreVideo
import FlutterMacOS

/// Owns the video textures requested by Dart over `com.lanscreenshare/macos_native`.
final class MacosNativeChannel {
  static let name = "com.lanscreenshare/macos_native"

  private let registry: FlutterTextureRegistry
  private var textures: [Int64: VideoTexture] = [:]

  init(registry: FlutterTextureRegistry) {
    self.registry = registry
  }

  func attach(to messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: Self.name, binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      self.handle(call, result: result)
    }
  }

  func handle(_ call: FlutterMethodCall, result: FlutterResult) {
    switch call.method {
    case "registerVideoTexture":
      result(registerTexture())
    case "releaseVideoTexture":
      result(releaseTexture(call.arguments as? Int64))
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  /// Shows a decoded frame. Returns `false` when the texture was already released.
  func present(_ pixelBuffer: CVPixelBuffer, on textureId: Int64) -> Bool {
    guard let texture = textures[textureId] else { return false }
    texture.present(pixelBuffer)
    registry.textureFrameAvailable(textureId)
    return true
  }

  private func registerTexture() -> Int64 {
    let texture = VideoTexture()
    let textureId = registry.register(texture)
    textures[textureId] = texture
    return textureId
  }

  private func releaseTexture(_ textureId: Int64?) -> Bool {
    guard let textureId, textures.removeValue(forKey: textureId) != nil else { return false }
    registry.unregisterTexture(textureId)
    return true
  }
}
