import AppKit
import Foundation

let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
    ?? Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String
    ?? "0.0.0-dev"
let args = Array(CommandLine.arguments.dropFirst())

func usage() {
    print("""
    ADH \(version)

    Usage:
      adh --version
      adh doctor [--json]
      adh grant [--status --json]
      adh grant --repair [--json] [--dry-run]
      adh grant [--onboarding]
      adh grant [--open accessibility|screen-recording]
    """)
}

func openSettings(_ target: String) {
    let urlString: String
    switch target {
    case "accessibility":
        urlString = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
    case "screen-recording":
        urlString = "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
    default:
        urlString = "x-apple.systempreferences:com.apple.preference.security"
    }

    if let url = URL(string: urlString) {
        NSWorkspace.shared.open(url)
    }
}

do {
    if args.isEmpty {
        usage()
        exit(0)
    }

    if args.contains("--version") || args.contains("-v") {
        print(version)
        exit(0)
    }

    if args.first == "doctor" {
        let status = currentDoctorStatus()
        if args.contains("--json") {
            try printJSON(status)
        } else if status.ready {
            print("ADH is ready.")
        } else {
            print("ADH is not ready. Next action: \(status.nextAction ?? "unknown")")
        }
        exit(status.ready ? 0 : 2)
    }

    if args.first == "grant" {
        if args.contains("--repair") {
            let dryRun = args.contains("--dry-run")
            let report = repairPermissionState(dryRun: dryRun)
            if args.contains("--json") {
                try printJSON(report)
            } else {
                print("ADH permission repair for \(report.bundleId)")
                for reset in report.resets {
                    let status = reset.succeeded ? "ok" : "failed"
                    print("- \(reset.service): \(status)")
                    if !reset.stderr.isEmpty {
                        print("  \(reset.stderr)")
                    }
                }
                if !dryRun {
                    print("Opening Accessibility settings. Re-enable ADH, then run `adh grant` again for Screen Recording.")
                    openSettings("accessibility")
                }
            }
            exit(report.resets.allSatisfy(\.succeeded) ? 0 : 2)
        }

        if args.contains("--status") {
            try printJSON(currentDoctorStatus())
            exit(0)
        }

        if let openIndex = args.firstIndex(of: "--open"), args.indices.contains(openIndex + 1) {
            openSettings(args[openIndex + 1])
            exit(0)
        }

        if args.contains("--onboarding") || args.count == 1 {
            runPermissionOnboarding()
            exit(0)
        }

        _ = currentPermissionStatus(promptAccessibility: true, requestScreen: true)
        let status = currentDoctorStatus()
        if !status.permissions.accessibility.granted {
            openSettings("accessibility")
        } else if !status.permissions.screenRecording.granted {
            openSettings("screen-recording")
        }
        try printJSON(status)
        exit(status.ready ? 0 : 2)
    }

    usage()
    exit(64)
} catch {
    fputs("ADH error: \(error)\n", stderr)
    exit(1)
}
