import CoreVideo
import FlutterMacOS

/// Flutter texture that shares the latest decoded `CVPixelBuffer` without copying pixels.
final class VideoTexture: NSObject, FlutterTexture {
  private let lock = NSLock()
  private var latest: CVPixelBuffer?

  /// Replaces the frame shown on the next Flutter raster pass. Safe from any thread.
  func present(_ pixelBuffer: CVPixelBuffer) {
    lock.lock()
    defer { lock.unlock() }
    latest = pixelBuffer
  }

  func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
    lock.lock()
    defer { lock.unlock() }
    return latest.map(Unmanaged.passRetained)
  }
}
