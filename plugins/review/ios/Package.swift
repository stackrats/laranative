// swift-tools-version:5.3

import PackageDescription

/// The review plugin's iOS code, which the app's build links (laranative-build). It builds against
/// LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "LaraNativeReview",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNativeReview", type: .static, targets: ["LaraNativeReview"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "LaraNativeReview", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
