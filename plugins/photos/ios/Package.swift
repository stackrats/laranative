// swift-tools-version:5.3

import PackageDescription

/// The photos plugin's iOS code, which the app's build links (laranative-build). It builds against
/// LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "LaraNativePhotos",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNativePhotos", type: .static, targets: ["LaraNativePhotos"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "LaraNativePhotos", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
