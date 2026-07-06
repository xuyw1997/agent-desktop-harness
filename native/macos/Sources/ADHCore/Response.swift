import Foundation

public enum ADHResponse {
    public static func ok(id: String?, result: [String: Any]) -> [String: Any] {
        [
            "id": id as Any,
            "ok": true,
            "protocol_version": ADHProtocol.version,
            "result": result
        ]
    }

    public static func error(id: String?, code: String, message: String) -> [String: Any] {
        [
            "id": id as Any,
            "ok": false,
            "protocol_version": ADHProtocol.version,
            "error": [
                "code": code,
                "message": message
            ]
        ]
    }
}
