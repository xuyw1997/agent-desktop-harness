import Foundation

public enum ADHPaths {
    public static var devSupportDirectory: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/ADH Dev", isDirectory: true)
    }

    public static var devSocketURL: URL {
        devSupportDirectory.appendingPathComponent("adh-dev.sock")
    }

    public static var devLogDirectory: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Logs/ADH Dev", isDirectory: true)
    }

    public static func ensureDirectories() throws {
        try FileManager.default.createDirectory(at: devSupportDirectory, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: devLogDirectory, withIntermediateDirectories: true)
    }
}
