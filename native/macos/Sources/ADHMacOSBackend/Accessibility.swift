import ApplicationServices
import Foundation

public enum AXSupport {
    public static func stringAttr(_ element: AXUIElement, _ attr: String) -> String? {
        var value: CFTypeRef?
        if AXUIElementCopyAttributeValue(element, attr as CFString, &value) == .success {
            if let s = value as? String { return s }
            if let n = value as? NSNumber { return n.stringValue }
        }
        return nil
    }

    public static func boolAttr(_ element: AXUIElement, _ attr: String) -> Bool? {
        var value: CFTypeRef?
        if AXUIElementCopyAttributeValue(element, attr as CFString, &value) == .success {
            return (value as? NSNumber)?.boolValue
        }
        return nil
    }

    public static func children(_ element: AXUIElement) -> [AXUIElement] {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, kAXChildrenAttribute as CFString, &value) == .success,
              let children = value as? [AXUIElement] else {
            return []
        }
        return children
    }

    public static func frame(_ element: AXUIElement) -> [String: Double]? {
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

    public static func roleName(_ axRole: String) -> String {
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

    public static func truncate(_ value: String?, _ limit: Int = 120) -> String? {
        guard let value, !value.isEmpty else { return nil }
        if value.count <= limit { return value }
        return String(value.prefix(limit)) + "..."
    }

    public static func elementRecord(_ element: AXUIElement, index: Int, depth: Int, path: String) -> [String: Any]? {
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
            "value_preview": truncate(value) ?? NSNull(),
            "bounds": bounds ?? NSNull(),
            "depth": depth,
            "path": path,
            "state": state,
            "source": "ax",
            "platform": ["ax_role": axRole],
            "available_action_paths": paths
        ]
    }

    public static func walk(_ element: AXUIElement, depth: Int, path: String, records: inout [[String: Any]], raw: inout Int, maxRaw: Int = 2500) {
        if raw >= maxRaw { return }
        raw += 1
        let nextIndex = records.count
        if let rec = elementRecord(element, index: nextIndex, depth: depth, path: path) {
            records.append(rec)
        }
        for (i, child) in children(element).prefix(80).enumerated() {
            walk(child, depth: depth + 1, path: path + "/" + String(i), records: &records, raw: &raw, maxRaw: maxRaw)
        }
    }

    public static func syntheticTextEditElement(window: [String: Any]?) -> [[String: Any]] {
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
}
