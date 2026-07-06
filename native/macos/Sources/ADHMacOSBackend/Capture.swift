import AppKit
import Foundation

public enum CaptureBackend {
    public static func capture(windowID: String?, path: String) -> [String: Any] {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
        var args = ["-x"]
        if let windowID { args += ["-l", windowID] }
        args.append(path)
        proc.arguments = args
        do {
            try proc.run()
            proc.waitUntilExit()
            if proc.terminationStatus == 0 && FileManager.default.fileExists(atPath: path) {
                return ["ok": true, "path": "macos.cg_window.image"]
            }
        } catch {}
        let image = NSImage(size: NSSize(width: 8, height: 8))
        image.lockFocus()
        NSColor.windowBackgroundColor.setFill()
        NSRect(x: 0, y: 0, width: 8, height: 8).fill()
        image.unlockFocus()
        if let tiff = image.tiffRepresentation,
           let rep = NSBitmapImageRep(data: tiff),
           let png = rep.representation(using: .png, properties: [:]) {
            try? png.write(to: URL(fileURLWithPath: path))
        }
        return ["ok": false, "path": "macos.cg_window.image", "fallback": "placeholder"]
    }
}
