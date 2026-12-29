// SPDX-License-Identifier: Apache-2.0
import AppKit
import Darwin

#if !AIRK_INSTALLER_SNAPSHOTS
final class InstallerController: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private enum Activity: Equatable { case idle, locating, reviewing, applying }

    private let version: String
    private let digest: String
    private var window: NSWindow?
    private var selected: InstallerDisk?
    private var page = InstallerPage.chooseDisk
    private var activity = Activity.idle
    private var cancelled = false
    private var attemptedSetup = false
    private var cancellation: ReviewCancellation?
    private var closeAfterCheck = false
    private var quitAfterCheck = false
    private var details = false
    private var terminal = false
    private var managementFailed = false
    private var settingsAccepted = false
    private var feedback = ""
    private let icon = Bundle.main.url(forResource: "AIRK", withExtension: "png").flatMap { NSImage(contentsOf: $0) }

    init(version: String, digest: String) {
        self.version = version
        self.digest = digest
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: NSSize(width: InstallerView.width, height: 300)),
                              styleMask: [.titled, .closable, .miniaturizable],
                              backing: .buffered, defer: false)
        self.window = window
        window.title = "Install AIRK"
        window.delegate = self
        window.isReleasedWhenClosed = false
        installMenu()
        show(.checking("Checking AIRK \(version)…"))
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApplication.shared.activate(ignoringOtherApps: true)
        findDisk()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if activity == .applying { return .terminateCancel }
        if activity == .reviewing {
            quitAfterCheck = true
            cancel()
            return .terminateLater
        }
        return .terminateNow
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if activity == .applying { return false }
        if activity == .reviewing {
            closeAfterCheck = true
            cancel()
            return false
        }
        return true
    }

    private func installMenu() {
        let menu = NSMenu()
        let app = NSMenuItem()
        menu.addItem(app)
        app.submenu = NSMenu()
        app.submenu?.addItem(withTitle: "Quit Install AIRK", action: #selector(NSApplication.terminate(_:)),
                             keyEquivalent: "q")
        let edit = NSMenuItem()
        menu.addItem(edit)
        edit.submenu = NSMenu(title: "Edit")
        edit.submenu?.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.submenu?.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        NSApplication.shared.mainMenu = menu
    }

    private func show(_ page: InstallerPage) {
        self.page = page
        details = false
        terminal = false
        managementFailed = false
        settingsAccepted = false
        feedback = ""
        render()
    }

    private func render() {
        guard let window else { return }
        let maximum = min(690, (window.screen?.visibleFrame.height ?? 800) - 70)
        let view = InstallerView(page: page, details: details, terminal: terminal, feedback: feedback,
                                 managementFailed: managementFailed, settingsAccepted: settingsAccepted,
                                 icon: icon, maximumHeight: maximum) { [weak self] in
            self?.handle($0)
        }.make()
        let top = NSPoint(x: window.frame.minX, y: window.frame.maxY)
        window.contentView = view
        window.setContentSize(view.frame.size)
        window.setFrameTopLeftPoint(top)
    }

    private func handle(_ control: InstallerControl) {
        switch control {
        case .cancel: cancel()
        case .close:
            window?.performClose(nil)
        case .chooseDisk: chooseDisk()
        case .checkAgain:
            guard activity == .idle else { return }
            if let selected { runReview(selected) } else { findDisk() }
        case .approve:
            if activity == .idle, case .review(let review) = page, let selected,
               review.canApprove(acceptsNewSettings: settingsAccepted) {
                apply(review, from: selected, acceptsNewSettings: settingsAccepted)
            }
        case .restoreFolders:
            if activity == .idle, case .notice(.settingsInterrupted, _, _) = page, let selected {
                restoreSettings(from: selected)
            }
        case .toggleSettingsAgreement:
            if activity == .idle, case .review(let review) = page, review.action == .newSettings {
                settingsAccepted.toggle()
                render()
            }
        case .management:
            if case .finished(let result) = page { openManagement(result.installed) }
        case .details:
            details.toggle()
            render()
        case .terminal:
            terminal.toggle()
            render()
        case .copyDetails:
            copy(page.detailText, command: false)
        case .copy(let command): copy(command, command: true)
        }
    }

    private func copy(_ text: String, command: Bool) {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        if pasteboard.setString(text, forType: .string) {
            feedback = command ? "Command copied." : "Details copied."
        } else {
            feedback = command ? "Couldn’t copy. Select the command and press Command-C." :
                "Couldn’t copy. Select the details and press Command-C."
        }
        render()
        if let window {
            NSAccessibility.post(element: window, notification: .announcementRequested,
                                 userInfo: [.announcement: feedback, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        }
    }

    private func cancel() {
        guard activity != .applying else { return }
        cancelled = true
        cancellation?.stop()
        show(InstallerDecision.couldNotStart(InstallerProblem(code: "review_cancelled"), afterAttempt: attemptedSetup))
    }

    private func finishCheck() -> Bool {
        activity = .idle
        cancellation = nil
        if quitAfterCheck {
            NSApplication.shared.reply(toApplicationShouldTerminate: true)
            return false
        }
        if closeAfterCheck {
            window?.performClose(nil)
            return false
        }
        return !cancelled
    }

    private func findDisk() {
        cancelled = false
        activity = .locating
        let bundle = Bundle.main.bundleURL
        let digest = self.digest
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let disk = InstallerDisk.locate(near: bundle, digest: digest)
            DispatchQueue.main.async {
                guard let self, self.finishCheck() else { return }
                if let disk { self.runReview(disk) } else { self.show(.chooseDisk) }
            }
        }
    }

    private func chooseDisk() {
        guard activity == .idle, let window else { return }
        let picker = NSOpenPanel()
        picker.canChooseDirectories = true
        picker.canChooseFiles = false
        picker.allowsMultipleSelection = false
        picker.prompt = "Choose"
        picker.directoryURL = URL(fileURLWithPath: "/Volumes", isDirectory: true)
        picker.beginSheetModal(for: window) { [weak self] result in
            if result == .OK, let self, let url = picker.url {
                self.runReview(InstallerDisk(root: url, digest: self.digest))
            }
        }
    }

    private func runReview(_ disk: InstallerDisk) {
        selected = disk
        activity = .reviewing
        cancelled = false
        let cancellation = ReviewCancellation()
        self.cancellation = cancellation
        show(.checking("Checking this Mac…"))
        let bridge = InstallerBridge(disk: disk, version: version)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let outcome = Result { try bridge.review(cancellation: cancellation) }
            DispatchQueue.main.async {
                guard let self, self.finishCheck() else { return }
                self.showDecision(outcome, after: nil, from: disk)
            }
        }
    }

    private func apply(_ review: Review, from disk: InstallerDisk, acceptsNewSettings: Bool) {
        activity = .applying
        show(.applying(review.action))
        let bridge = InstallerBridge(disk: disk, version: version)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let outcome = Result { try bridge.apply(review, acceptsNewSettings: acceptsNewSettings) }
            DispatchQueue.main.async {
                guard let self else { return }
                self.activity = .idle
                self.showDecision(outcome, after: review, from: disk)
            }
        }
    }

    private func restoreSettings(from disk: InstallerDisk) {
        activity = .applying
        attemptedSetup = true
        show(.restoring)
        let bridge = InstallerBridge(disk: disk, version: version)
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let outcome = Result { try bridge.restoreSettings() }
            DispatchQueue.main.async {
                guard let self else { return }
                self.activity = .idle
                switch InstallerDecision.afterRestore(outcome) {
                case .show(let page): self.show(page)
                case .reviewAgain: self.runReview(disk)
                }
            }
        }
    }

    private func showDecision(_ run: Result<Invocation, Error>, after review: Review?, from disk: InstallerDisk) {
        switch run {
        case .failure(let error):
            show(InstallerDecision.couldNotStart(error, afterAttempt: attemptedSetup))
        case .success(let invocation):
            attemptedSetup = attemptedSetup || review != nil
            switch InstallerDecision.assess(invocation, version: version, after: review) {
            case .show(let page): show(page)
            case .reviewAgain: runReview(disk)
            }
        }
    }

    private func openManagement(_ installed: Installed) {
        let program = Process()
        let cli = URL(fileURLWithPath: installed.cli)
        var info = stat()
        guard validPath(installed.cli), lstat(installed.cli, &info) == 0,
              info.st_mode & S_IFMT == S_IFREG, info.st_uid == geteuid(),
              FileManager.default.isExecutableFile(atPath: installed.cli) else {
            showManagementFailure()
            return
        }
        program.executableURL = cli
        program.arguments = ["open"]
        program.environment = ["HOME": NSHomeDirectory(), "PATH": "/usr/bin:/bin:/usr/sbin:/sbin"]
        program.standardInput = FileHandle.nullDevice
        program.standardOutput = FileHandle.nullDevice
        program.standardError = FileHandle.nullDevice
        program.terminationHandler = { [weak self] child in
            guard child.terminationStatus != 0 else { return }
            DispatchQueue.main.async {
                self?.showManagementFailure()
            }
        }
        do { try program.run() }
        catch { showManagementFailure() }
    }

    private func showManagementFailure() {
        guard case .finished = page else { return }
        managementFailed = true
        terminal = true
        render()
    }

}
#endif

private func detail(_ error: Error) -> String {
    (error as? InstallerProblem)?.code ?? error.localizedDescription
}

let arguments = Array(CommandLine.arguments.dropFirst())
#if AIRK_INSTALLER_SNAPSHOTS
guard arguments.count == 2, arguments.first == "--render-states" else { exit(64) }
do {
    try renderInstallerStates(to: URL(fileURLWithPath: arguments[1], isDirectory: true))
} catch {
    FileHandle.standardError.write(Data("\(detail(error))\n".utf8))
    exit(1)
}
#else
guard arguments.isEmpty,
      let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
      let resource = Bundle.main.url(forResource: "script", withExtension: "sha256"),
      let contents = try? String(contentsOf: resource, encoding: .utf8) else { exit(64) }
let digest = contents.trimmingCharacters(in: .whitespacesAndNewlines)
guard isHex(digest, count: 64) else { exit(65) }

let app = NSApplication.shared
let controller = InstallerController(version: version, digest: digest)
app.delegate = controller
app.setActivationPolicy(.regular)
app.run()
#endif
