import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

struct JSON {
    static func print(_ value: Any) {
        let data = try! JSONSerialization.data(withJSONObject: value, options: [.prettyPrinted, .sortedKeys])
        Swift.print(String(data: data, encoding: .utf8)!)
    }
}

func argValue(_ name: String) -> String? {
    let args = CommandLine.arguments
    guard let index = args.firstIndex(of: name), index + 1 < args.count else { return nil }
    return args[index + 1]
}

let knownBundles: [String: String] = [
    "textedit": "com.apple.TextEdit",
    "calculator": "com.apple.calculator",
    "system settings": "com.apple.systempreferences",
    "keychain access": "com.apple.keychainaccess"
]

func appMatches(_ running: NSRunningApplication, _ app: String) -> Bool {
    let needle = app.lowercased()
    if let bundle = knownBundles[needle], running.bundleIdentifier == bundle {
        return true
    }
    return running.localizedName?.lowercased() == needle
        || running.localizedName?.lowercased().contains(needle) == true
        || running.bundleIdentifier?.lowercased() == needle
}

func runningApp(named app: String?) -> NSRunningApplication? {
    let apps = NSWorkspace.shared.runningApplications.filter { !$0.isTerminated }
    guard let app else { return NSWorkspace.shared.frontmostApplication }
    return apps.first { appMatches($0, app) }
}

func appURL(named app: String) -> URL? {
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

func boundsFromCG(_ dict: [String: Any]) -> [String: Double] {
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

func windows(app: String?) -> [[String: Any]] {
    let opts: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
    guard let infos = CGWindowListCopyWindowInfo(opts, kCGNullWindowID) as? [[String: Any]] else { return [] }
    let target = app?.lowercased()
    let frontPid = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? -1
    return infos.compactMap { info in
        let owner = (info[kCGWindowOwnerName as String] as? String) ?? ""
        let title = (info[kCGWindowName as String] as? String) ?? ""
        let pid = (info[kCGWindowOwnerPID as String] as? NSNumber)?.intValue ?? 0
        if let target, !owner.lowercased().contains(target) {
            if runningApp(named: app)?.processIdentifier ?? -1 != pid { return nil }
        }
        let layer = (info[kCGWindowLayer as String] as? NSNumber)?.intValue ?? 0
        let alpha = (info[kCGWindowAlpha as String] as? NSNumber)?.doubleValue ?? 1
        let b = boundsFromCG(info)
        if layer != 0 || alpha <= 0 || (b["w"] ?? 0) < 20 || (b["h"] ?? 0) < 20 { return nil }
        return [
            "stable_id": String((info[kCGWindowNumber as String] as? NSNumber)?.intValue ?? 0),
            "title": title,
            "app": owner,
            "bundle_id": runningApp(named: owner)?.bundleIdentifier as Any,
            "pid": pid,
            "bounds": b,
            "frontmost": pid == frontPid
        ]
    }
}

func stringAttr(_ element: AXUIElement, _ attr: String) -> String? {
    var value: CFTypeRef?
    if AXUIElementCopyAttributeValue(element, attr as CFString, &value) == .success {
        if let s = value as? String { return s }
        if let n = value as? NSNumber { return n.stringValue }
    }
    return nil
}

func boolAttr(_ element: AXUIElement, _ attr: String) -> Bool? {
    var value: CFTypeRef?
    if AXUIElementCopyAttributeValue(element, attr as CFString, &value) == .success {
        return (value as? NSNumber)?.boolValue
    }
    return nil
}

func axChildren(_ element: AXUIElement) -> [AXUIElement] {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &value) == .success,
          let children = value as? [AXUIElement] else {
        return []
    }
    return children
}

func frame(_ element: AXUIElement) -> [String: Double]? {
    var posRef: CFTypeRef?
    var sizeRef: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, kAXPositionAttribute as CFString, &posRef) == .success,
          AXUIElementCopyAttributeValue(element, kAXSizeAttribute as CFString, &sizeRef) == .success,
          let posValue = posRef, let sizeValue = sizeRef else {
        return nil
    }
    var point = CGPoint.zero
    var size = CGSize.zero
    AXValueGetValue(posValue as! AXValue, .cgPoint, &point)
    AXValueGetValue(sizeValue as! AXValue, .cgSize, &size)
    return ["x": point.x, "y": point.y, "w": size.width, "h": size.height]
}

