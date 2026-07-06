import AppKit
import Foundation

final class PermissionOnboardingController: NSObject, NSApplicationDelegate {
    private var window: NSWindow!
    private let accessibilityStatus = NSTextField(labelWithString: "Accessibility: Checking...")
    private let screenStatus = NSTextField(labelWithString: "Screen Recording: Checking...")
    private let installStatus = NSTextField(labelWithString: "Install Location: Checking...")
    private let nextAction = NSTextField(labelWithString: "")
    private var timer: Timer?

    func applicationDidFinishLaunching(_ notification: Notification) {
        buildWindow()
        refreshStatus()
        timer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
            self?.refreshStatus()
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        timer?.invalidate()
    }

    private func buildWindow() {
        let content = NSStackView()
        content.orientation = .vertical
        content.alignment = .leading
        content.spacing = 14
        content.edgeInsets = NSEdgeInsets(top: 22, left: 24, bottom: 22, right: 24)

        let title = NSTextField(labelWithString: "ADH Permissions")
        title.font = .boldSystemFont(ofSize: 20)

        let subtitle = NSTextField(labelWithString: "Grant ADH.app Accessibility and Screen Recording before the first GUI task.")
        subtitle.font = .systemFont(ofSize: 13)
        subtitle.textColor = .secondaryLabelColor
        subtitle.lineBreakMode = .byWordWrapping
        subtitle.maximumNumberOfLines = 2

        nextAction.font = .systemFont(ofSize: 13)
        nextAction.textColor = .secondaryLabelColor

        let buttons = NSStackView()
        buttons.orientation = .horizontal
        buttons.spacing = 10
        buttons.addArrangedSubview(button("Open Accessibility", action: #selector(openAccessibility)))
        buttons.addArrangedSubview(button("Open Screen Recording", action: #selector(openScreenRecording)))
        buttons.addArrangedSubview(button("Done", action: #selector(done)))

        for view in [title, subtitle, accessibilityStatus, screenStatus, installStatus, nextAction, buttons] {
            content.addArrangedSubview(view)
        }

        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 560, height: 260),
            styleMask: [.titled, .closable, .miniaturizable],
            backing: .buffered,
            defer: false
        )
        window.title = "ADH Permissions"
        window.center()
        window.contentView = content
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    private func button(_ title: String, action: Selector) -> NSButton {
        let button = NSButton(title: title, target: self, action: action)
        button.bezelStyle = .rounded
        return button
    }

    private func refreshStatus() {
        let status = currentDoctorStatus()
        accessibilityStatus.stringValue = status.permissions.accessibility.granted
            ? "Accessibility: Granted"
            : "Accessibility: Missing"
        screenStatus.stringValue = status.permissions.screenRecording.granted
            ? "Screen Recording: Granted"
            : "Screen Recording: Missing"
        installStatus.stringValue = status.app.stableInstallLocation
            ? "Install Location: Stable"
            : "Install Location: Needs move to /Applications or ~/Applications"

        if status.ready {
            nextAction.stringValue = "ADH is ready. You can close this window."
            timer?.invalidate()
        } else {
            nextAction.stringValue = "Next action: \(status.nextAction ?? "unknown")"
        }
    }

    @objc private func openAccessibility() {
        openSettings("accessibility")
        _ = currentPermissionStatus(promptAccessibility: true, requestScreen: false)
    }

    @objc private func openScreenRecording() {
        openSettings("screen-recording")
        _ = currentPermissionStatus(promptAccessibility: false, requestScreen: true)
    }

    @objc private func done() {
        NSApp.terminate(nil)
    }
}

func runPermissionOnboarding() {
    let app = NSApplication.shared
    let delegate = PermissionOnboardingController()
    app.delegate = delegate
    app.setActivationPolicy(.regular)
    app.run()
}
