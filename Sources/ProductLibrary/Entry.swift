import Foundation

/// Một binary, ba chế độ: app (mặc định), `--mcp` (MCP server stdio), `--self-check` (kiểm tra không cần UI).
@main
enum Entry {
    static func main() {
        let arguments = CommandLine.arguments
        if arguments.contains("--mcp") {
            Task {
                do { try await MCPServer.run(); exit(0) } catch {
                    FileHandle.standardError.write(Data("\(error)\n".utf8))
                    exit(1)
                }
            }
            dispatchMain()
        } else if arguments.contains("--self-check") {
            do { try Check.run() } catch {
                FileHandle.standardError.write(Data("Self-check failed: \(error.localizedDescription)\n".utf8))
                exit(1)
            }
        } else {
            ProductLibraryApp.main()
        }
    }
}
