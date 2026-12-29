// SPDX-License-Identifier: Apache-2.0
import CryptoKit
import Darwin
import Foundation

@main
struct InstallerProcessChecks {
    static func main() {
        do { try run() }
        catch {
            let problem = (error as? InstallerProblem)?.code ?? error.localizedDescription
            FileHandle.standardError.write(Data("\(problem)\n".utf8))
            exit(1)
        }
    }

    private static func expect(_ condition: @autoclosure () -> Bool, _ detail: String) throws {
        if !condition() { throw InstallerProblem(code: detail) }
    }

    private static func interrupted(_ expected: String, within seconds: Double,
                                    check: () throws -> Invocation) throws {
        let start = ProcessInfo.processInfo.systemUptime
        do {
            _ = try check()
            throw InstallerProblem(code: "\(expected) was not reported")
        } catch let problem as InstallerProblem where problem.code == expected {
            try expect(ProcessInfo.processInfo.systemUptime - start < seconds,
                       "\(expected) came back only after the child would have exited")
        }
    }

    private static func cancellation(_ bridge: InstallerBridge, running: Bool) throws {
        let token = ReviewCancellation()
        let started = DispatchSemaphore(value: 0)
        signal(SIGUSR1, SIG_IGN)
        let watcher = DispatchSource.makeSignalSource(signal: SIGUSR1, queue: .global())
        watcher.setEventHandler { started.signal() }
        watcher.activate()
        defer { watcher.cancel() }
        var cancellation: DispatchWorkItem?
        if running {
            let pending = DispatchWorkItem {
                if started.wait(timeout: .now() + 4) == .success { token.stop() }
            }
            cancellation = pending
            DispatchQueue.global().async(execute: pending)
        } else {
            token.stop()
        }
        defer { cancellation?.cancel() }
        try interrupted("review_cancelled", within: 5) { try bridge.review(cancellation: token, timeout: 12) }
        if !running {
            try expect(started.wait(timeout: .now()) == .timedOut, "A cancelled check started its wrapper")
        }
    }

    private static func settingsJourney(_ root: URL, fixture: URL, digest: String) throws {
        let version = try String(contentsOf: fixture.appendingPathComponent("version"), encoding: .utf8)
        let bridge = InstallerBridge(disk: InstallerDisk(root: root, digest: digest), version: version)
        func review() throws -> Review {
            let invocation = try bridge.review()
            guard case .show(.review(let review)) = InstallerDecision.assess(invocation, version: version),
                  review.action == .newSettings else {
                throw InstallerProblem(code: "Expected a damaged database review: \(invocation.transcript.details)")
            }
            return review
        }
        func interruptedReview() throws {
            let invocation = try bridge.review()
            guard case .show(.notice(.settingsInterrupted, _, _)) = InstallerDecision.assess(invocation, version: version) else {
                throw InstallerProblem(code: "Interrupted review did not offer restore: \(invocation.transcript.details)")
            }
        }
        let stopFile = fixture.appendingPathComponent("stop-at")
        let journal = fixture.appendingPathComponent("install-pointer/settings-reset.json")
        let plan = try review()
        let firstStop = try String(contentsOf: fixture.appendingPathComponent("first-stop"), encoding: .utf8)
        try Data(firstStop.utf8).write(to: stopFile, options: .atomic)
        let stopped = try bridge.apply(plan, acceptsNewSettings: true)
        try expect(stopped.transcript.status != 0 && !FileManager.default.fileExists(atPath: stopFile.path),
                   "Setup did not reach the requested rename: \(stopped.transcript.details)")
        let original = try Data(contentsOf: journal)
        try interruptedReview()
        let afterReview = try Data(contentsOf: journal)
        try expect(afterReview == original, "Review changed the pending settings record")
        try Data("restore-rename".utf8).write(to: stopFile, options: .atomic)
        let stoppedRestore = Result { try bridge.restoreSettings() }
        guard case .show(.notice(.settingsInterrupted, _, _)) = InstallerDecision.afterRestore(stoppedRestore) else {
            throw InstallerProblem(code: "An interrupted restore did not offer a retry")
        }
        try expect(!FileManager.default.fileExists(atPath: stopFile.path), "Restore did not reach its rename")
        try interruptedReview()
        let restored = Result { try bridge.restoreSettings() }
        guard case .reviewAgain = InstallerDecision.afterRestore(restored) else {
            throw InstallerProblem(code: "Restore did not finish: \(restored)")
        }
        try expect(!FileManager.default.fileExists(atPath: journal.path), "The restored record remained open")
        let planAfterRestore = try review()
        let finished = try bridge.apply(planAfterRestore, acceptsNewSettings: true)
        guard case .show(.finished(let result)) =
            InstallerDecision.assess(finished, version: version, after: planAfterRestore) else {
            throw InstallerProblem(code: "Setup did not finish after restore: \(finished.transcript.details)")
        }
        try expect(result.summary.contains("Setup kept the earlier folders under these new names:") &&
                   finished.transcript.details.contains("Setup kept the earlier folders under these new names:"),
                   "The terminal or window lost the saved folder names")
        print("Passed interruption after \(firstStop), interrupted restore, fresh review and completed Setup.")
    }