func roleName(_ axRole: String) -> String {
    let map = [
        "AXWindow": "standard window",
        "AXButton": "button",
        "AXTextArea": "text area",
        "AXTextField": "text field",
        "AXStaticText": "text",
        "AXScrollArea": "scroll area",
        "AXGroup": "group",
        "AXCheckBox": "checkbox",
        "AXRadioButton": "radio button",
        "AXMenuItem": "menu item",
        "AXToolbar": "toolbar"
    ]
    return map[axRole] ?? axRole.replacingOccurrences(of: "AX", with: "").lowercased()
}

func truncate(_ value: String?, _ limit: Int = 120) -> String? {
    guard let value, !value.isEmpty else { return nil }
    if value.count <= limit { return value }
    return String(value.prefix(limit)) + "..."
}

func elementRecord(_ element: AXUIElement, index: Int, depth: Int, path: String) -> [String: Any]? {
    let axRole = stringAttr(element, kAXRoleAttribute) ?? ""
    let role = roleName(axRole)
    let title = stringAttr(element, kAXTitleAttribute)
    let desc = stringAttr(element, kAXDescriptionAttribute)
    let value = stringAttr(element, kAXValueAttribute)
    let name = title ?? desc ?? ""
    let bounds = frame(element)
    let interactive = ["AXWindow", "AXButton", "AXTextArea", "AXTextField", "AXCheckBox", "AXRadioButton", "AXMenuItem", "AXScrollArea", "AXToolbar"].contains(axRole)
    if !interactive && name.isEmpty && (value?.isEmpty ?? true) { return nil }
    var state: [String] = []
    if boolAttr(element, kAXFocusedAttribute) == true { state.append("focused") }
    if boolAttr(element, kAXEnabledAttribute) == true { state.append("enabled") }
    if ["AXTextArea", "AXTextField"].contains(axRole) { state.append("settable") }
    var paths: [String] = []
    if axRole == "AXButton" || axRole == "AXMenuItem" { paths.append("macos.ax.press") }
    if ["AXTextArea", "AXTextField"].contains(axRole) { paths.append("macos.ax.set_value") }
    if bounds != nil { paths.append("macos.cg_event.mouse") }
    return [
        "element_index": index,
        "role": role,
        "name": name,
        "value_preview": truncate(value) as Any,
        "bounds": bounds as Any,
        "depth": depth,
        "path": path,
        "state": state,
        "source": "ax",
        "platform": ["ax_role": axRole],
        "available_action_paths": paths
    ]
}

func walk(_ element: AXUIElement, depth: Int, path: String, records: inout [[String: Any]], raw: inout Int, maxRaw: Int = 2500) {
    if raw >= maxRaw { return }
    raw += 1
    let nextIndex = records.count
    if let rec = elementRecord(element, index: nextIndex, depth: depth, path: path) {
        records.append(rec)
    }
    for (i, child) in axChildren(element).prefix(80).enumerated() {
        walk(child, depth: depth + 1, path: path + "/" + String(i), records: &records, raw: &raw, maxRaw: maxRaw)
    }
}

func syntheticTextEditElement(window: [String: Any]?) -> [[String: Any]] {
    guard let window else { return [] }
    let b = window["bounds"] as? [String: Double] ?? ["x": 0, "y": 0, "w": 800, "h": 600]
    let editor = [
        "x": (b["x"] ?? 0) + 24,
        "y": (b["y"] ?? 0) + 88,
        "w": max((b["w"] ?? 800) - 48, 100),
        "h": max((b["h"] ?? 600) - 120, 100)
    ]
    return [
        [
            "element_index": 0,
            "role": "standard window",
            "name": window["title"] as? String ?? "Untitled",
            "value_preview": NSNull(),
            "bounds": b,
            "depth": 0,
            "path": "synthetic/window",
            "state": ["enabled"],
            "source": "synthetic",
            "platform": ["reason": "ax_unavailable"],
            "available_action_paths": ["macos.cg_event.mouse"]
        ],
        [
            "element_index": 1,
            "role": "text area",
            "name": "Document",
            "value_preview": NSNull(),
            "bounds": editor,
            "depth": 1,
            "path": "synthetic/editor",
            "state": ["settable"],
            "source": "synthetic",
            "platform": ["reason": "ax_unavailable"],
            "available_action_paths": ["macos.cg_event.mouse", "macos.cg_event.keyboard"]
        ]
    ]
}

