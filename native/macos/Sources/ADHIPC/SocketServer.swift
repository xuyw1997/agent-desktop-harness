import ADHCore
import ADHMacOSBackend
import Darwin
import Foundation

public final class SocketServer {
    private let socketPath: String
    private let backend: MacOSBackend
    private var serverFD: Int32 = -1

    public init(socketPath: String, backend: MacOSBackend) {
        self.socketPath = socketPath
        self.backend = backend
    }

    public func start() throws {
        try ADHPaths.ensureDirectories()
        unlink(socketPath)
        serverFD = socket(AF_UNIX, SOCK_STREAM, 0)
        guard serverFD >= 0 else {
            throw ADHError.socketFailed("socket() failed")
        }

        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let maxLen = MemoryLayout.size(ofValue: addr.sun_path)
        guard socketPath.utf8.count < maxLen else {
            throw ADHError.socketFailed("socket path too long: \(socketPath)")
        }
        _ = withUnsafeMutablePointer(to: &addr.sun_path) { ptr in
            socketPath.withCString { cstr in
                strncpy(UnsafeMutableRawPointer(ptr).assumingMemoryBound(to: CChar.self), cstr, maxLen)
            }
        }

        let bindResult = withUnsafePointer(to: &addr) { ptr -> Int32 in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sockaddrPtr in
                Darwin.bind(serverFD, sockaddrPtr, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard bindResult == 0 else {
            throw ADHError.socketFailed("bind() failed errno=\(errno)")
        }
        guard listen(serverFD, 16) == 0 else {
            throw ADHError.socketFailed("listen() failed errno=\(errno)")
        }
        chmod(socketPath, 0o600)

        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            self?.acceptLoop()
        }
    }

    private func acceptLoop() {
        while true {
            let client = accept(serverFD, nil, nil)
            if client < 0 {
                if errno == EINTR { continue }
                break
            }
            DispatchQueue.global(qos: .userInitiated).async { [weak self] in
                self?.handle(client: client)
            }
        }
    }

    private func handle(client fd: Int32) {
        defer { close(fd) }
        guard let line = readLine(fd: fd),
              let data = line.data(using: .utf8) else {
            write(fd: fd, response: ADHResponse.error(id: nil, code: "empty_request", message: "No request received."))
            return
        }
        do {
            let request = try JSONCodec.object(data)
            let id = request["id"] as? String
            guard let method = request["method"] as? String else {
                write(fd: fd, response: ADHResponse.error(id: id, code: "missing_method", message: "Request must include method."))
                return
            }
            let params = request["params"] as? [String: Any] ?? [:]
            if method == "shutdown" {
                write(fd: fd, response: ADHResponse.ok(id: id, result: ["ok": true]))
                exit(0)
            }
            let result = backend.handle(method: method, params: params)
            write(fd: fd, response: ADHResponse.ok(id: id, result: result))
        } catch {
            write(fd: fd, response: ADHResponse.error(id: nil, code: "invalid_json", message: "\(error)"))
        }
    }

    private func readLine(fd: Int32) -> String? {
        var bytes: [UInt8] = []
        var byte = UInt8(0)
        while true {
            let n = Darwin.read(fd, &byte, 1)
            if n == 0 { break }
            if n < 0 {
                if errno == EINTR { continue }
                return nil
            }
            if byte == 10 { break }
            bytes.append(byte)
            if bytes.count > 16 * 1024 * 1024 { return nil }
        }
        return String(bytes: bytes, encoding: .utf8)
    }

    private func write(fd: Int32, response: [String: Any]) {
        var data = (try? JSONCodec.data(response)) ?? Data("{\"ok\":false,\"error\":\"encode_failed\"}".utf8)
        data.append(0x0A)
        data.withUnsafeBytes { raw in
            guard let base = raw.baseAddress else { return }
            var sent = 0
            while sent < data.count {
                let n = Darwin.write(fd, base.advanced(by: sent), data.count - sent)
                if n <= 0 {
                    if errno == EINTR { continue }
                    break
                }
                sent += n
            }
        }
    }
}