    private static func exercise(_ root: URL, _ name: String) throws {
        if name == "before-start" {
            do {
                try InstallerDisk(root: root, digest: String(repeating: "0", count: 64)).verify(answeringReview: true)
                throw InstallerProblem(code: "a missing disk passed verification before setup")
            } catch let problem as InstallerProblem where problem.code == "installer_disk_ejected" {
                guard case .notice(.ejected, _, _) = InstallerDecision.couldNotStart(problem) else {
                    throw InstallerProblem(code: "before-start disk error reported as possible changes")
                }
            }
            return
        }
        let wrapper = try Data(contentsOf: root.appendingPathComponent("Install AIRK.command"))
        let digest = SHA256.hash(data: wrapper).map { String(format: "%02x", $0) }.joined()
        if name == "settings-journey" {
            try settingsJourney(root, fixture: URL(fileURLWithPath: CommandLine.arguments[3]), digest: digest)
            return
        }
        let bridge = InstallerBridge(disk: InstallerDisk(root: root, digest: digest), version: "1.10.4")
        switch name {
        case "cancel-before-start", "cancel-running":
            try cancellation(bridge, running: name == "cancel-running")
        case "timeout":
            try interrupted("review_timed_out", within: 5) { try bridge.review(timeout: 1) }
        case "temporary-folder":
            let run = try bridge.review()
            let lines = run.transcript.output.components(separatedBy: "\n")
            let size = confstr(_CS_DARWIN_USER_TEMP_DIR, nil, 0)
            try expect(size > 1, "No account temporary directory")
            var buffer = [CChar](repeating: 0, count: size)
            let read = confstr(_CS_DARWIN_USER_TEMP_DIR, &buffer, size)
            try expect(read == size, "Could not read the account temporary directory")
            let expected = URL(fileURLWithPath: String(cString: buffer)).resolvingSymlinksInPath().path
            guard run.transcript.status == 0, lines.contains("TEMP \(expected)"),
                  let result = lines.first(where: { $0.hasPrefix("RESULT ") }) else {
                throw InstallerProblem(code: "Child did not use the account temporary directory")
            }
            let delivery = URL(fileURLWithPath: String(result.dropFirst(7))).deletingLastPathComponent()
            try expect(delivery.path != expected, "Process used its temporary folder for private delivery")
            try expect(!FileManager.default.fileExists(atPath: delivery.path), "Private delivery directory remained")
            try expect(FileManager.default.fileExists(atPath: expected), "The account temporary directory was removed")
        case "output-open":
            let start = ProcessInfo.processInfo.systemUptime
            let run = try bridge.review()
            let lines = run.transcript.output.components(separatedBy: "\n")
            if let child = lines.first(where: { $0.hasPrefix("PIPE CHILD ") }),
               let pid = Int32(child.dropFirst("PIPE CHILD ".count)), pid > 1 {
                _ = Darwin.kill(pid, SIGTERM)
            }
            try expect(run.transcript.status == 0, "The pipe wrapper failed")
            try expect(lines.contains("Short output before a child kept the pipe open."),
                       "Short output was lost when a descendant kept the pipe open")
            try expect(!run.transcript.details.contains("[Output truncated.]"), "Short output was marked truncated")
            try expect(ProcessInfo.processInfo.systemUptime - start < 7, "Pipe waited for the child to exit")
        case "output-clipped":
            let run = try bridge.review()
            try expect(run.transcript.output.utf8.count < 600_000 &&
                       run.transcript.output.hasSuffix("[Output truncated.]"), "Clipped output was not marked")
        case "sleep-assertion":
            let fixture = try Data(contentsOf: URL(fileURLWithPath: CommandLine.arguments[3]))
            let transcript = Transcript(status: 0, output: "", errors: "")
            let invocation = Invocation(transcript: transcript, bytes: fixture, version: "1.10.4")
            guard let result = invocation.result else { throw InstallerProblem(code: "bad process review fixture") }
            let review = try Review(result: result, version: "1.10.4", transcript: transcript)
            let run = try bridge.apply(review)
            try expect(run.transcript.status == 0 && run.transcript.output.contains("Finishing AIRK setup"),
                       "There was no sleep assertion while the approved wrapper ran")
        default:
            throw InstallerProblem(code: "unknown process check")
        }
    }

    private static func run() throws {
        let args = Array(CommandLine.arguments.dropFirst())
        guard args.count == 3 else { throw InstallerProblem(code: "expected mount, check and review fixture") }
        try exercise(URL(fileURLWithPath: args[0], isDirectory: true), args[1])
        print("Passed \(args[1])")
    }
}
