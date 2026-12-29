// SPDX-License-Identifier: Apache-2.0
#if AIRK_INSTALLER_SNAPSHOTS || AIRK_INSTALLER_VIEW_TESTS
// From the Neo's successful 1.10.2 update, 1.10.3 repair and 1.9.0 replacement.
// The account and private operation identities here are examples.
enum InstallerReceiptFixtures {
    static let home = "/Users/Example"
    static let base = home + "/Library/Application Support/AIRK"
    static let warning = "\(home)/.airk-setup-recovery.Example01 (221741822 bytes): Setup could not verify that this setup finished. Keep this folder if you still need to continue that setup. If you do not, you can delete it when no AIRK setup or removal is running. (matching finished operation request missing)"
    static let replacementWarning = "\(home)/.airk-setup-recovery.Example02 (614467646 bytes): Setup could not verify that this setup finished. Keep this folder if you still need to continue that setup. If you do not, you can delete it when no AIRK setup or removal is running. (matching finished operation request missing)"
    static let startupWarning = "AIRK sign-in startup: not verified: setup replaced the AIRK app and did not check its sign-in registration. If AIRK should start at sign-in, check it in System Settings > General > Login Items & Extensions"
    static let interrupted = "If setup is interrupted, run the same installer again or finish the original operation with:"
    static let unfinished = "Setup is not finished. To finish it, run:"
    static let interruptedStart = "AIRK cannot start again until setup is finished. To finish it, run:"
    static let failedStart = "service_not_healthy: service_not_healthy: start request folder: unsafe native runtime ancestor"
    static let settingsReviewDigest = String(repeating: "ab", count: 32)
    static let savedSettings = "\(base)/trim/example/state/service.previous-8a7a3bb0984c"
    static let savedIndexes = "\(base)/trim/example/data/indexes.previous-31f9c75b1774"
    static let settingsPlan = """
    The AIRK settings database is damaged. Setup will start with new settings.
    Setup keeps the earlier folders under these new names:
      Settings: \(savedSettings)
      Indexes: \(savedIndexes)
    After Setup, add your folders again in AIRK Management. The earlier folders use disk space until you delete them.
    """
    static let removalIntro = "From the folder containing Install AIRK.command in the current signed AIRK disk image, run:"
    static let removalCommand = "'./Install AIRK.command' --resume '/Users/Example/.airk-setup-recovery.Example03/operation-request.json'"

    static func operation(_ action: SetupAction) -> String {
        let key: String
        switch action {
        case .upgrade: key = "d18e9ef6ac6bd5389a9a434dd39ea407"
        case .repair: key = "b72f2f4a49eaf16c4a4d1a72317a0c16"
        default: key = "8f83cc766f3c006cbecf8f6dc9137d45"
        }
        let program = base + (action == .replace ? "/Café's AIRK" : "/program")
        return program + "/.airk-replacement-" + key
    }

    static func recovery(_ action: SetupAction) -> String {
        let root = operation(action)
        let quoted = "'" + root.replacingOccurrences(of: "'", with: "'\"'\"'")
        return "\(quoted)/payload/AIRK.app/Contents/MacOS/airksvc' __airk_role setup --operation \(quoted)/operation-request.json'"
    }

    static func errors(_ action: SetupAction) -> String {
        let command = recovery(action)
        let preparation = "\(interrupted)\n\(command)\n"
        if action != .replace { return preparation + preparation + warning }
        let report = """
        Files kept in place and other setup observations
          - Other setup observations in the report: 1.
        Summary only. Full details: \(home)/.airk-setup-recovery.Example04/operation-1/leftovers.txt

        """
        let signIn = "\(startupWarning)\n  restarts_old_service: false\n"
        return preparation + preparation + report + report + signIn + signIn + replacementWarning
    }
}
#endif

#if AIRK_INSTALLER_SNAPSHOTS
import AppKit
import Darwin

