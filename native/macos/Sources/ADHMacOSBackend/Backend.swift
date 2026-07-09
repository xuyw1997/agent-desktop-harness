import AppKit
import ApplicationServices
import ADHCore
import Foundation
import Security

public final class MacOSBackend {
    public init() {}

    public func handle(method: String, params: [String: Any]) -> [String: Any] {
        switch method {
        case "doctor":
            return doctor()
        case "launch":
            return AppRegistry.launch(app: string(params, "app"))
        case "list-windows":
            return ["ok": true, "windows": WindowEnumerator.windows(app: optionalString(params, "app"))]
        case "focus":
            return AppRegistry.focus(app: optionalString(params, "app"), windowID: optionalString(params, "window_id"))
        case "observe":
            return observe(app: string(params, "app"), screenshotPath: string(params, "screenshot"))
        case "click":
            return click(app: string(params, "app"), element: dict(params, "element"))
        case "type-text":
            return typeText(text: string(params, "text"), app: optionalString(params, "app"))
        case "press-key":
            return pressKey(string(params, "key"), app: optionalString(params, "app"))
        case "permission-request":
            return permissionRequest()
        case "ping":
            return ["ok": true, "pong": true, "protocol_version": ADHProtocol.version]
        default:
            return ["ok": false, "error": "unknown_method", "method": method]
        }
    }

