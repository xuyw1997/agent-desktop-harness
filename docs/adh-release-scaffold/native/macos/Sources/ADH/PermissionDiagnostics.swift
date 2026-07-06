import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

struct PermissionStatus: Codable {
    let accessibility: Bool
    let screenRecording: Bool
    let bundleIdentifier: String
    let bundlePath: String
    let stableInstallLocation: Bool
}

struct DoctorStatus: Codable {
    let platform: String
    let app: AppStatus
    let permissions: PermissionReport
    let ready: Bool
    let nextAction: String?
}

struct AppStatus: Codable {
    let bundleId: String
    let path: String
    let stableInstallLocation: Bool
}

struct PermissionReport: Codable {
    let accessibility: PermissionItem
    let screenRecording: PermissionItem
}

struct PermissionItem: Codable {
    let granted: Bool
    let runtimePreflight: Bool
}

struct PermissionRepairReport: Codable {
    let bundleId: String
    let bundlePath: String
    let dryRun: Bool
    let resets: [TCCResetResult]
}

struct TCCResetResult: Codable {
    let service: String
    let bundleId: String
    let command: [String]
    let exitCode: Int32?
    let stdout: String
    let stderr: String
    let succeeded: Bool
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
        bundlePath: bundlePath,
        stableInstallLocation: isStableInstallLocation(bundlePath)
    )
}

func currentDoctorStatus(promptAccessibility: Bool = false, requestScreen: Bool = false) -> DoctorStatus {
    let status = currentPermissionStatus(
        promptAccessibility: promptAccessibility,
        requestScreen: requestScreen
    )
    let ready = status.accessibility && status.screenRecording && status.stableInstallLocation
    let nextAction: String?
    if !status.stableInstallLocation {
        nextAction = "move_to_applications"
    } else if !status.accessibility {
        nextAction = "open_accessibility_settings"
    } else if !status.screenRecording {
        nextAction = "open_screen_recording_settings"
    } else {
        nextAction = nil
    }

    return DoctorStatus(
        platform: "macos",
        app: AppStatus(
            bundleId: status.bundleIdentifier,
            path: status.bundlePath,
            stableInstallLocation: status.stableInstallLocation
        ),
        permissions: PermissionReport(
            accessibility: PermissionItem(
                granted: status.accessibility,
                runtimePreflight: status.accessibility
            ),
            screenRecording: PermissionItem(
                granted: status.screenRecording,
                runtimePreflight: status.screenRecording
            )
        ),
        ready: ready,
        nextAction: nextAction
    )
}

func printJSON<T: Encodable>(_ value: T) throws {
    let encoder = JSONEncoder()
    encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
    let data = try encoder.encode(value)
    FileHandle.standardOutput.write(data)
    FileHandle.standardOutput.write(Data("\n".utf8))
}

func repairPermissionState(dryRun: Bool = false) -> PermissionRepairReport {
    let bundle = Bundle.main
    let bundleId = bundle.bundleIdentifier ?? "unknown"
    let bundlePath = bundle.bundlePath
    let services = ["Accessibility", "ScreenCapture"]
    let resets = services.map { service in
        resetTCCService(service, bundleId: bundleId, dryRun: dryRun)
    }

    return PermissionRepairReport(
        bundleId: bundleId,
        bundlePath: bundlePath,
        dryRun: dryRun,
        resets: resets
    )
}

private func resetTCCService(_ service: String, bundleId: String, dryRun: Bool) -> TCCResetResult {
    let command = ["/usr/bin/tccutil", "reset", service, bundleId]
    if dryRun {
        return TCCResetResult(
            service: service,
            bundleId: bundleId,
            command: command,
            exitCode: nil,
            stdout: "",
            stderr: "",
            succeeded: true
        )
    }

    let process = Process()
    process.executableURL = URL(fileURLWithPath: command[0])
    process.arguments = Array(command.dropFirst())

    let stdout = Pipe()
    let stderr = Pipe()
    process.standardOutput = stdout
    process.standardError = stderr

    do {
        try process.run()
        process.waitUntilExit()
    } catch {
        return TCCResetResult(
            service: service,
            bundleId: bundleId,
            command: command,
            exitCode: nil,
            stdout: "",
            stderr: "\(error)",
            succeeded: false
        )
    }

    let stdoutText = String(data: stdout.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
    let stderrText = String(data: stderr.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""

    return TCCResetResult(
        service: service,
        bundleId: bundleId,
        command: command,
        exitCode: process.terminationStatus,
        stdout: stdoutText.trimmingCharacters(in: .whitespacesAndNewlines),
        stderr: stderrText.trimmingCharacters(in: .whitespacesAndNewlines),
        succeeded: process.terminationStatus == 0
    )
}

private func isStableInstallLocation(_ bundlePath: String) -> Bool {
    let expanded = NSString(string: bundlePath).expandingTildeInPath
    return expanded == "/Applications/ADH.app"
        || expanded == "\(NSHomeDirectory())/Applications/ADH.app"
}
