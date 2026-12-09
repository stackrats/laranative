// swift-tools-version:5.3

import PackageDescription

/// The push plugin's iOS code, which the app's build links (laranative-build). It builds against
/// LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "LaraNativePush",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNativePush", type: .static, targets: ["LaraNativePush"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "LaraNativePush", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
