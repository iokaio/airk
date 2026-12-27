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
