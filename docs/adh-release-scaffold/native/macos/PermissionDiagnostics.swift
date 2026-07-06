import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

struct PermissionStatus: Codable {
    let accessibility: Bool
    let screenRecording: Bool
    let bundleIdentifier: String
    let bundlePath: String
}

func currentPermissionStatus(
    promptAccessibility: Bool = false,
    requestScreen: Bool = false
) -> PermissionStatus {
    let bundle = Bundle.main
    let bundleId = bundle.bundleIdentifier ?? "unknown"
    let bundlePath = bundle.bundlePath

    let axOptions: NSDictionary = [
        kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: promptAccessibility
    ]
    let accessibility = AXIsProcessTrustedWithOptions(axOptions)

    let screenRecording: Bool
    if requestScreen {
        screenRecording = CGRequestScreenCaptureAccess()
    } else {
        screenRecording = CGPreflightScreenCaptureAccess()
    }

    return PermissionStatus(
        accessibility: accessibility,
        screenRecording: screenRecording,
        bundleIdentifier: bundleId,
        bundlePath: bundlePath
    )
}

func printPermissionStatusJSON(promptAccessibility: Bool, requestScreen: Bool) throws {
    let status = currentPermissionStatus(
        promptAccessibility: promptAccessibility,
        requestScreen: requestScreen
    )
    let data = try JSONEncoder().encode(status)
    FileHandle.standardOutput.write(data)
    FileHandle.standardOutput.write(Data("\n".utf8))
}