func renderInstallerStates(to directory: URL) throws {
    var info = stat()
    guard lstat(directory.path, &info) == 0, info.st_mode & S_IFMT == S_IFDIR,
          info.st_uid == geteuid(), info.st_mode & 0o022 == 0,
          try FileManager.default.contentsOfDirectory(atPath: directory.path).isEmpty else {
        throw InstallerProblem(code: "airk_installer_snapshot_directory_unavailable")
    }
    guard let icon = NSImage(contentsOfFile: "packages/vscode/images/icon.png") else {
        throw InstallerProblem(code: "snapshot_icon_unavailable")
    }

    _ = NSApplication.shared
    let states = try scenes()
    for (style, name) in [(NSAppearance.Name.aqua, "light"), (.darkAqua, "dark")] {
        guard let appearance = NSAppearance(named: style) else {
            throw InstallerProblem(code: "snapshot_appearance_unavailable")
        }
        for scene in states {
            var data: Data?
            appearance.performAsCurrentDrawingAppearance {
                let view = InstallerView(page: scene.page, details: scene.details, terminal: scene.terminal,
                                         feedback: scene.feedback, managementFailed: scene.managementFailed,
                                         settingsAccepted: scene.settingsAccepted, textScale: scene.textScale,
                                         icon: icon, home: "/Users/Example",
                                         snapshotTerminalLines: scene.terminalLines) { _ in }.make()
                let window = NSWindow(contentRect: view.bounds, styleMask: [.titled, .closable],
                                      backing: .buffered, defer: true)
                window.appearance = appearance
                window.contentView = view
                view.layoutSubtreeIfNeeded()
                guard let image = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
                view.cacheDisplay(in: view.bounds, to: image)
                data = image.representation(using: .png, properties: [:])
            }
            guard let data else { throw InstallerProblem(code: "snapshot_render_failed") }
            try data.write(to: directory.appendingPathComponent("\(scene.name)-\(name).png"),
                           options: .withoutOverwriting)
        }
    }
}

private struct Scene {
    let name: String
    let page: InstallerPage
    var details = false
    var settingsAccepted = false
    var terminal = false
    var feedback = ""
    var managementFailed = false
    var textScale: CGFloat = 1
    var terminalLines: [TerminalLine]? = nil
}

