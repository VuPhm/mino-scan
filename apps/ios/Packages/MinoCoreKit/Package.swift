// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "MinoCoreKit",
    platforms: [
        .iOS(.v17),
        .macOS(.v14),
    ],
    products: [
        .library(
            name: "MinoCoreKit",
            targets: ["MinoCoreKit"]
        ),
    ],
    targets: [
        .binaryTarget(
            name: "MinoCoreFFI",
            path: "Artifacts/MinoCoreFFI.xcframework"
        ),
        .target(
            name: "MinoCoreKit",
            dependencies: ["MinoCoreFFI"],
            path: "Sources/MinoCoreKit"
        ),
        .testTarget(
            name: "MinoCoreKitTests",
            dependencies: ["MinoCoreKit"],
            path: "Tests/MinoCoreKitTests"
        ),
    ]
)
