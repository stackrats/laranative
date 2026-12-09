// swift-tools-version:5.3

import PackageDescription

/// The purchases plugin's iOS code, which the app's build links (laranative-build). It builds against
/// LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "LaraNativePurchases",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNativePurchases", type: .static, targets: ["LaraNativePurchases"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "LaraNativePurchases", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
