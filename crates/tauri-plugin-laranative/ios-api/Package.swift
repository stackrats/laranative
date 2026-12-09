// swift-tools-version:5.3

import PackageDescription

/// LaraNative's plugin interface on iOS: what the bridge and every plugin's Swift package build
/// against. A plugin's package depends on it as `.laranative`, where the app's build
/// (laranative-build) puts it, as Tauri puts its own in its plugins.
let package = Package(
    name: "LaraNative",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNative", type: .static, targets: ["LaraNative"])
    ],
    targets: [
        .target(name: "LaraNative", path: "Sources")
    ]
)
