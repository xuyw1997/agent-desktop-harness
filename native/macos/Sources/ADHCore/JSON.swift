import Foundation

public enum JSONCodec {
    public static func data(_ value: Any) throws -> Data {
        try JSONSerialization.data(withJSONObject: value, options: [.sortedKeys])
    }

    public static func pretty(_ value: Any) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: value, options: [.prettyPrinted, .sortedKeys]),
              let text = String(data: data, encoding: .utf8) else {
            return "{\"ok\":false,\"error\":\"json_encode_failed\"}"
        }
        return text
    }

    public static func object(_ data: Data) throws -> [String: Any] {
        guard let object = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw ADHError.invalidJSON
        }
        return object
    }
}

public enum ADHError: Error {
    case invalidJSON
    case missingMethod
    case unknownMethod(String)
    case invalidParams(String)
    case socketFailed(String)
}

public struct ADHProtocol {
    public static let version = "dev-socket-1"
}
