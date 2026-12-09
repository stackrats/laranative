// swift-tools-version:5.3

import PackageDescription

/// The scanner plugin's iOS code, which the app's build links (laranative-build). It builds against
/// LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "LaraNativeScanner",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNativeScanner", type: .static, targets: ["LaraNativeScanner"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "LaraNativeScanner", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
