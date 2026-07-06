import AppKit
import ApplicationServices
import Foundation

public enum InputBackend {
    public static func clickAt(x: Double, y: Double) {
        let point = CGPoint(x: x, y: y)
        CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
        usleep(80_000)
        CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
    }

    public static func keyCode(_ key: String) -> CGKeyCode? {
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

    public static func postKey(_ key: String, flags: CGEventFlags = []) -> Bool {
        guard let code = keyCode(key) else { return false }
        let down = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: true)
        down?.flags = flags
        down?.post(tap: .cghidEventTap)
        let up = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: false)
        up?.flags = flags
        up?.post(tap: .cghidEventTap)
        return true
    }

    public static func commandFlags(_ tokens: [String]) -> CGEventFlags {
        var flags = CGEventFlags()
        if tokens.contains("cmd") || tokens.contains("command") || tokens.contains("mod") { flags.insert(.maskCommand) }
        if tokens.contains("ctrl") || tokens.contains("control") { flags.insert(.maskControl) }
        if tokens.contains("alt") || tokens.contains("option") { flags.insert(.maskAlternate) }
        if tokens.contains("shift") { flags.insert(.maskShift) }
        return flags
    }

    public static func pressKey(_ raw: String) -> [String: Any] {
        let tokens = raw.lowercased().split(separator: "+").map(String.init)
        let key = tokens.last ?? raw
        let ok = postKey(key, flags: commandFlags(tokens))
        let platformSeq = tokens.map { $0 == "mod" ? "cmd" : $0 }.joined(separator: "+")
        return [
            "ok": ok,
            "action_path": "macos.cg_event.keyboard",
            "effect": ok ? "key_pressed" : "unknown_key",
            "normalized_key_sequence": raw,
            "platform_key_sequence": platformSeq,
            "safety": ["used_global_input": true]
        ]
    }
}