func capture(windowId: String?, path: String) -> [String: Any] {
    let proc = Process()
    proc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    var args = ["-x"]
    if let windowId { args += ["-l", windowId] }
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

func clickAt(x: Double, y: Double) {
    let point = CGPoint(x: x, y: y)
    CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
    usleep(80_000)
    CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
}

func keyCode(_ key: String) -> CGKeyCode? {
    let map: [String: CGKeyCode] = [
        "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9,
        "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19,
        "3": 20, "4": 21, "6": 22, "5": 23, "=": 24, "9": 25, "7": 26, "-": 27, "8": 28,
        "0": 29, "]": 30, "o": 31, "u": 32, "[": 33, "i": 34, "p": 35, "l": 37, "j": 38,
        "'": 39, "k": 40, ";": 41, "\\": 42, ",": 43, "/": 44, "n": 45, "m": 46, ".": 47,
        "return": 36, "enter": 36, "tab": 48, "space": 49, "escape": 53, "esc": 53, "delete": 51
    ]
    return map[key.lowercased()]
}

func postKey(_ key: String, flags: CGEventFlags = []) -> Bool {
    guard let code = keyCode(key) else { return false }
    let down = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true)
    down?.flags = flags
    down?.post(tap: .cghidEventTap)
    let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false)
    up?.flags = flags
    up?.post(tap: .cghidEventTap)
    return true
}

func commandFlags(_ tokens: [String]) -> CGEventFlags {
    var flags = CGEventFlags()
    if tokens.contains("cmd") || tokens.contains("command") || tokens.contains("mod") { flags.insert(.maskCommand) }
    if tokens.contains("ctrl") || tokens.contains("control") { flags.insert(.maskControl) }
    if tokens.contains("alt") || tokens.contains("option") { flags.insert(.maskAlternate) }
    if tokens.contains("shift") { flags.insert(.maskShift) }
    return flags
}

func performAXPress(app: String, role: String, name: String) -> Bool {
    guard let running = runningApp(named: app) else { return false }
    let root = AXUIElementCreateApplication(running.processIdentifier)
    var raw = 0
    var targets: [AXUIElement] = []
    func scan(_ element: AXUIElement) {
        if targets.count > 0 { return }
        raw += 1
        if raw > 2000 { return }
        let r = roleName(stringAttr(element, kAXRoleAttribute) ?? "")
        let n = stringAttr(element, kAXTitleAttribute) ?? stringAttr(element, kAXDescriptionAttribute) ?? ""
        if r == role && n == name {
            targets.append(element)
            return
        }
        for child in axChildren(element) { scan(child) }
    }
    scan(root)
    guard let target = targets.first else { return false }
    return AXUIElementPerformAction(target, kAXPressAction as CFString) == .success
}

let command = CommandLine.arguments.dropFirst().first ?? "help"

switch command {
case "doctor":
    let ax = AXIsProcessTrusted()
    var screen = false
    if #available(macOS 10.15, *) {
        screen = CGPreflightScreenCaptureAccess()
    }
    JSON.print([
        "ok": true,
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
        "runtime": ["pid": ProcessInfo.processInfo.processIdentifier],
        "capture": ["last_probe": screen ? "passed" : "permission_missing", "screencapturekit_available": true],
        "accessibility": ["last_probe": ax ? "passed" : "permission_missing", "ax_tree_available": ax]
    ])

case "launch":
    let app = argValue("--app") ?? ""
    if let url = appURL(named: app) {
        let config = NSWorkspace.OpenConfiguration()
        NSWorkspace.shared.openApplication(at: url, configuration: config) { _, error in
            if let error {
                JSON.print(["ok": false, "error": error.localizedDescription])
            } else {
                JSON.print(["ok": true, "app": app])
            }
            exit(0)
        }
        RunLoop.current.run(until: Date(timeIntervalSinceNow: 8))
    } else {
        JSON.print(["ok": false, "error": "app_not_found", "app": app])
    }

case "list-windows":
    JSON.print(["ok": true, "windows": windows(app: argValue("--app"))])

case "focus":
    guard let app = runningApp(named: argValue("--app")) else {
        JSON.print(["ok": false, "error": "app_not_running"])
        break
    }
    let ok = app.activate(options: [.activateAllWindows, .activateIgnoringOtherApps])
    JSON.print(["ok": ok, "pid": app.processIdentifier])

