// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "ADHMacOS",
    platforms: [
        .macOS(.v13)
    ],
    products: [
        .executable(name: "adh", targets: ["ADH"])
    ],
    targets: [
        .executableTarget(
            name: "ADH",
            path: "Sources/ADH"
        )
    ]
)

