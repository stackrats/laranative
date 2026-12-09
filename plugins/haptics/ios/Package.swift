// swift-tools-version:5.3

import PackageDescription

/// The haptics plugin's iOS code, which the app's build links (laranative-build). It builds against
/// LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "LaraNativeHaptics",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNativeHaptics", type: .static, targets: ["LaraNativeHaptics"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "LaraNativeHaptics", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
