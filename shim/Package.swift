// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "MusaShim",
    platforms: [.macOS(.v14)],
    products: [.library(name: "MusaShim", type: .static, targets: ["MusaShim"])],
    targets: [.target(name: "MusaShim", swiftSettings: [.swiftLanguageMode(.v5)])]
)