private func scenes() throws -> [Scene] {
    let version = "1.10.4"
    let home = "/Users/Example"
    let base = home + "/Library/Application Support/AIRK"
    let program = base + "/program"
    let link = home + "/.local/bin/airk"
    let allocation = "00112233445566778899aabbccddeeff"
    let nextAllocation = "ffeeddccbbaa99887766554433221100"
    let stored: [String: String] = [
        "program": program, "data": base + "/trim/\(allocation)/state-3/data/indexes",
        "state": base + "/trim/\(allocation)/state-3/state/service",
        "cache": home + "/Library/Caches/AIRK/trim/\(allocation)/state-3/cache/service",
        "logs": home + "/Library/Logs/AIRK/trim/\(allocation)/state-3/logs/service"
    ]
    let quoted = shellQuote(link)
    let terminal = """
    Keep this window open until you have copied the lines below.
    Open Terminal. If it's already open, press Command-N. Copy one line at a time, paste it into the new window and press Return.
      \(quoted) service status
    If the service is stopped, run this line to start it.
      \(quoted) service start
    Open AIRK Management to add or review your folders.
      \(quoted) open
    After indexing, go to your folder in Terminal and open Workbench.
    For example, type cd "$HOME/Documents" if you indexed Documents.
      \(quoted) open workbench

    In a new Terminal window you can also type just airk.
    For more help, see GUIDE.txt on the AIRK disk image.
    For VS Code, add the AIRK extension. It reuses this installation.
    """
    let terminalRows = terminal.split(separator: "\n").map { value in
        let line = String(value)
        if line.hasPrefix("  ") {
            let command = String(line.dropFirst(2))
            return TerminalLine(text: command, copy: command)
        }
        return TerminalLine(text: line)
    }
    // From the native review and completion receipts, with fictitious paths and
    // the version shown by this candidate. Replacement follows the native
    // predecessor-preservation wording.
    let reviewSummary: [SetupAction: String] = [
        .install: "No earlier AIRK installation was found.",
        .upgrade: "AIRK Service 1.10.3 is installed in \(program). This setup upgrades it in place and keeps its indexes, state, cache and logs.",
        .repair: "AIRK Service \(version) is installed in \(program). This setup repairs it in place and keeps its indexes, state, cache and logs.",
        .replace: "AIRK Service 1.9.0 is installed in \(program). This setup replaces the program and creates fresh storage in the folders shown. Earlier data, state, cache and logs stay in their original folders. Setup does not open the earlier registry or indexes; it reads only the records that prove the installation and its sign-in entry. Afterwards, review your source folders and agent availability again in AIRK Management; indexes are then rebuilt.",
        .reuse: "AIRK Service \(version) is installed in \(program). This setup contains the same release and found no damage, so nothing needs to change. Choose repair only to place its files again."
    ]
    let report = "AIRK \(version) replaced AIRK 1.10.3. Your indexes and saved service settings were kept."
    let completion = Transcript(status: 0, output: "AIRK Service \(version) is installed.\n\nTry AIRK in Terminal\n" + terminal, errors: "")
    let cleanup = Transcript(status: 0, output: completion.output,
                             errors: "Setup could not verify that the earlier setup finished. Keep its recovery folder if you still need that setup.")
    func result(_ action: SetupAction, state: String, paths: [String: String],
                prior: String = version, summary: String) throws -> NativeResult {
        let current = paths["program"] ?? program
        var native: [String: Any] = [
            "schema": "airk-installer-result/1", "state": state, "package_version": version,
            "action": action.rawValue, "locations": paths, "summary": summary,
            "blockers": [], "needs_acknowledgement": false,
            "installed": ["version": prior, "program": current, "cli": current + "/AIRK.app/Contents/MacOS/airk"]
        ]
        if action == .newSettings || (state == "reviewed" && summary.contains("The AIRK settings database is missing.")) {
            native["settings_review_sha256"] = InstallerReceiptFixtures.settingsReviewDigest
            native["placement_kind"] = "repair"
        }
        return try JSONDecoder().decode(NativeResult.self, from: JSONSerialization.data(withJSONObject: native))
    }

    let nameKnown = "New Terminal windows already know the airk command."
    let nameTaken = "Another command uses the name airk. Use the full path in Try AIRK in Terminal."
    func review(_ action: SetupAction, paths: [String: String] = stored, summary: String? = nil,
                terminalResult: String = nameKnown) throws -> Review {
        var native = summary ?? reviewSummary[action] ?? reviewSummary[.install]!
        if action == .reuse {
            native += "\n" + terminalResult
        }
        if action == .install || action == .upgrade || action == .replace {
            native += "\nSetup will add the airk command to new Terminal windows by updating \(home)/.zprofile."
        }
        let prior = action == .replace ? "1.9.0" : action == .upgrade ? "1.10.3" : version
        let output = native + "\nReview finished. Nothing was changed.\n" +
            (action == .reuse ? "\nTry AIRK in Terminal\n" + terminal : "")
        let transcript = Transcript(status: 0, output: output, errors: "")
        return try Review(result: result(action, state: "reviewed", paths: paths, prior: prior, summary: native),
                          version: version, transcript: transcript)
    }

    func finished(_ plan: Review, paths: [String: String] = stored, summary: String = report,
                  transcript: Transcript = completion) throws -> Completed {
        let terminalReady = "New Terminal windows know the airk command. If Terminal is open, open a new window."
        // Native Setup leaves a blank line before the Terminal result.
        let native = summary.trimmingCharacters(in: .newlines).replacingOccurrences(of: "\n", with: "\r\n")
        return try Completed(result: result(plan.resultAction, state: "complete", paths: paths,
                                            summary: native + "\r\n\r\n" + terminalReady + "\r\n"),
                             review: plan, transcript: transcript)
    }

    let fresh = try review(.install)
    let upgrade = try review(.upgrade)
    let replaced = try review(.replace)
    let repaired = try review(.repair)
    let settingsPlan = InstallerReceiptFixtures.settingsPlan
    let newSettings = try review(.newSettings, summary: settingsPlan)
    let missingSettings = try review(.repair, summary: settingsPlan.replacingOccurrences(of: "is damaged", with: "is missing"))
    let settingsFinished = try finished(newSettings, summary: """
        AIRK \(version) is installed and uses new settings.
        Setup kept the earlier folders under these new names:
          Settings: \(InstallerReceiptFixtures.savedSettings)
          Indexes: \(InstallerReceiptFixtures.savedIndexes)
        After Setup, add your folders again in AIRK Management. The earlier folders use disk space until you delete them.
        """)
    let missingSummary = """
        AIRK \(version) is installed and uses new settings.
        Setup kept the earlier folder under this new name:
          Settings: \(InstallerReceiptFixtures.savedSettings)
        After Setup, add your folders again in AIRK Management. The earlier folder uses disk space until you delete it.
        """
    let missingCompletion = try finished(missingSettings, summary: missingSummary,
        transcript: Transcript(status: 0, output: completion.output,
            errors: "AIRK uses new settings.\n" + missingSummary.components(separatedBy: "\n").dropFirst().joined(separator: "\n")))
    let allocated = stored.mapValues { $0.replacingOccurrences(of: allocation, with: nextAllocation) }
    let newInstall = try finished(fresh, paths: allocated, summary: "AIRK \(version) is installed with new, empty storage.")
    func receipt(_ action: SetupAction) -> Transcript {
        Transcript(status: 0, output: completion.output, errors: InstallerReceiptFixtures.errors(action))
    }
    let replacement = try finished(replaced, paths: allocated, summary: """
        AIRK \(version) replaced AIRK 1.9.0 and uses new, empty storage. The files of AIRK 1.9.0 stay in these folders:
          - \(base)/data/indexes
          - \(base)/state/service
          - \(home)/Library/Caches/AIRK/service
          - \(home)/Library/Logs/AIRK/service
        Afterwards, approve your source folders again and review agent access.
        """, transcript: receipt(.replace))
    let updated = try finished(upgrade, transcript: receipt(.upgrade))
    let repair = try Completed(
        result: result(repaired.resultAction, state: "complete", paths: stored, summary: """
            AIRK \(version) was repaired. Your indexes and saved service settings were kept.
            Setup left your shell settings unchanged.
            To make airk available in new Terminal windows, add this line to your login shell's startup file:
              export PATH="$HOME/.local/bin:$PATH"
            """),
        review: repaired, transcript: receipt(.repair))
    var moved = allocated
    moved["cache"] = home + "/Storage/AIRK/trim/\(nextAllocation)/state-3/cache/service"
    let changed = try finished(fresh, paths: moved, summary: "AIRK \(version) is installed with new, empty storage.")
    var programMoved = allocated
    programMoved["program"] = home + "/AIRK program"
    let changedProgram = try finished(fresh, paths: programMoved)
    var retainedMoved = stored
    retainedMoved["logs"] = home + "/Library/Logs/AIRK/trim/\(nextAllocation)/state-3/logs/service"
    let changedRetained = try finished(upgrade, paths: retainedMoved)
    guard !newInstall.locationsChanged, !replacement.locationsChanged, !updated.locationsChanged,
          !repair.locationsChanged, changed.locationsChanged, changedProgram.locationsChanged,
          changedRetained.locationsChanged, fresh.reviewFolders.data == base else {
        throw InstallerProblem(code: "snapshot_folder_comparison_failed")
    }
    let reuse = try Completed(reusing: review(.reuse))
    let reuseNameTaken = try Completed(reusing: review(.reuse, terminalResult: nameTaken))
    let takenRows = terminalRows.map { row in
        row.text == "In a new Terminal window you can also type just airk."
            ? TerminalLine(text: "Another command uses the name airk. Keep using the full path above.") : row
    }
    let fallback = try finished(upgrade, transcript: Transcript(status: 0, output: "", errors: ""))

    var states = [
        Scene(name: "checking-package", page: .checking("Checking AIRK \(version)…")),
        Scene(name: "checking-this-mac", page: .checking("Checking this Mac…")),
        Scene(name: "choose-disk", page: .chooseDisk),
        Scene(name: "review-new-settings", page: .review(newSettings)),
        Scene(name: "review-new-settings-agreed", page: .review(newSettings), settingsAccepted: true),
        Scene(name: "review-missing-settings", page: .review(missingSettings)),
        Scene(name: "settings-finished", page: .finished(settingsFinished)),
        Scene(name: "missing-settings-finished", page: .finished(missingCompletion)),
        Scene(name: "settings-interrupted", page: .notice(.settingsInterrupted, "settings_reset_interrupted")),
        Scene(name: "restoring-settings", page: .restoring),
        Scene(name: "settings-restore-failed", page: .notice(.settingsInterrupted, "Exit 1",
            text: "Setup could not restore the settings folders. Close programs using the folders, then try Restore Folders again.")),
        Scene(name: "unsupported-action", page: .notice(.unsupportedAction, "The native installer offered another action."))
    ]
    for plan in [fresh, upgrade, replaced, repaired] {
        states.append(Scene(name: "review-\(plan.action.rawValue)", page: .review(plan)))
        states.append(Scene(name: "applying-\(plan.action.rawValue)", page: .applying(plan.action)))
    }
    let warnings = """

    AIRK will keep the saved service settings and any healthy indexes. Setup could not verify every earlier setup folder. Keep the recovery folders if you still need to continue the original requests.

    If a folder could not be indexed again, review its Storage page in AIRK Management. Add the folder again only after checking the original path and the folder’s settings.

    Setup cannot remove a folder that is still in use. Close any window using that folder and check again before continuing.

    AIRK will not remove any original source files. Review the folder access again after the update.
    """
    var longPaths = stored
    longPaths["program"] = home + "/Library/Application Support/Builds/" +
        String(repeating: "Shared folder for reviewed documents and supporting materials/", count: 4) + "AIRK"
    let longReview = try review(.upgrade, summary: (reviewSummary[.upgrade] ?? "") + warnings + warnings)
    let longFolder = try review(.install, paths: longPaths)
    let stopped = try finished(upgrade, transcript: Transcript(status: 0, output: completion.output,
        errors: "AIRK Service stays stopped, as you chose."))
    states += [
        Scene(name: "review-with-details", page: .review(upgrade), details: true),
        Scene(name: "review-long-with-warnings", page: .review(longReview)),
        Scene(name: "review-very-long-folder", page: .review(longFolder)),
        Scene(name: "review-larger-text", page: .review(upgrade), textScale: 1.3),
        Scene(name: "finished-install", page: .finished(newInstall)),
        Scene(name: "finished-update", page: .finished(updated)),
        Scene(name: "finished-replace", page: .finished(replacement)),
        Scene(name: "finished-repair", page: .finished(repair)),
        Scene(name: "finished-with-cleanup-warning", page: .finished(try finished(upgrade, transcript: cleanup))),
        Scene(name: "finished-service-stopped", page: .finished(stopped)),
        Scene(name: "finished-folders-changed", page: .finished(changed), details: true),
        Scene(name: "already-installed", page: .finished(reuse)),
        Scene(name: "already-installed-details", page: .finished(reuse), details: true),
        Scene(name: "already-installed-name-taken", page: .finished(reuseNameTaken)),
        Scene(name: "already-installed-name-taken-expanded", page: .finished(reuseNameTaken),
              terminal: true, terminalLines: takenRows),
        Scene(name: "terminal-expanded", page: .finished(updated), terminal: true, terminalLines: terminalRows),
        Scene(name: "terminal-fallback", page: .finished(fallback), terminal: true),
        Scene(name: "finished-details", page: .finished(updated), details: true),
        Scene(name: "command-copied", page: .finished(updated), terminal: true,
              feedback: "Command copied.", terminalLines: terminalRows),
        Scene(name: "command-copy-failed", page: .finished(updated), terminal: true,
              feedback: "Couldn’t copy. Select the command and press Command-C.", terminalLines: terminalRows),
        Scene(name: "details-copied", page: .finished(updated), details: true, feedback: "Details copied."),
        Scene(name: "details-copy-failed", page: .finished(updated), details: true,
              feedback: "Couldn’t copy. Select the details and press Command-C."),
        Scene(name: "management-open-failed", page: .finished(updated), terminal: true,
              managementFailed: true, terminalLines: terminalRows),
        Scene(name: "wrong-disk", page: .notice(.wrongDisk, "installer_script_changed")),
        Scene(name: "wrong-disk-details", page: .notice(.wrongDisk, "installer_script_changed"), details: true),
        Scene(name: "disk-ejected", page: .notice(.ejected, "installer_disk_ejected")),
        Scene(name: "no-space", page: .notice(.noSpace, "installer_no_space")),
        Scene(name: "startup-refused", page: .notice(.notStarted, "installer_result_folder_unavailable")),
        Scene(name: "review-timed-out", page: .notice(.timedOut, "review_timed_out")),
        Scene(name: "blocked", page: .notice(.blocked, "Exit 1\n\nlocation_not_empty",
            text: "The program folder already contains files.\nChoose an empty program folder.")),
        Scene(name: "separate-approval", page: .notice(.removal, "Exit 1\n\nsetup_approval_required",
            text: "Setup found earlier installations that need separate approval for removal.\n\nAIRK 1.9.0 in \(program)\nAIRK 1.8.0 in /Users/Example/Library/Application Support/Previous AIRK")),
        Scene(name: "review-changed", page: .notice(.changed, "setup_action_changed")),
        Scene(name: "setup-failed", page: .notice(.failed, "Exit 1\n\nsetup_recovery_required",
            text: installerSentences("""
            \(InstallerReceiptFixtures.unfinished)
            \(InstallerReceiptFixtures.recovery(.upgrade))
            \(InstallerReceiptFixtures.failedStart)
            AIRK installer: AIRK could not finish the replacement. Keep the reported recovery folder and follow the message above.
            """))),
        Scene(name: "setup-cannot-start-until-finished", page: .notice(.failed, "Exit 1\n\nservice_not_healthy",
            text: "\(InstallerReceiptFixtures.interruptedStart)\n\(InstallerReceiptFixtures.recovery(.replace))")),
        Scene(name: "setup-removal-recovery", page: .notice(.failed, "Exit 1",
            text: "\(InstallerReceiptFixtures.removalIntro)\n\(InstallerReceiptFixtures.removalCommand)")),
        Scene(name: "setup-failed-before-placement", page: .notice(.failed, "Exit 1\n\nsetup_lock_busy",
            text: "Another installer is working on AIRK. Wait for it to finish, then check again.")),
        Scene(name: "review-cancelled-after-setup", page: .notice(.checkCancelled, "")),
        Scene(name: "review-timed-out-after-setup", page: .notice(.checkTimedOut, "review_timed_out")),
        Scene(name: "result-unconfirmed", page: .notice(.unconfirmed, "Exit 13",
            text: "AIRK setup itself finished, but its result could not be written.")),
        Scene(name: "result-unconfirmed-details", page: .notice(.unconfirmed, "Exit 13",
            text: "AIRK setup itself finished, but its result could not be written."), details: true),
        Scene(name: "cancelled", page: .notice(.cancelled, ""))
    ]
    return states
}
#endif