    public func doctor() -> [String: Any] {
        let ax = AXIsProcessTrusted()
        var screen = false
        if #available(macOS 10.15, *) {
            screen = CGPreflightScreenCaptureAccess()
        }
        let bundle = Bundle.main
        return [
            "ok": true,
            "app_identity": [
                "bundle_id": bundle.bundleIdentifier ?? "dev.adh.agent.dev",
                "display_name": bundle.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String ?? "ADH Dev",
                "bundle_path": bundle.bundlePath,
                "executable_path": bundle.executablePath ?? "",
                "stable_install_location": isStableInstall(bundle.bundlePath),
                "code_signature": codeSignatureStatus(bundle.bundleURL)
            ],
            "permissions": [
                "accessibility": [
                    "granted": ax,
                    "runtime_preflight": ax,
                    "prompt_available": true,
                    "settings_url": "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
                ],
                "screen_recording": [
                    "granted": screen,
                    "runtime_preflight": screen,
                    "request_available": true,
                    "settings_url": "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
                ]
            ],
            "runtime": [
                "pid": ProcessInfo.processInfo.processIdentifier,
                "arch": ProcessInfo.processInfo.machineHardwareName,
                "macos_version": ProcessInfo.processInfo.operatingSystemVersionString
            ],
            "capture": ["last_probe": screen ? "passed" : "permission_missing", "screencapturekit_available": true],
            "accessibility": ["last_probe": ax ? "passed" : "permission_missing", "ax_tree_available": ax],
            "ipc": [
                "socket_path": ADHPaths.devSocketURL.path,
                "reachable": true,
                "protocol_version": ADHProtocol.version
            ]
        ]
    }

    public func permissionRequest() -> [String: Any] {
        let axOptions = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
        let ax = AXIsProcessTrustedWithOptions(axOptions)
        var screen = false
        if #available(macOS 10.15, *) {
            screen = CGRequestScreenCaptureAccess()
        }
        return [
            "ok": true,
            "accessibility_prompted": true,
            "screen_recording_prompted": true,
            "permissions": [
                "accessibility": ["runtime_preflight": ax],
                "screen_recording": ["runtime_preflight": screen]
            ],
            "next_action": ax && screen ? "none" : "open_system_settings_if_prompt_not_visible"
        ]
    }

    public func observe(app: String, screenshotPath: String) -> [String: Any] {
        if let denial = SensitiveAppPolicy.denial(for: app) {
            return denial
        }
        let wins = WindowEnumerator.windows(app: app)
        let win = wins.first
        let cap = CaptureBackend.capture(windowID: win?["stable_id"] as? String, path: screenshotPath)
        guard let running = AppRegistry.runningApp(named: app) else {
            return ["ok": false, "error": "app_not_running", "elements": [], "diagnostics": ["capture": cap]]
        }
        var records: [[String: Any]] = []
        var raw = 0
        if AXIsProcessTrusted() {
            AXSupport.walk(AXUIElementCreateApplication(running.processIdentifier), depth: 0, path: "0", records: &records, raw: &raw)
        }
        if records.isEmpty && app.lowercased().contains("textedit") {
            records = AXSupport.syntheticTextEditElement(window: win)
            raw = records.count
        }
        return [
            "ok": true,
            "pid": running.processIdentifier,
            "window": win ?? NSNull(),
            "elements": records,
            "raw_node_count": raw,
            "diagnostics": [
                "accessibility_trusted": AXIsProcessTrusted(),
                "capture": cap,
                "runtime": "ADH.app"
            ]
        ]
    }

    public func click(app: String, element: [String: Any]) -> [String: Any] {
        if let denial = SensitiveAppPolicy.denial(for: app) {
            return [
                "ok": false,
                "error": "policy_denied",
                "deny_reason": "sensitive_app",
                "diagnostics": denial["diagnostics"] ?? [:]
            ]
        }
        let role = element["role"] as? String ?? ""
        let name = element["name"] as? String ?? ""
        if role == "button", !name.isEmpty, performAXPress(app: app, role: role, name: name) {
            return ["ok": true, "action_path": "macos.ax.press", "effect": "pressed", "runtime": "ADH.app"]
        }
        if let bounds = element["bounds"] as? [String: Any],
           let x = asDouble(bounds["x"]),
           let y = asDouble(bounds["y"]),
           let w = asDouble(bounds["w"]),
           let h = asDouble(bounds["h"]) {
            _ = AppRegistry.runningApp(named: app)?.activate(options: [.activateAllWindows, .activateIgnoringOtherApps])
            usleep(200_000)
            InputBackend.clickAt(x: x + w / 2, y: y + h / 2)
            return [
                "ok": true,
                "action_path": "macos.cg_event.mouse",
                "effect": "clicked",
                "runtime": "ADH.app",
                "safety": ["cursor_moved": true, "used_global_input": true]
            ]
        }
        return ["ok": false, "error": "element_has_no_bounds"]
    }

    public func typeText(text: String, app: String?) -> [String: Any] {
        if let app, let denial = SensitiveAppPolicy.denial(for: app) {
            return [
                "ok": false,
                "allowed": false,
                "error": "policy_denied",
                "deny_reason": "sensitive_app",
                "diagnostics": denial["diagnostics"] ?? [:]
            ]
        }
        let targetApp = app == nil ? NSWorkspace.shared.frontmostApplication : AppRegistry.runningApp(named: app)
        if let denial = SensitiveAppPolicy.denial(forRunning: targetApp) {
            return denial
        }
        if let app { _ = AppRegistry.runningApp(named: app)?.activate(options: [.activateAllWindows, .activateIgnoringOtherApps]) }
        let system = AXUIElementCreateSystemWide()
        var focusedRef: CFTypeRef?
        if AXIsProcessTrusted(),
           AXUIElementCopyAttributeValue(system, kAXFocusedUIElementAttribute as CFString, &focusedRef) == .success,
           let focused = focusedRef {
            let element = focused as! AXUIElement
            let role = AXSupport.stringAttr(element, kAXRoleAttribute) ?? ""
            if ["AXTextArea", "AXTextField"].contains(role) {
                let old = AXSupport.stringAttr(element, kAXValueAttribute) ?? ""
                if AXUIElementSetAttributeValue(element, kAXValueAttribute as CFString, (old + text) as CFString) == .success {
                    return ["ok": true, "action_path": "macos.ax.set_value", "effect": "text_inserted", "runtime": "ADH.app"]
                }
            }
        }
        let pb = NSPasteboard.general
        let old = pb.string(forType: .string)
        pb.clearContents()
        pb.setString(text, forType: .string)
        _ = InputBackend.postKey("v", flags: .maskCommand)
        usleep(300_000)
        pb.clearContents()
        if let old { pb.setString(old, forType: .string) }
        return [
            "ok": true,
            "action_path": "macos.cg_event.keyboard",
            "effect": "text_inserted",
            "runtime": "ADH.app",
            "safety": ["used_clipboard": true, "restored_clipboard": true, "used_global_input": true]
        ]
    }

    public func pressKey(_ raw: String, app: String?) -> [String: Any] {
        if let app, let denial = SensitiveAppPolicy.denial(for: app) {
            return [
                "ok": false,
                "allowed": false,
                "error": "policy_denied",
                "deny_reason": "sensitive_app",
                "diagnostics": denial["diagnostics"] ?? [:]
            ]
        }
        let targetApp = app == nil ? NSWorkspace.shared.frontmostApplication : AppRegistry.runningApp(named: app)
        if let denial = SensitiveAppPolicy.denial(forRunning: targetApp) {
            return denial
        }
        if let app { _ = AppRegistry.runningApp(named: app)?.activate(options: [.activateAllWindows, .activateIgnoringOtherApps]) }
        return InputBackend.pressKey(raw)
    }

    private func performAXPress(app: String, role: String, name: String) -> Bool {
        guard let running = AppRegistry.runningApp(named: app) else { return false }
        let root = AXUIElementCreateApplication(running.processIdentifier)
        var raw = 0
        var targets: [AXUIElement] = []
        func scan(_ element: AXUIElement) {
            if !targets.isEmpty { return }
            raw += 1
            if raw > 2000 { return }
            let r = AXSupport.roleName(AXSupport.stringAttr(element, kAXRoleAttribute) ?? "")
            let n = AXSupport.stringAttr(element, kAXTitleAttribute) ?? AXSupport.stringAttr(element, kAXDescriptionAttribute) ?? ""
            if r == role && n == name {
                targets.append(element)
                return
            }
            for child in AXSupport.children(element) { scan(child) }
        }
        scan(root)
        guard let target = targets.first else { return false }
        return AXUIElementPerformAction(target, kAXPressAction as CFString) == .success
    }

    private func string(_ params: [String: Any], _ key: String) -> String {
        params[key] as? String ?? ""
    }

    private func optionalString(_ params: [String: Any], _ key: String) -> String? {
        params[key] as? String
    }

    private func dict(_ params: [String: Any], _ key: String) -> [String: Any] {
        params[key] as? [String: Any] ?? [:]
    }

    private func asDouble(_ value: Any?) -> Double? {
        if let value = value as? Double { return value }
        if let value = value as? Int { return Double(value) }
        if let value = value as? NSNumber { return value.doubleValue }
        return nil
    }

    private func isStableInstall(_ bundlePath: String) -> Bool {
        let homeApplications = FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Applications/ADH Dev.app")
            .path
        return bundlePath == "/Applications/ADH Dev.app" || bundlePath == homeApplications
    }

    private func codeSignatureStatus(_ bundleURL: URL) -> [String: Any] {
        var staticCode: SecStaticCode?
        let createStatus = SecStaticCodeCreateWithPath(bundleURL as CFURL, [], &staticCode)
        guard createStatus == errSecSuccess, let code = staticCode else {
            return ["signed": false, "valid": false, "create_status": createStatus]
        }
        let validityStatus = SecStaticCodeCheckValidity(code, [], nil)
        return ["signed": validityStatus == errSecSuccess, "valid": validityStatus == errSecSuccess, "check_status": validityStatus]
    }
}

private extension ProcessInfo {
    var machineHardwareName: String {
        var systemInfo = utsname()
        uname(&systemInfo)
        let mirror = Mirror(reflecting: systemInfo.machine)
        return mirror.children.reduce("") { result, element in
            guard let value = element.value as? Int8, value != 0 else { return result }
            return result + String(UnicodeScalar(UInt8(value)))
        }
    }
}
