// SPDX-License-Identifier: Apache-2.0
import AppKit
import Darwin

@main
struct InstallerViewChecks {
    static func main() {
        do {
            _ = NSApplication.shared
            try check()
            print("Passed installer window text checks.")
        } catch {
            FileHandle.standardError.write(Data("\(error)\n".utf8))
            exit(1)
        }
    }

    private static func strings(in view: NSView) -> [String] {
        if let field = view as? NSTextField { return [field.stringValue] }
        if let text = view as? NSTextView { return [text.string] }
        return view.subviews.flatMap { strings(in: $0) }
    }

    private static func buttons(in view: NSView) -> [NSButton] {
        if let button = view as? NSButton { return [button] }
        return view.subviews.flatMap { buttons(in: $0) }
    }

    private static func check() throws {
        let fixture = try Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1]))
        guard let base = try JSONSerialization.jsonObject(with: fixture) as? [String: Any],
              let folders = base["locations"] as? [String: String],
              let program = folders["program"] else { throw InstallerProblem(code: "bad_view_fixture") }
        let version = "1.10.4"
        func page(status: Int32, fields: [String: Any], errors: String = "",
                  after review: Review? = nil) throws -> InstallerPage {
            let bytes = try JSONSerialization.data(withJSONObject: base.merging(fields) { _, new in new })
            let invocation = Invocation(transcript: Transcript(status: status, output: "Raw transport transcript.",
                                                              errors: errors), bytes: bytes, version: version)
            guard case .show(let page) = InstallerDecision.assess(invocation, version: version, after: review) else {
                throw InstallerProblem(code: "view_fixture_did_not_produce_a_page")
            }
            return page
        }

        guard case .review(let review) = try page(status: 0, fields: ["action": "replace"]) else {
            throw InstallerProblem(code: "view_fixture_did_not_produce_a_review")
        }
        let summary = """
        AIRK 1.10.4 replaced AIRK 1.9.0 and uses new, empty storage.
        The files of AIRK 1.9.0 stay in these folders:
        /Users/Example/Previous AIRK/Indexes
        /Users/Example/Previous AIRK/State

        Afterwards, approve your source folders again and review agent access.
        """
        let warnings = """
        AIRK Service stays stopped, as you chose.
        Setup could not verify that the earlier setup finished. Keep its recovery folder if you still need that setup.
        """
        let stopped = try page(status: 0, fields: [
            "state": "complete", "action": "upgrade", "summary": summary,
            "installed": ["program": program, "version": version,
                          "cli": program + "/AIRK.app/Contents/MacOS/airk"]
        ], errors: warnings, after: review)
        let blockers = ["The program folder already contains files.", "Choose an empty program folder."]
        let blocked = try page(status: 0, fields: ["blockers": blockers, "summary": "Setup could not use the selected folder."])
        let removals = """
        Setup found earlier installations.
        AIRK 1.9.0 in /Users/Example/First AIRK
        AIRK 1.8.0 in /Users/Example/Second AIRK
        """
        let removal = try page(status: 0, fields: ["needs_acknowledgement": true, "summary": removals])
        let recovery = InstallerReceiptFixtures.unfinished
        let command = InstallerReceiptFixtures.recovery(.replace)
        let removalCommand = InstallerReceiptFixtures.removalCommand
        let removalFailure = try page(status: 1, fields: ["state": "failed"],
                                      errors: "\(InstallerReceiptFixtures.removalIntro)\n\(removalCommand)", after: review)
        let locked = try page(status: 1, fields: ["state": "failed", "code": "setup_lock_busy"],
                              errors: "Another installer is working on AIRK.", after: review)
        let failure = try page(status: 1, fields: ["state": "failed", "code": "setup_recovery_required",
                                                   "message": recovery],
                               errors: "\(InstallerReceiptFixtures.failedStart)\n  \(command)\nsetup_recovery_required",
                               after: review)
        let delivery = "AIRK setup itself finished, but its result could not be written."
        let unknown = try page(status: 13, fields: ["state": "failed"], errors: delivery, after: review)
        let examples: [(String, InstallerPage, [String])] = [
            ("complete", stopped, [summary, warnings]),
            ("blocked", blocked, ["Setup could not use the selected folder."] + blockers),
            ("removal", removal, [removals, "Use the command instructions in GUIDE.txt on the AIRK disk image to continue."]),
            ("failed", failure, ["Keep the recovery files.", recovery, "start request folder: unsafe native runtime ancestor", command]),
            ("unconfirmed", unknown, ["Setup may have made changes. Check the installation before trying again.", delivery])
        ]

        var missing: [String] = []
        for (name, page, expected) in examples {
            let window = InstallerView(page: page) { _ in }.make()
            let visible = strings(in: window).joined(separator: "\n")
            for text in expected where !visible.contains(text) { missing.append("\(name): \(text)") }
            for technical in ["Exit 13", "setup_recovery_required", "service_not_healthy:", "Raw transport transcript."]
                where visible.contains(technical) {
                missing.append("\(name): technical text in window: \(technical)")
            }
        }
        let lockedText = strings(in: InstallerView(page: locked) { _ in }.make()).joined(separator: "\n")
        if lockedText.contains("Keep the recovery files.") || !lockedText.contains("Another installer is working on AIRK.") {
            missing.append("Do not claim there are recovery files after a refusal before placement.")
        }
        let relativeWindow = InstallerView(page: removalFailure) { _ in }.make()
        let relativeText = strings(in: relativeWindow).joined(separator: "\n")
        if !relativeText.contains(removalCommand) || !relativeText.contains("Keep the recovery files.") ||
            buttons(in: relativeWindow).contains(where: { $0.title == "Copy command" }) {
            missing.append("A removal command relative to the disk is visible without a Copy command button.")
        }
        let beforeStart = InstallerDecision.couldNotStart(InstallerProblem(code: "installer_result_folder_unavailable"))
        let startup = strings(in: InstallerView(page: beforeStart) { _ in }.make()).joined(separator: "\n")
        if !startup.contains("AIRK setup couldn’t start.") || startup.contains("may have made changes") {
            missing.append("A failure to start setup should not say it may have made changes.")
        }
        for code in ["review_cancelled", "review_timed_out"] {
            let retry = InstallerDecision.couldNotStart(InstallerProblem(code: code), afterAttempt: true)
            let retryText = strings(in: InstallerView(page: retry) { _ in }.make()).joined(separator: "\n")
            if retryText.contains("Nothing was changed.") ||
                (code == "review_cancelled" && !retryText.contains("The check was cancelled.")) {
                missing.append("Do not claim nothing changed when checking again after a setup attempt.")
            }
        }
        for action in [SetupAction.upgrade, .repair, .replace] {
            let realErrors = InstallerReceiptFixtures.errors(action)
            let extra = "Files kept in place and other setup observations\nSetup could not verify that the service is ready."
            let outcome = try page(status: 0, fields: [
                "state": "complete", "action": "upgrade", "summary": summary,
                "installed": ["program": program, "version": version,
                              "cli": program + "/AIRK.app/Contents/MacOS/airk"]
            ], errors: realErrors + "\n" + extra, after: review)
            let visible = strings(in: InstallerView(page: outcome) { _ in }.make()).joined(separator: "\n")
            let details = strings(in: InstallerView(page: outcome, details: true) { _ in }.make()).joined(separator: "\n")
            let expected = action == .replace
                ? [InstallerReceiptFixtures.startupWarning, InstallerReceiptFixtures.replacementWarning, extra]
                : [InstallerReceiptFixtures.warning, extra]
            for warning in expected where visible.components(separatedBy: warning).count != 2 {
                missing.append("\(action): a warning was lost or duplicated")
            }
            for noise in ["If setup is interrupted", "__airk_role setup", "Summary only",
                          "Other setup observations in the report:", "restarts_old_service"] where visible.contains(noise) {
                missing.append("\(action): diagnostic leaked into success: \(noise)")
            }
            if !details.contains(realErrors) { missing.append("\(action): lost native diagnostics in Details") }
        }
        let heading = "Files kept in place and other setup observations"
        let warning = "Setup could not verify that the service is ready."
        let full = "Summary only. Full details: /Users/Example/leftovers.txt"
        let hint = "\(heading)\n  - Other setup observations in the report: 1.\n\(full)"
        let item = "  - 1 item in /Users/Example/Previous AIRK — kept for its original owner and safe to leave."
        let observation = "\n\(warning)"
        let fullList = "\(observation)\n  restarts_old_service: false"
        let expectedWarningRows = [
            ("heading before warning", "\(heading)\n\(warning)\n\(fullList)", "\(heading)\n\(warning)\n\(observation)"),
            ("list of files", "\(heading)\n\(item)\n\(full)\(fullList)", "\(heading)\n\(item)\n\(full)\(observation)"),
            ("summary only", hint, hint),
            ("partial list of programs", "\(hint)\n  - and 3 more\(fullList)", "\(hint)\n  - and 3 more\(observation)"),
            ("partial list of folders", "\(hint)\n  - and 2 more folders\(fullList)", "\(hint)\n  - and 2 more folders\(observation)"),
        ]
        for (name, input, expected) in expectedWarningRows {
            let visible = completedSetupWarnings(input)
            if visible != expected {
                missing.append("\(name): the recovery report hint or warning was lost")
            }
        }
        var copied: String?
        let failureWindow = InstallerView(page: failure) { action in
            if case .copy(let value) = action { copied = value }
        }.make()
        buttons(in: failureWindow).first { $0.title == "Copy command" }?.performClick(nil)
        if copied != command { missing.append("Recovery Copy command did not copy Setup’s exact command.") }

        // Reuse is the one exception to showing the full summary by default:
        // native guidance offers a Repair choice that this window cannot make.
        let reuseSummary = "The installed release passed its check.\nChoose repair only to place its files again."
        let reused = try page(status: 0, fields: [
            "action": "reuse", "summary": reuseSummary,
            "installed": ["program": program, "version": version,
                          "cli": program + "/AIRK.app/Contents/MacOS/airk"]
        ])
        let reuseWindow = strings(in: InstallerView(page: reused) { _ in }.make()).joined(separator: "\n")
        let reuseDetails = strings(in: InstallerView(page: reused, details: true) { _ in }.make()).joined(separator: "\n")
        if !reuseWindow.contains("It passed its check. Nothing was changed.") ||
            reuseWindow.contains("Choose repair") || !reuseDetails.contains(reuseSummary) {
            missing.append("Reuse must keep the native repair instructions in Details only.")
        }
        guard missing.isEmpty else { throw InstallerProblem(code: missing.joined(separator: "\n")) }
    }
}
