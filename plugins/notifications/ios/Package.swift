// swift-tools-version:5.3

import PackageDescription

/// The notifications plugin's iOS code, which the app's build links (laranative-build). It builds against
/// LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "LaraNativeNotifications",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNativeNotifications", type: .static, targets: ["LaraNativeNotifications"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "LaraNativeNotifications", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
