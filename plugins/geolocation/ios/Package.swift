// swift-tools-version:5.3

import PackageDescription

/// The geolocation plugin's iOS code, which the app's build links (laranative-build). It builds against
/// LaraNative's plugin interface, which that build puts in `.laranative`.
let package = Package(
    name: "LaraNativeGeolocation",
    platforms: [.iOS("16.0")],
    products: [
        .library(name: "LaraNativeGeolocation", type: .static, targets: ["LaraNativeGeolocation"])
    ],
    dependencies: [
        .package(name: "LaraNative", path: ".laranative")
    ],
    targets: [
        .target(name: "LaraNativeGeolocation", dependencies: [.byName(name: "LaraNative")], path: "Sources")
    ]
)
