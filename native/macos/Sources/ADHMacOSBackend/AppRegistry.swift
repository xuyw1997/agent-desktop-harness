import AppKit
import CoreGraphics
import Foundation

public enum AppRegistry {
    public static let knownBundles: [String: String] = [
        "textedit": "com.apple.TextEdit",
        "calculator": "com.apple.calculator",
        "system settings": "com.apple.systempreferences",
        "keychain access": "com.apple.keychainaccess"
    ]

    public static func appMatches(_ running: NSRunningApplication, _ app: String) -> Bool {
        let needle = app.lowercased()
        if let bundle = knownBundles[needle], running.bundleIdentifier == bundle {
            return true
        }
        return running.localizedName?.lowercased() == needle
            || running.localizedName?.lowercased().contains(needle) == true
            || running.bundleIdentifier?.lowercased() == needle
    }

    public static func runningApp(named app: String?) -> NSRunningApplication? {
        let apps = NSWorkspace.shared.runningApplications.filter { !$0.isTerminated }
        guard let app else { return NSWorkspace.shared.frontmostApplication }
        return apps.first { appMatches($0, app) }
    }

    public static func appURL(named app: String) -> URL? {
        if let bundle = knownBundles[app.lowercased()],
           let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundle) {
            return url
        }
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: app) {
            return url
        }
        let fixedPaths: [String: String] = [
            "textedit": "/System/Applications/TextEdit.app",
            "calculator": "/System/Applications/Calculator.app",
            "system settings": "/System/Applications/System Settings.app",
            "keychain access": "/System/Applications/Passwords.app"
        ]
        if let path = fixedPaths[app.lowercased()],
           FileManager.default.fileExists(atPath: path) {
            return URL(fileURLWithPath: path)
        }
        return nil
    }

    public static func launch(app: String) -> [String: Any] {
        guard let url = appURL(named: app) else {
            return ["ok": false, "error": "app_not_found", "app": app]
        }
        let semaphore = DispatchSemaphore(value: 0)
        var output: [String: Any] = ["ok": false, "app": app]
        NSWorkspace.shared.openApplication(at: url, configuration: NSWorkspace.OpenConfiguration()) { _, error in
            if let error {
                output = ["ok": false, "error": error.localizedDescription, "app": app]
            } else {
                output = ["ok": true, "app": app]
            }
            semaphore.signal()
        }
        _ = semaphore.wait(timeout: .now() + 8)
        return output
    }

    public static func focus(app: String?, windowID: String?) -> [String: Any] {
        guard let running = runningApp(named: app) else {
            return ["ok": false, "error": "app_not_running"]
        }
        let ok = running.activate(options: [.activateAllWindows, .activateIgnoringOtherApps])
        return ["ok": ok, "pid": running.processIdentifier]
    }
}

public enum WindowEnumerator {
    public static func boundsFromCG(_ dict: [String: Any]) -> [String: Double] {
        guard let b = dict[kCGWindowBounds as String] as? [String: Any] else {
            return ["x": 0, "y": 0, "w": 0, "h": 0]
        }
        return [
            "x": (b["X"] as? NSNumber)?.doubleValue ?? 0,
            "y": (b["Y"] as? NSNumber)?.doubleValue ?? 0,
            "w": (b["Width"] as? NSNumber)?.doubleValue ?? 0,
            "h": (b["Height"] as? NSNumber)?.doubleValue ?? 0
        ]
    }

    public static func windows(app: String?) -> [[String: Any]] {
        let opts: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
        guard let infos = CGWindowListCopyWindowInfo(opts, kCGNullWindowID) as? [[String: Any]] else { return [] }
        let target = app?.lowercased()
        let runningTargetPID = AppRegistry.runningApp(named: app)?.processIdentifier ?? -1
        let frontPid = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
        return infos.compactMap { info in
            let owner = (info[kCGWindowOwnerName as String] as? String) ?? ""
            let title = (info[kCGWindowName as String] as? String) ?? ""
            let pid = (info[kCGWindowOwnerPID as String] as? NSNumber)?.intValue ?? 0
            if let target, !owner.lowercased().contains(target), runningTargetPID != pid {
                return nil
            }
            let layer = (info[kCGWindowLayer as String] as? NSNumber)?.intValue ?? 0
            let alpha = (info[kCGWindowAlpha as String] as? NSNumber)?.doubleValue ?? 1
            let b = boundsFromCG(info)
            if layer != 0 || alpha <= 0 || (b["w"] ?? 0) < 20 || (b["h"] ?? 0) < 20 { return nil }
            let appBundle = NSWorkspace.shared.runningApplications.first { $0.processIdentifier == pid }?.bundleIdentifier
            return [
                "stable_id": String((info[kCGWindowNumber as String] as? NSNumber)?.intValue ?? 0),
                "title": title,
                "app": owner,
                "bundle_id": appBundle ?? NSNull(),
                "pid": pid,
                "bounds": b,
                "frontmost": pid == frontPid
            ]
        }
    }
}
