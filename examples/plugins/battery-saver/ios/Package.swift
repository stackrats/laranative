// swift-tools-version:5.3

import PackageDescription

/// The battery saver plugin's iOS code, which the app's build links (laranative-build). It builds
/// against LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "BatterySaver",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "BatterySaver", type: .static, targets: ["BatterySaver"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "BatterySaver", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
