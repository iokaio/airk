// SPDX-License-Identifier: Apache-2.0
import Darwin
import Foundation

@main
struct InstallerDecisionChecks {
    static func main() {
        do { try test(); print("Passed installer result and approval decisions.") }
        catch {
            FileHandle.standardError.write(Data("\(error)\n".utf8))
            exit(1)
        }
    }

    private static func test() throws {
        let fixture = try Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1]))
        guard let base = try JSONSerialization.jsonObject(with: fixture) as? [String: Any],
              let folders = base["locations"] as? [String: String],
              let program = folders["program"] else { throw InstallerProblem(code: "bad_fixture") }
        func invocation(_ code: Int32, _ bytes: Data?) -> Invocation {
            Invocation(transcript: Transcript(status: code, output: "", errors: ""), bytes: bytes, version: "1.10.4")
        }
        func sample(_ code: Int32, _ changes: [String: Any]) throws -> Invocation {
            try invocation(code, JSONSerialization.data(withJSONObject: base.merging(changes) { _, updated in updated }))
        }
        func require(_ actual: InstallerDecision, _ expected: String, _ test: String) throws {
            let observed: String
            switch actual {
            case .show(.notice(let kind, _, _)): observed = "\(kind)"
            case .show(.review): observed = "review"
            case .show(.finished): observed = "finished"
            case .reviewAgain: observed = "reviewAgain"
            default: observed = "unexpected"
            }
            guard observed == expected else { throw InstallerProblem(code: "\(test): \(observed), expected \(expected)") }
        }
        let version = "1.10.4"
        let reviewed = InstallerDecision.assess(invocation(0, fixture), version: version)
        guard case .show(.review(let plan)) = reviewed else { throw InstallerProblem(code: "review_not_displayed") }
        let profileToken = String(repeating: "a", count: 64)
        let profileMarker = terminalReviewPrefix + profileToken
        let withTerminal = Invocation(
            transcript: Transcript(status: 0, output: "", errors: profileMarker),
            bytes: fixture, version: version)
        guard case .show(.review(let terminalPlan)) = InstallerDecision.assess(withTerminal, version: version),
              terminalPlan.terminalReview == profileToken,
              plan.terminalReview == "skip",
              installerSentences(profileMarker + "\nKeep this message.") == "Keep this message." else {
            throw InstallerProblem(code: "terminal_review_custody")
        }
        // The observation stays available to approval and out of every text.
        let mixed = Transcript(status: 0, output: "Review text", errors: "Keep one.\r\n\(profileMarker)\r\nKeep two.")
        let blocked = InstallerDecision.assess(
            Invocation(transcript: Transcript(status: 1, output: "", errors: mixed.errors), bytes: nil, version: version),
            version: version)
        guard mixed.errors.contains(profileToken), mixed.details == "Keep one.\nKeep two.\n\nReview text",
              !terminalPlan.details.contains(profileToken),
              !terminalPlan.details.contains(terminalReviewPrefix),
              case .show(.notice(.blocked, let blockedDetails, let blockedText)) = blocked,
              blockedDetails.contains("Keep one."), !blockedDetails.contains(profileToken),
              !blockedText.contains(profileToken) else {
            throw InstallerProblem(code: "terminal_review_visible")
        }
        let duplicate = Invocation(
            transcript: Transcript(status: 0, output: "", errors: profileMarker + "\n" + profileMarker),
            bytes: fixture, version: version)
        guard case .show(.review(let duplicatePlan)) = InstallerDecision.assess(duplicate, version: version),
              duplicatePlan.terminalReview == "skip" else {
            throw InstallerProblem(code: "duplicate_terminal_review")
        }
        func after(_ run: Invocation, _ expected: String, _ test: String) throws {
            try require(InstallerDecision.assess(run, version: version, after: plan), expected, test)
        }
        let installed = ["program": program, "version": version, "cli": program + "/AIRK.app/Contents/MacOS/airk"]
        let complete: [String: Any] = ["state": "complete", "installed": installed, "summary": "Setup finished."]
        try after(sample(0, complete), "finished", "Complete with zero exit")
        try after(invocation(0, nil), "unconfirmed", "No result")
        try after(sample(13, complete), "unconfirmed", "Result delivery failed")
        try after(sample(1, complete), "unconfirmed", "Complete with failing exit")
        try after(invocation(0, Data("{".utf8)), "unconfirmed", "Invalid JSON")
        try after(invocation(0, fixture + Data(repeating: 0x20, count: 256 * 1024)), "unconfirmed", "Oversized")
        try after(sample(0, complete.merging(["schema": "foreign/1"]) { _, new in new }), "unconfirmed", "Wrong schema")
        try after(sample(0, complete.merging(["package_version": "1.10.2"]) { _, new in new }), "unconfirmed", "Wrong version")
        try after(sample(0, complete.merging(["action": "upgrade"]) { _, new in new }), "unconfirmed", "Wrong action")
        try after(sample(0, complete.merging(["installed": installed.merging(["cli": "/usr/bin/open"]) { _, new in new }]) { _, new in new }),
                  "unconfirmed", "Wrong installed CLI")
        try after(sample(1, ["action": "upgrade"]), "changed", "New review on failing exit")
        try after(sample(1, ["state": "failed", "code": "setup_review_changed"]), "changed", "Explicit stale review")
        try after(Invocation(transcript: Transcript(status: 1, output: "",
                                                    errors: "AIRK installer: setup_action_changed: reviewed folders no longer match"),
                             bytes: nil, version: version), "changed", "Refused reviewed folders before placement")
        try after(sample(0, ["action": "reuse", "installed": installed]), "reviewAgain", "Concurrent reuse")
        // Only an exact native result joins the fixed sentence, once.
        let unchanged = "It passed its check. Nothing was changed."
        let nameKnown = "New Terminal windows already know the airk command."
        let nameTaken = "Another command uses the name airk. Use the full path in Try AIRK in Terminal."
        let repairNote = "Choose repair only to place its files again."
        let secondFile = "Setup found /Users/Example/.zprofile.airk-new and left it alone. Check it before changing /Users/Example/.zprofile."
        let reuseRows: [(String, [String], [String])] = [
            ("available", [repairNote, nameKnown], [unchanged, nameKnown]),
            ("foreign", [repairNote, nameTaken], [unchanged, nameTaken]),
            ("repeated", [nameKnown, nameKnown], [unchanged, nameKnown]),
            ("absent", [repairNote], [unchanged]),
            ("unrelated", ["Note: \(nameKnown)", "\(nameTaken) /usr/local/bin/airk", secondFile, profileMarker], [unchanged]),
            ("beside unrelated", [secondFile, nameKnown, profileMarker], [unchanged, nameKnown])
        ]
        for (name, native, expected) in reuseRows {
            for ending in ["\n", "\r\n"] {
                let reuse = try sample(0, ["action": "reuse", "installed": installed,
                                           "summary": native.joined(separator: ending)])
                guard case .show(.finished(let page)) = InstallerDecision.assess(reuse, version: version),
                      page.outcome == expected.joined(separator: "\n") else {
                    throw InstallerProblem(code: "reuse_outcome: \(name)")
                }
            }
        }
        guard case .show(.finished(let placed)) = try InstallerDecision.assess(sample(0, complete), version: version, after: plan),
              placed.outcome == "Setup finished." else {
            throw InstallerProblem(code: "completed_outcome")
        }
        try after(sample(1, ["blockers": ["occupied"]]), "changed", "Blocker in applying recheck")
        try after(sample(1, ["needs_acknowledgement": true]), "changed", "Acknowledgement in applying recheck")
        try require(InstallerDecision.assess(sample(0, ["needs_acknowledgement": true]), version: version),
                    "removal", "Review needs separate acknowledgement")
        try require(InstallerDecision.assess(sample(0, ["blockers": ["occupied"]]), version: version),
                    "blocked", "Review has blockers")
        for (code, expected) in [("installer_disk_ejected", "ejected"), ("installer_no_space", "noSpace"),
                                 ("installer_script_changed", "wrongDisk"), ("review_timed_out", "timedOut")] {
            try require(.show(InstallerDecision.couldNotStart(InstallerProblem(code: code))), expected, code)
        }

        let digest = String(repeating: "39", count: 32)
        let newOffer = ["action": "new-settings", "placement_kind": "repair", "settings_review_sha256": digest]
        let settingsPage = try InstallerDecision.assess(sample(0, newOffer), version: version)
        guard case .show(.review(let settings)) = settingsPage,
              !settings.canApprove(acceptsNewSettings: false),
              (try? settings.approvedArguments()) == nil,
              settings.canApprove(acceptsNewSettings: true),
              try settings.approvedArguments(acceptsNewSettings: true) == [
                  "--silent", "--approve", "new-settings", "--expect-settings-review-sha256", digest,
                  "--program-dir", program
              ] else { throw InstallerProblem(code: "new_settings_consent_or_binding_missing") }
        let ordinaryArgs = try plan.approvedArguments()
        guard let marker = ordinaryArgs.firstIndex(of: "--expect-settings-review-sha256"),
              ordinaryArgs[marker + 1] == "none" else { throw InstallerProblem(code: "healthy_review_not_bound") }
        let missingOffer = ["action": "repair", "placement_kind": "repair", "settings_review_sha256": digest]
        guard case .show(.review(let missing)) = try InstallerDecision.assess(sample(0, missingOffer), version: version),
              missing.canApprove(acceptsNewSettings: false),
              try missing.approvedArguments().contains(digest) else {
            throw InstallerProblem(code: "missing_review_not_bound")
        }
        let interruption = Invocation(transcript: Transcript(status: 1, output: "",
            errors: "Error: settings_reset_interrupted: Run the restore step."), bytes: nil, version: version)
        try require(InstallerDecision.assess(interruption, version: version), "settingsInterrupted", "Interrupted settings offer a restore")
        let mention = Invocation(transcript: Transcript(status: 1, output: "",
            errors: "This diagnostic mentions settings_reset_interrupted: unrelated text."), bytes: nil, version: version)
        try require(InstallerDecision.assess(mention, version: version), "blocked", "An incidental mention does not offer restore")
        try require(InstallerDecision.afterRestore(.success(interruption)), "settingsInterrupted", "Failed restore can be retried")
        let busy = "another AIRK Service setup or uninstall is running for this user"
        let busyRestore = Invocation(transcript: Transcript(status: 1, output: "", errors: "Error: " + busy),
                                     bytes: nil, version: version)
        guard case .show(.notice(.settingsInterrupted, _, let message)) = InstallerDecision.afterRestore(.success(busyRestore)),
              message == busy else { throw InstallerProblem(code: "busy_restore_message") }
        try require(InstallerDecision.afterRestore(.success(invocation(0, nil))), "reviewAgain", "Successful restore starts a fresh review")
        let repaired = try sample(0, complete.merging(["action": "repair"]) { _, new in new })
        try require(InstallerDecision.assess(repaired, version: version, after: settings),
                    "finished", "A finished settings repair reports the actual placing action")
        let stale = Invocation(transcript: Transcript(status: 1, output: "",
            errors: "AIRK installer: setup_action_changed: the approved settings review no longer matches."),
            bytes: nil, version: version)
        try require(InstallerDecision.assess(stale, version: version, after: settings),
                    "changed", "A changed settings diagnosis withdraws approval")
        try require(InstallerDecision.assess(sample(0, ["action": "future-action"]), version: version),
                    "unsupportedAction", "An unfamiliar action decodes to the unsupported page")
        try require(InstallerDecision.assess(sample(0, ["action": "new-settings", "placement_kind": "repair"]),
                                             version: version),
                    "blocked", "A damaged settings review must carry its native binding")

        try require(InstallerDecision.assess(sample(0, ["action": "install", "settings_review_sha256": digest]),
                                             version: version),
                    "blocked", "A settings digest cannot approve an unrelated action")
        let next = folders.mapValues { $0.replacingOccurrences(of: "00112233445566778899aabbccddeeff",
                                                               with: "ffeeddccbbaa99887766554433221100") }
        let harmless = try sample(0, complete.merging(["locations": next]) { _, new in new })
        guard case .show(.finished(let same)) = InstallerDecision.assess(harmless, version: version, after: plan),
              !same.locationsChanged else { throw InstallerProblem(code: "new_allocation_is_not_a_location_change") }
        let different = try sample(0, complete.merging(["locations": next.merging([
            "cache": "/Users/Example/Other/trim/ffeeddccbbaa99887766554433221100/state-3/cache/service"
        ]) { _, new in new }]) { _, new in new })
        guard case .show(.finished(let moved)) = InstallerDecision.assess(different, version: version, after: plan),
              moved.locationsChanged else { throw InstallerProblem(code: "parent_change_was_hidden") }
    }
}
