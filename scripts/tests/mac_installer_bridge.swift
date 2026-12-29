// SPDX-License-Identifier: Apache-2.0
import AppKit
import Darwin
import Foundation

/// An explicit integration driver for disposable test installations. The app
/// executable and its PNG renderer do not contain this entry point.
@main
struct MacInstallerBridgeTest {
    static func main() {
        do { try run() }
        catch {
            let message = (error as? InstallerProblem)?.code ?? error.localizedDescription
            FileHandle.standardError.write(Data("\(message)\n".utf8))
            exit(1)
        }
    }

    private static func run() throws {
        let args = Array(CommandLine.arguments.dropFirst())
        guard args.count >= 3, let expected = SetupAction(rawValue: args[1]),
              (args.count == 3 && ["--review-only", "--apply-verified-review", "--fail-after-placement"].contains(args[2])) ||
                (args.count == 4 && args[2] == "--replace-and-check-stale" && expected == .replace) else {
            throw InstallerProblem(code: "test_usage_bundle_expected_action_review_or_apply")
        }
        let directory = URL(fileURLWithPath: args[0], isDirectory: true)
        guard let bundle = Bundle(url: directory),
              bundle.bundleIdentifier == "io.iokaio.airk.install",
              let version = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
              let resource = bundle.url(forResource: "script", withExtension: "sha256") else {
            throw InstallerProblem(code: "test_bundle_metadata_unavailable")
        }
        let digest = try String(contentsOf: resource, encoding: .utf8).trimmingCharacters(in: .whitespacesAndNewlines)
        guard isHex(digest, count: 64) else { throw InstallerProblem(code: "test_digest_unavailable") }
        let disk = InstallerDisk(root: directory.deletingLastPathComponent(), digest: digest)
        let bridge = InstallerBridge(disk: disk, version: version)
        let observed = try bridge.review()
        print("Review exit \(observed.transcript.status)")
        print(observed.transcript.details)
        guard observed.transcript.status == 0, let raw = observed.result else {
            throw InstallerProblem(code: "test_review_unconfirmed")
        }
        let review = try Review(result: raw, version: version, transcript: observed.transcript)
        print("Reviewed \(review.action.rawValue) for \(version)")
        guard review.action == expected, !review.needsAcknowledgement && review.blockers.isEmpty else {
            throw InstallerProblem(code: "test_review_does_not_match_expected_action")
        }
        if expected == .reuse {
            let completed = try Completed(reusing: review)
            guard review.terminalOutput.contains("Try AIRK in Terminal"),
                  terminalLines(output: review.terminalOutput, cli: completed.installed.cli)
                    .contains(where: { $0.text == "Keep this window open until you have copied the lines below." }) else {
                throw InstallerProblem(code: "test_reuse_terminal_guidance_missing")
            }
            print("Confirmed reuse with Terminal guidance.")
            return
        }
        if args[2] == "--review-only" { return }
        if args[2] == "--fail-after-placement" {
            try recoveryAfterPlacement(bridge, review: review)
            return
        }
        let arguments = try review.approvedArguments()
        print("Applying \(arguments)")
        let applied = try bridge.apply(review)
        print("Apply exit \(applied.transcript.status)")
        print(applied.transcript.details)
        guard applied.transcript.status == 0, let raw = applied.result else {
            throw InstallerProblem(code: "test_completion_unconfirmed")
        }
        let completed = try Completed(result: raw, review: review, transcript: applied.transcript)
        let lines = terminalLines(output: completed.terminalOutput, cli: completed.installed.cli)
        guard lines.contains(where: { $0.text == "Keep this window open until you have copied the lines below." }),
              lines.filter({ $0.copy != nil }).count >= 4,
              terminalLines(output: "", cli: completed.installed.cli).count == 4 else {
            throw InstallerProblem(code: "test_terminal_guidance_or_fallback_unavailable")
        }
        guard case .show(.finished(let page)) = InstallerDecision.assess(applied, version: version, after: review) else {
            throw InstallerProblem(code: "test_finish_page_unavailable")
        }
        let visible = rendered(.finished(page))
        guard !visible.contains("If setup is interrupted") && !visible.contains("__airk_role setup") &&
            !visible.contains("restarts_old_service") else {
            throw InstallerProblem(code: "test_finish_page_contains_setup_diagnostics")
        }
        print("Finish page:\n\(visible)")
        print("Confirmed \(review.action.rawValue) for \(completed.installed.version).")
        print("Locations differ from the review: \(completed.locationsChanged)")
        if args[2] == "--replace-and-check-stale" {
            let folder = URL(fileURLWithPath: completed.installed.program, isDirectory: true)
            let notice = folder.appendingPathComponent("notices/NOTICE")
            let saved = URL(fileURLWithPath: args[3])
            guard folder.lastPathComponent == "Café's AIRK",
                  !FileManager.default.fileExists(atPath: saved.path) else {
                throw InstallerProblem(code: "test_requires_the_disposable_accented_installation")
            }
            try FileManager.default.moveItem(at: notice, to: saved)
            defer {
                if !FileManager.default.fileExists(atPath: notice.path) {
                    try? FileManager.default.moveItem(at: saved, to: notice)
                }
            }
            let stale = try bridge.apply(review)
            guard stale.transcript.status != 0, !FileManager.default.fileExists(atPath: notice.path),
                  case .show(.notice(.changed, _, _)) = InstallerDecision.assess(stale, version: version, after: review),
                  case .show(.review(let renewed)) = InstallerDecision.assess(try bridge.review(), version: version),
                  renewed.action == .repair else {
                print(stale.transcript.details)
                throw InstallerProblem(code: "test_stale_review_was_not_refused")
            }
            print("The stale approval was refused after the action changed to repair.")
        }
    }

