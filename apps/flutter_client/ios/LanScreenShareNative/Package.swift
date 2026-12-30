// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "LanScreenShareNative",
    platforms: [
        .iOS(.v16),
        .macOS(.v13),
    ],
    products: [
        .library(
            name: "LanScreenShareNative",
            targets: ["LanScreenShareNative"]
        ),
    ],
    targets: [
        .target(
            name: "LanScreenShareNative",
            path: "Sources/LanScreenShareNative"
        ),
        .testTarget(
            name: "LanScreenShareNativeTests",
            dependencies: ["LanScreenShareNative"],
            path: "Tests/LanScreenShareNativeTests"
        ),
    ]
)
