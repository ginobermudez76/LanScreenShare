import CoreVideo
import Foundation
import VideoToolbox

/// Zero-copy `VideoToolbox` H.264 decoder surface contract producing Metal-backed
/// `CVPixelBuffer` frames for Flutter's `FlutterTextureRegistry` (ADR-007 § 2.3).
public struct MetalTextureSurfaceDescriptor: Equatable, Sendable {
    public let width: Int32
    public let height: Int32
    public let pixelFormat: OSType

    public init(width: Int32, height: Int32) {
        self.width = max(width, 16)
        self.height = max(height, 16)
        self.pixelFormat = kCVPixelFormatType_32BGRA
    }

    public func pixelBufferAttributes() -> [String: Any] {
        return [
            kCVPixelBufferPixelFormatTypeKey as String: pixelFormat,
            kCVPixelBufferWidthKey as String: width,
            kCVPixelBufferHeightKey as String: height,
            kCVPixelBufferMetalCompatibilityKey as String: true,
            kCVPixelBufferIOSurfacePropertiesKey as String: [:] as [String: Any],
        ]
    }
}

/// Validates Annex-B H.264 NAL units before handing them to `VTDecompressionSession`.
public enum AnnexBFrameValidator {
    public static func hasStartCode(_ data: Data) -> Bool {
        if data.count >= 4,
           data[0] == 0x00, data[1] == 0x00, data[2] == 0x00, data[3] == 0x01 {
            return true
        }
        if data.count >= 3,
           data[0] == 0x00, data[1] == 0x00, data[2] == 0x01 {
            return true
        }
        return false
    }
}
