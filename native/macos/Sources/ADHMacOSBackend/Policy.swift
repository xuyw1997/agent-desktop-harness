import Foundation

public enum SensitiveAppPolicy {
    private static let blockedNames = [
        "keychain access"
    ]

    public static func denial(for app: String) -> [String: Any]? {
        guard blockedNames.contains(app.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()) else {
            return nil
        }
        let message = "policy_denied: \"\(app)\" is blocked by the default sensitive app policy."
        return [
            "ok": true,
            "elements": [],
            "raw_node_count": 0,
            "diagnostics": [
                "error": "policy_denied",
                "deny_reason": "sensitive_app",
                "message": message,
                "runtime": "ADH.app"
            ]
        ]
    }
}
