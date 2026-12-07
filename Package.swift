// swift-tools-version:6.1
import PackageDescription

let package = Package(
    name: "ProductLibrary",
    platforms: [.macOS(.v14)],
    dependencies: [
        .package(url: "https://github.com/modelcontextprotocol/swift-sdk.git", exact: "0.12.1")
    ],
    targets: [
        .executableTarget(
            name: "ProductLibrary",
            dependencies: [.product(name: "MCP", package: "swift-sdk")],
            path: "Sources/ProductLibrary",
            swiftSettings: [.swiftLanguageMode(.v5)]
        )
    ]
)
