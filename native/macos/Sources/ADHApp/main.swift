import ADHCore
import ADHIPC
import ADHMacOSBackend
import AppKit
import Foundation

final class AppDelegate: NSObject, NSApplicationDelegate {
    private var server: SocketServer?

    func applicationDidFinishLaunching(_ notification: Notification) {
        do {
            try ADHPaths.ensureDirectories()
            let backend = MacOSBackend()
            let server = SocketServer(socketPath: ADHPaths.devSocketURL.path, backend: backend)
            try server.start()
            self.server = server
            writeLifecycle("started socket=\(ADHPaths.devSocketURL.path)")
        } catch {
            writeLifecycle("failed \(error)")
            NSApp.terminate(nil)
        }
    }

    private func writeLifecycle(_ message: String) {
        let line = "\(Date()) \(message)\n"
        let url = ADHPaths.devLogDirectory.appendingPathComponent("agent.log")
        if let data = line.data(using: .utf8) {
            if FileManager.default.fileExists(atPath: url.path),
               let handle = try? FileHandle(forWritingTo: url) {
                defer { try? handle.close() }
                _ = try? handle.seekToEnd()
                _ = try? handle.write(contentsOf: data)
            } else {
                try? data.write(to: url)
            }
        }
    }
}

let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
