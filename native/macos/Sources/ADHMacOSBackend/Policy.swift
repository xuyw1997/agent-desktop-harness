import AppKit
import Foundation

public enum SensitiveAppPolicy {
    private static let blockedNames = [
        "keychain access",
        "passwords"
    ]

    private static let blockedBundleIDs = [
        "com.apple.keychainaccess",
        "com.apple.passwords"
    ]

    public static func denial(for app: String) -> [String: Any]? {
        let normalized = app.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard blockedNames.contains(normalized) || blockedBundleIDs.contains(normalized) else {
            return nil
        }
        let message = "policy_denied: \"\(app)\" is blocked by the default sensitive app policy."
        return denialPayload(app: app, message: message)
    }

    public static func denial(forRunning app: NSRunningApplication?) -> [String: Any]? {
        guard let app else { return nil }
        if let bundleID = app.bundleIdentifier?.lowercased(), blockedBundleIDs.contains(bundleID) {
            return denialPayload(app: app.localizedName ?? bundleID, message: "policy_denied: frontmost sensitive app is blocked.")
        }
        if let name = app.localizedName?.lowercased(), blockedNames.contains(name) {
            return denialPayload(app: app.localizedName ?? name, message: "policy_denied: frontmost sensitive app is blocked.")
        }
        return nil
    }

    private static func denialPayload(app: String, message: String) -> [String: Any] {
        return [
            "ok": false,
            "allowed": false,
            "error": "policy_denied",
            "deny_reason": "sensitive_app",
            "elements": [],
            "raw_node_count": 0,
            "diagnostics": [
                "error": "policy_denied",
                "deny_reason": "sensitive_app",
                "app": app,
                "message": message,
                "runtime": "ADH.app"
            ]
        ]
    }
}