    private static func descendants(_ view: NSView) -> [NSView] {
        [view] + view.subviews.flatMap(descendants)
    }

    private static func rendered(_ page: InstallerPage) -> String {
        _ = NSApplication.shared
        return descendants(InstallerView(page: page) { _ in }.make())
            .compactMap { ($0 as? NSTextField)?.stringValue ?? ($0 as? NSTextView)?.string ?? ($0 as? NSButton)?.title }
            .joined(separator: "\n")
    }

    // The disposable installation keeps its existing state for an update.
    // Temporarily occupy the start-request folder with a regular file, which
    // stops the new service at start time after its verified files are placed.
    private static func recoveryAfterPlacement(_ bridge: InstallerBridge, review: Review) throws {
        let paths = review.locations
        let program = URL(fileURLWithPath: paths.program)
        guard review.action == .upgrade, program.lastPathComponent == "slice6-failure" else {
            throw InstallerProblem(code: "test_requires_a_disposable_slice6_failure_upgrade")
        }
        let fileManager = FileManager.default
        let start = URL(fileURLWithPath: paths.state).appendingPathComponent("start")
        let saved = start.deletingLastPathComponent().appendingPathComponent("slice6-save-start")
        var directory = stat()
        guard lstat(start.deletingLastPathComponent().path, &directory) == 0,
              directory.st_uid == geteuid(), directory.st_mode & S_IFMT == S_IFDIR,
              !fileManager.fileExists(atPath: saved.path) else {
            throw InstallerProblem(code: "test_start_folder_not_disposable")
        }
        let existed = lstat(start.path, &directory) == 0
        if existed {
            guard directory.st_uid == geteuid(), directory.st_mode & S_IFMT == S_IFDIR else {
                throw InstallerProblem(code: "test_start_folder_not_disposable")
            }
            try fileManager.moveItem(at: start, to: saved)
        }
        let failed: Invocation
        do {
            var obstacle = stat()
            var created = false
            defer {
                var current = stat()
                if created, lstat(start.path, &current) == 0, current.st_dev == obstacle.st_dev,
                   current.st_ino == obstacle.st_ino, current.st_uid == geteuid(), current.st_mode & S_IFMT == S_IFREG {
                    _ = unlink(start.path)
                }
                if existed, lstat(start.path, &current) == -1, errno == ENOENT {
                    try? fileManager.moveItem(at: saved, to: start)
                }
            }
            try Data("start obstacle for a disposable installation".utf8).write(to: start, options: .withoutOverwriting)
            guard lstat(start.path, &obstacle) == 0, obstacle.st_uid == geteuid(),
                  obstacle.st_mode & S_IFMT == S_IFREG else {
                throw InstallerProblem(code: "test_obstacle_ownership_unconfirmed")
            }
            created = true
            failed = try bridge.apply(review)
        }
        if fileManager.fileExists(atPath: start.path) != existed || fileManager.fileExists(atPath: saved.path) {
            throw InstallerProblem(code: "test_start_folder_not_restored")
        }
        print("Apply exit \(failed.transcript.status)\n\(failed.transcript.details)")
        guard failed.transcript.status != 0,
              case .show(let page) = InstallerDecision.assess(failed, version: bridge.version, after: review),
              case .notice(.failed, _, _) = page else {
            throw InstallerProblem(code: "test_setup_did_not_fail_after_placement")
        }
        let info = program.appendingPathComponent("AIRK.app/Contents/Info.plist")
        let bundle = try PropertyListSerialization.propertyList(from: Data(contentsOf: info), format: nil) as? [String: Any]
        guard bundle?["CFBundleShortVersionString"] as? String == bridge.version else {
            throw InstallerProblem(code: "test_new_app_was_not_placed_before_failure")
        }
        print("Failure page:\n\(rendered(page))")
        var command: String?
        let view = InstallerView(page: page) { control in
            if case .copy(let text) = control { command = text }
        }.make()
        descendants(view).compactMap { $0 as? NSButton }.first { $0.title == "Copy command" }?.performClick(nil)
        guard let command, command.contains(" __airk_role setup --operation ") else {
            throw InstallerProblem(code: "test_failed_page_did_not_copy_native_recovery")
        }
        let home = NSHomeDirectory()
        let shell = Process()
        shell.executableURL = URL(fileURLWithPath: "/bin/bash")
        shell.arguments = ["--noprofile", "--norc", "-c", command]
        shell.currentDirectoryURL = URL(fileURLWithPath: home)
        try shell.run()
        shell.waitUntilExit()
        guard shell.terminationStatus == 0 else { throw InstallerProblem(code: "test_copied_recovery_failed") }
        print("The copied native command finished setup in a new Bash process started from the home folder.")
    }
}