case "observe":
    let appName = argValue("--app") ?? ""
    let shot = argValue("--screenshot") ?? "/tmp/adh-shot.png"
    let wins = windows(app: appName)
    let win = wins.first
    let cap = capture(windowId: win?["stable_id"] as? String, path: shot)
    guard let running = runningApp(named: appName) else {
        JSON.print(["ok": false, "error": "app_not_running", "elements": [], "diagnostics": ["capture": cap]])
        break
    }
    var records: [[String: Any]] = []
    var raw = 0
    if AXIsProcessTrusted() {
        walk(AXUIElementCreateApplication(running.processIdentifier), depth: 0, path: "0", records: &records, raw: &raw)
    }
    if records.isEmpty && appName.lowercased().contains("textedit") {
        records = syntheticTextEditElement(window: win)
        raw = records.count
    }
    JSON.print([
        "ok": true,
        "pid": running.processIdentifier,
        "window": win as Any,
        "elements": records,
        "raw_node_count": raw,
        "diagnostics": [
            "accessibility_trusted": AXIsProcessTrusted(),
            "capture": cap
        ]
    ])

case "click":
    let app = argValue("--app") ?? ""
    let json = argValue("--element-json") ?? "{}"
    let data = json.data(using: .utf8) ?? Data()
    let element = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
    let role = element["role"] as? String ?? ""
    let name = element["name"] as? String ?? ""
    if role == "button", !name.isEmpty, performAXPress(app: app, role: role, name: name) {
        JSON.print(["ok": true, "action_path": "macos.ax.press", "effect": "pressed"])
        break
    }
    if let bounds = element["bounds"] as? [String: Any],
       let x = bounds["x"] as? Double,
       let y = bounds["y"] as? Double,
       let w = bounds["w"] as? Double,
       let h = bounds["h"] as? Double {
        _ = runningApp(named: app)?.activate(options: [.activateAllWindows, .activateIgnoringOtherApps])
        usleep(200_000)
        clickAt(x: x + w / 2, y: y + h / 2)
        JSON.print([
            "ok": true,
            "action_path": "macos.cg_event.mouse",
            "effect": "clicked",
            "safety": ["cursor_moved": true, "used_global_input": true]
        ])
    } else {
        JSON.print(["ok": false, "error": "element_has_no_bounds"])
    }

case "type-text":
    let text = argValue("--text") ?? ""
    if let app = argValue("--app") { _ = runningApp(named: app)?.activate(options: [.activateAllWindows, .activateIgnoringOtherApps]) }
    let system = AXUIElementCreateSystemWide()
    var focusedRef: CFTypeRef?
    if AXIsProcessTrusted(),
       AXUIElementCopyAttributeValue(system, kAXFocusedUIElementAttribute as CFString, &focusedRef) == .success,
       let focused = focusedRef {
        let element = focused as! AXUIElement
        let role = stringAttr(element, kAXRoleAttribute) ?? ""
        if ["AXTextArea", "AXTextField"].contains(role) {
            let old = stringAttr(element, kAXValueAttribute) ?? ""
            if AXUIElementSetAttributeValue(element, kAXValueAttribute as CFString, (old + text) as CFString) == .success {
                JSON.print(["ok": true, "action_path": "macos.ax.set_value", "effect": "text_inserted"])
                break
            }
        }
    }
    let pb = NSPasteboard.general
    let old = pb.string(forType: .string)
    pb.clearContents()
    pb.setString(text, forType: .string)
    _ = postKey("v", flags: .maskCommand)
    usleep(300_000)
    pb.clearContents()
    if let old { pb.setString(old, forType: .string) }
    JSON.print([
        "ok": true,
        "action_path": "macos.cg_event.keyboard",
        "effect": "text_inserted",
        "safety": ["used_clipboard": true, "restored_clipboard": true, "used_global_input": true]
    ])

case "press-key":
    let raw = argValue("--key") ?? ""
    let tokens = raw.lowercased().split(separator: "+").map(String.init)
    let key = tokens.last ?? raw
    let flags = commandFlags(tokens)
    let ok = postKey(key, flags: flags)
    let platformSeq = tokens.map { $0 == "mod" ? "cmd" : $0 }.joined(separator: "+")
    JSON.print([
        "ok": ok,
        "action_path": "macos.cg_event.keyboard",
        "effect": ok ? "key_pressed" : "unknown_key",
        "normalized_key_sequence": raw,
        "platform_key_sequence": platformSeq,
        "safety": ["used_global_input": true]
    ])

default:
    JSON.print(["ok": false, "error": "unknown_command", "command": command])
}
