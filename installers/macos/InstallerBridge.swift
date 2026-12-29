// SPDX-License-Identifier: Apache-2.0
import CryptoKit
import Darwin
import Foundation

private let wrapperName = "Install AIRK.command"
private let clientSuffix = "/AIRK.app/Contents/MacOS/airk"
private let osPath = "/usr/bin:/bin:/usr/sbin:/sbin"
private let resultLimit = 256 * 1024

enum SetupAction: String, Decodable {
    case install, upgrade, replace, repair, reuse, unsupported
    case newSettings = "new-settings"

    init(from decoder: Decoder) throws {
        let value = try decoder.singleValueContainer().decode(String.self)
        self = Self(rawValue: value) ?? .unsupported
    }

    var button: String {
        switch self {
        case .install: return "Install"
        case .upgrade: return "Update"
        case .replace: return "Replace"
        case .repair: return "Repair"
        case .newSettings: return "Start with New Settings"
        case .reuse, .unsupported: return "Done"
        }
    }

    var progress: String {
        switch self {
        case .install: return "Installing AIRK…"
        case .upgrade: return "Updating AIRK…"
        case .replace: return "Replacing AIRK…"
        case .repair: return "Repairing AIRK…"
        case .newSettings: return "Starting AIRK with new settings…"
        case .reuse, .unsupported: return "Checking this Mac…"
        }
    }

    var resultAction: SetupAction { self == .replace ? .upgrade : self }
    var createsStorage: Bool { self == .install || self == .replace }
}

struct Locations: Decodable, Equatable {
    let program, data, state, cache, logs: String

    var labeled: [(String, String)] {
        [("Program", program), ("Indexes", data), ("Service settings", state),
         ("Cache", cache), ("Logs", logs)]
    }

    var valid: Bool { labeled.allSatisfy { validPath($0.1) } }

    func storageParents() throws -> Locations {
        let roles = [("data", "indexes", data), ("state", "service", state),
                     ("cache", "service", cache), ("logs", "service", logs)]
        var parents: [String] = []
        var allocation: String?
        for (role, leaf, path) in roles {
            let components = (path as NSString).pathComponents
            let tail = Array(components.suffix(5))
            guard tail.count == 5, tail[0] == "trim", isHex(tail[1], count: 32),
                  tail[2].hasPrefix("state-"), !tail[2].dropFirst(6).isEmpty,
                  tail[2].dropFirst(6).utf8.allSatisfy({ (48...57).contains($0) }),
                  tail[3] == role, tail[4] == leaf, components.count > 5,
                  allocation == nil || allocation == tail[1] else {
                throw InstallerProblem(code: "review_folders_unavailable")
            }
            allocation = tail[1]
            let base = NSString.path(withComponents: Array(components.dropLast(5)))
            parents.append(base)
        }
        return Locations(program: program, data: parents[0], state: parents[1],
                         cache: parents[2], logs: parents[3])
    }

    func approvalArguments(for action: SetupAction) throws -> [String] {
        // Setup binds in-place operations to their recorded storage.
        let args = ["--program-dir", program]
        guard action.createsStorage else { return args }

        // Setup owns every new allocation beneath these reviewed parents.
        let parents = try storageParents()
        return args + ["--data-dir", parents.data, "--state-dir", parents.state,
                       "--cache-dir", parents.cache, "--logs-dir", parents.logs]
    }
}

struct Installed: Decodable {
    let version, program, cli: String

    func matches(version expectedVersion: String, program expectedProgram: String) -> Bool {
        version == expectedVersion && program == expectedProgram && cli == program + clientSuffix
    }
}

struct NativeResult: Decodable {
    let schema, state, packageVersion: String
    let action: SetupAction?
    let locations: Locations?
    let installed: Installed?
    let summary, damage: String?
    let blockers: [String]?
    let needsAcknowledgement: Bool?
    let code, message: String?
    let placementKind, settingsReviewSHA256: String?

    enum CodingKeys: String, CodingKey {
        case schema, state, action, locations, installed, summary, damage, blockers, code, message
        case packageVersion = "package_version"
        case needsAcknowledgement = "needs_acknowledgement"
        case placementKind = "placement_kind"
        case settingsReviewSHA256 = "settings_review_sha256"
    }
}

struct InstallerProblem: Error {
    let code: String
}

let terminalReviewPrefix = "__AIRK_MAC_TERMINAL_REVIEW__="

struct Review {
    let version: String
    let action: SetupAction
    let locations: Locations
    let installed: Installed?
    let summary: String
    let details: String
    let blockers: [String]
    let needsAcknowledgement: Bool
    let terminalOutput: String
    let resultAction: SetupAction
    let terminalReview: String
    private let settingsReviewSHA256: String?

    init(result: NativeResult, version: String, transcript: Transcript) throws {
        guard result.state == "reviewed", let action = result.action,
              let locations = result.locations, locations.valid, let summary = result.summary,
              !summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              let blockers = result.blockers, let acknowledgement = result.needsAcknowledgement else {
            throw InstallerProblem(code: "review_unconfirmed")
        }
        if action == .newSettings {
            guard let digest = result.settingsReviewSHA256, isHex(digest, count: 64),
                  let kind = result.placementKind.flatMap(SetupAction.init(rawValue:)),
                  kind == .repair || kind == .upgrade else {
                throw InstallerProblem(code: "settings_review_unconfirmed")
            }
            settingsReviewSHA256 = digest
            resultAction = kind
        } else {
            if let digest = result.settingsReviewSHA256 {
                guard isHex(digest, count: 64), action == .repair || action == .upgrade else {
                    throw InstallerProblem(code: "settings_review_unconfirmed")
                }
            }
            settingsReviewSHA256 = result.settingsReviewSHA256
            resultAction = action.resultAction
        }
        if action == .reuse,
           result.installed?.matches(version: version, program: locations.program) != true {
            throw InstallerProblem(code: "reuse_unconfirmed")
        }
        self.version = version
        self.action = action
        self.locations = locations
        installed = result.installed
        self.summary = summary
        details = [result.damage ?? "", transcript.details].filter { !$0.isEmpty }.joined(separator: "\n\n")
        self.blockers = blockers
        needsAcknowledgement = acknowledgement
        terminalOutput = transcript.output
        let tokens = transcript.errors.components(separatedBy: .newlines)
            .filter { $0.hasPrefix(terminalReviewPrefix) }
            .map { String($0.dropFirst(terminalReviewPrefix.count)) }
        if tokens.count == 1, let token = tokens.first, isHex(token, count: 64) {
            terminalReview = token
        } else {
            terminalReview = "skip"
        }
    }

    var reviewFolders: Locations {
        action.createsStorage ? (try? locations.storageParents()) ?? locations : locations
    }

    func canApprove(acceptsNewSettings: Bool) -> Bool {
        blockers.isEmpty && !needsAcknowledgement && action != .reuse && action != .unsupported &&
            (action != .newSettings || acceptsNewSettings)
    }

    func approvedArguments(acceptsNewSettings: Bool = false) throws -> [String] {
        guard canApprove(acceptsNewSettings: acceptsNewSettings) else {
            throw InstallerProblem(code: "setup_approval_unavailable")
        }
        let alias = action == .install ? ["--no-cli-alias"] : []
        let settings = ["--expect-settings-review-sha256", settingsReviewSHA256 ?? "none"]
        return ["--silent", "--approve", action.rawValue] + alias + settings +
            (try locations.approvalArguments(for: action))
    }
}

struct Completed {
    let installed: Installed
    let locations: Locations
    let summary: String
    let details: String
    let terminalOutput: String
    let reused: Bool
    let warnings: String
    let reviewedLocations: Locations
    let locationsChanged: Bool

    init(reusing review: Review) throws {
        guard review.action == .reuse, review.blockers.isEmpty, !review.needsAcknowledgement,
              let installed = review.installed else {
            throw InstallerProblem(code: "reuse_unconfirmed")
        }
        self.installed = installed
        locations = review.locations
        summary = review.summary
        details = review.details
        terminalOutput = review.terminalOutput
        reused = true
        warnings = ""
        reviewedLocations = review.locations
        locationsChanged = false
    }

    init(result: NativeResult, review: Review, transcript: Transcript) throws {
        guard result.state == "complete", result.action == review.resultAction,
              let locations = result.locations, locations.valid,
              let installed = result.installed,
              installed.matches(version: review.version, program: locations.program),
              let summary = result.summary,
              !summary.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            throw InstallerProblem(code: "setup_completion_unconfirmed")
        }
        self.installed = installed
        self.locations = locations
        self.summary = summary
        details = transcript.details
        terminalOutput = transcript.output
        reused = false
        warnings = completedSetupWarnings(transcript.visibleErrors, repeatingSummary: summary)
        reviewedLocations = review.reviewFolders
        if review.action.createsStorage {
            locationsChanged = (try? locations.storageParents()) != reviewedLocations
        } else {
            locationsChanged = locations != reviewedLocations
        }
    }
}

func validPath(_ path: String) -> Bool {
    path.hasPrefix("/") && path.count > 1 && !path.hasSuffix("/") &&
    path.unicodeScalars.allSatisfy { !CharacterSet.controlCharacters.contains($0) } &&
    path.dropFirst().split(separator: "/", omittingEmptySubsequences: false)
        .allSatisfy { !$0.isEmpty && $0 != "." && $0 != ".." }
}

func isHex(_ value: String, count: Int) -> Bool {
    value.utf8.count == count && value.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
}

struct InstallerDisk {
    let root: URL
    let digest: String
    var script: URL { root.appendingPathComponent(wrapperName) }

    func verify(answeringReview: Bool = false) throws {
        guard FileManager.default.fileExists(atPath: root.path) else {
            throw InstallerProblem(code: "installer_disk_ejected")
        }
        let properties = try root.resourceValues(forKeys: [
            .volumeURLKey, .volumeIsLocalKey, .volumeIsReadOnlyKey, .isDirectoryKey
        ])
        guard let volume = properties.volume,
              volume.resolvingSymlinksInPath().path == root.resolvingSymlinksInPath().path,
              root.path != "/", properties.volumeIsLocal == true,
              properties.volumeIsReadOnly == true, properties.isDirectory == true else {
            throw InstallerProblem(code: answeringReview ? "installer_disk_ejected" : "installer_disk_unavailable")
        }
        let bytes = try readRegular(script, limit: resultLimit, privateOwner: false)
        let hash = SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined()
        guard hash == digest else { throw InstallerProblem(code: "installer_script_changed") }
    }

    static func locate(near bundle: URL, digest: String) -> InstallerDisk? {
        let adjacent = InstallerDisk(root: bundle.deletingLastPathComponent(), digest: digest)
        if (try? adjacent.verify()) != nil { return adjacent }
        let volumes = FileManager.default.mountedVolumeURLs(
            includingResourceValuesForKeys: [.volumeIsLocalKey, .volumeIsReadOnlyKey],
            options: [.skipHiddenVolumes]
        ) ?? []
        return volumes.sorted { $0.path < $1.path }
            .lazy.map { InstallerDisk(root: $0, digest: digest) }
            .first { (try? $0.verify()) != nil }
    }
}

func readRegular(_ url: URL, limit: Int, privateOwner: Bool) throws -> Data {
    let fd = Darwin.open(url.path, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK)
    guard fd >= 0 else { throw InstallerProblem(code: "installer_file_unavailable") }
    let handle = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    var info = stat()
    guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG,
          info.st_nlink == 1, info.st_size > 0, info.st_size <= limit,
          !privateOwner || (info.st_uid == geteuid() && info.st_mode & 0o077 == 0),
          let bytes = try handle.read(upToCount: limit + 1),
          bytes.count == info.st_size else {
        throw InstallerProblem(code: "installer_file_unverified")
    }
    return bytes
}

private final class Capture: @unchecked Sendable {
    private let lock = NSLock()
    private var data = Data()
    private var clipped = false
    private var deadline: DispatchTime?

    func drain(_ pipe: Pipe) {
        let fd = pipe.fileHandleForReading.fileDescriptor
        var descriptor = pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
        var bytes = [UInt8](repeating: 0, count: 16 * 1024)
        while !expired() {
            if Darwin.poll(&descriptor, 1, 100) <= 0 { continue }
            let count = bytes.withUnsafeMutableBytes { Darwin.read(fd, $0.baseAddress, $0.count) }
            if count <= 0 {
                if count < 0 && errno == EINTR { continue }
                return
            }
            lock.lock()
            let retain = min(count, max(0, 512 * 1024 - data.count))
            data.append(contentsOf: bytes.prefix(retain))
            clipped = clipped || retain < count
            lock.unlock()
        }
    }

    private func expired() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return deadline.map { DispatchTime.now() >= $0 } ?? false
    }

    func finish(after interval: DispatchTimeInterval) {
        lock.lock()
        deadline = .now() + interval
        lock.unlock()
    }

    func text() -> String {
        lock.lock()
        defer { lock.unlock() }
        return String(decoding: data, as: UTF8.self) + (clipped ? "\n[Output truncated.]" : "")
    }
}

struct Transcript {
    let status: Int32
    let output, errors: String

    /// The review observation is for the approving run, not for people.
    var visibleErrors: String {
        guard errors.contains(terminalReviewPrefix) else { return errors }
        return errors.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
            .filter { !$0.hasPrefix(terminalReviewPrefix) }.joined(separator: "\n")
    }

    var details: String {
        [visibleErrors, output].filter { !$0.isEmpty }.joined(separator: "\n\n")
    }
}

struct Invocation {
    let transcript: Transcript
    let result: NativeResult?

    init(transcript: Transcript, bytes: Data?, version: String) {
        self.transcript = transcript
        let decoded = bytes.flatMap { data -> NativeResult? in
            guard data.count <= resultLimit else { return nil }
            return try? JSONDecoder().decode(NativeResult.self, from: data)
        }
        result = decoded.flatMap {
            $0.schema == "airk-installer-result/1" && $0.packageVersion == version ? $0 : nil
        }
    }
}

#if !AIRK_INSTALLER_SNAPSHOTS
final class ReviewCancellation: @unchecked Sendable {
    private let lock = NSLock()
    private var process: Process?
    private var reason: String?

    func start(_ process: Process) throws {
        lock.lock()
        defer { lock.unlock() }
        if let reason { throw InstallerProblem(code: reason) }
        try process.run()
        self.process = process
    }

    func stop(_ code: String = "review_cancelled") {
        lock.lock()
        defer { lock.unlock() }
        guard reason == nil else { return }
        reason = code
        guard let process, process.isRunning else { return }
        process.terminate()
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + .seconds(2)) { [weak self] in
            self?.terminateUnresponsiveCheck()
        }
    }

    private func terminateUnresponsiveCheck() {
        lock.lock()
        defer { lock.unlock() }
        if let process, process.isRunning { _ = Darwin.kill(process.processIdentifier, SIGKILL) }
    }

    func finished() -> String? {
        lock.lock()
        defer { lock.unlock() }
        process = nil
        return reason
    }
}

private func nativeTemporaryDirectory() throws -> URL {
    let size = confstr(_CS_DARWIN_USER_TEMP_DIR, nil, 0)
    guard size > 1, size <= 4096 else {
        throw InstallerProblem(code: "installer_result_folder_unavailable")
    }
    var buffer = [CChar](repeating: 0, count: size)
    guard confstr(_CS_DARWIN_USER_TEMP_DIR, &buffer, size) == size else {
        throw InstallerProblem(code: "installer_result_folder_unavailable")
    }
    let url = URL(fileURLWithPath: String(cString: buffer), isDirectory: true).resolvingSymlinksInPath()
    var info = stat()
    guard lstat(url.path, &info) == 0, info.st_mode & S_IFMT == S_IFDIR,
          info.st_uid == geteuid(), info.st_mode & 0o022 == 0 else {
        throw InstallerProblem(code: "installer_result_folder_unavailable")
    }
    return url
}

struct InstallerBridge {
    let disk: InstallerDisk
    let version: String

    func review(cancellation: ReviewCancellation = ReviewCancellation(), timeout: Int = 90) throws -> Invocation {
        try run(["--review"], cancellation: cancellation, timeout: timeout)
    }

    func apply(_ review: Review, acceptsNewSettings: Bool = false) throws -> Invocation {
        guard review.version == version else { throw InstallerProblem(code: "review_version_changed") }
        let arguments = try review.approvedArguments(acceptsNewSettings: acceptsNewSettings)
        let activity = ProcessInfo.processInfo.beginActivity(options: .idleSystemSleepDisabled,
                                                             reason: "Finishing AIRK setup")
        defer { ProcessInfo.processInfo.endActivity(activity) }
        return try run(arguments, approvedTerminalReview: review.terminalReview)
    }

    func restoreSettings() throws -> Invocation {
        let activity = ProcessInfo.processInfo.beginActivity(options: .idleSystemSleepDisabled,
                                                             reason: "Restoring AIRK folders")
        defer { ProcessInfo.processInfo.endActivity(activity) }
        return try run(["--restore-settings"], deliversResult: false)
    }

    private func run(_ arguments: [String], cancellation: ReviewCancellation? = nil,
                     timeout: Int = 0, deliversResult: Bool = true,
                     approvedTerminalReview: String? = nil) throws -> Invocation {
        try disk.verify(answeringReview: cancellation == nil)
        let temporary = try nativeTemporaryDirectory()
        let tmp = temporary.appendingPathComponent("airk-installer.XXXXXX")
        var template = Array(tmp.path.utf8CString)
        guard let directory = template.withUnsafeMutableBufferPointer({ buffer -> URL? in
            guard let base = buffer.baseAddress, mkdtemp(base) != nil else { return nil }
            return URL(fileURLWithPath: String(cString: base), isDirectory: true)
        }) else {
            throw InstallerProblem(code: errno == ENOSPC ? "installer_no_space" : "installer_result_folder_unavailable")
        }

        let target = directory.appendingPathComponent("result.json")
        defer {
            // The wrapper owns its separate recovery tree. This directory holds only delivery.
            _ = unlink(target.path)
            _ = rmdir(directory.path)
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/bash")
        process.arguments = [disk.script.path] + arguments + (deliversResult ? ["--result", target.path] : [])
        process.currentDirectoryURL = disk.root
        var environment = ["HOME": NSHomeDirectory(), "PATH": osPath, "TMPDIR": temporary.path]
        environment["ZDOTDIR"] = ProcessInfo.processInfo.environment["ZDOTDIR"]
        if cancellation != nil { environment["AIRK_MAC_APP_TERMINAL_REVIEW"] = "1" }
        environment["AIRK_MAC_APPROVED_TERMINAL_REVIEW"] = approvedTerminalReview
        process.environment = environment
        process.standardInput = FileHandle.nullDevice
        let stdout = Pipe(), stderr = Pipe()
        process.standardOutput = stdout
        process.standardError = stderr
        let timer = cancellation.map { token in
            DispatchWorkItem { token.stop("review_timed_out") }
        }
        if let cancellation, let timer {
            try cancellation.start(process)
            DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + .seconds(timeout), execute: timer)
        } else {
            try process.run()
        }
        try? stdout.fileHandleForWriting.close()
        try? stderr.fileHandleForWriting.close()

        let group = DispatchGroup(), output = Capture(), errors = Capture()
        DispatchQueue.global(qos: .utility).async(group: group) { output.drain(stdout) }
        DispatchQueue.global(qos: .utility).async(group: group) { errors.drain(stderr) }
        process.waitUntilExit()
        timer?.cancel()
        let cancelled = cancellation?.finished()
        let drainTime: DispatchTimeInterval = cancelled == nil ? .seconds(3) : .milliseconds(100)
        output.finish(after: drainTime)
        errors.finish(after: drainTime)
        group.wait()
        if let cancelled { throw InstallerProblem(code: cancelled) }
        let transcript = Transcript(status: process.terminationStatus,
                                    output: output.text(), errors: errors.text())
        let bytes = try? readRegular(target, limit: resultLimit, privateOwner: true)
        return Invocation(transcript: transcript, bytes: bytes, version: version)
    }
}

#endif

struct TerminalLine {
    let text: String
    var copy: String?
}

func shellQuote(_ path: String) -> String {
    "'" + path.replacingOccurrences(of: "'", with: "'\\''") + "'"
}

func terminalLines(output: String, cli: String, home: String = NSHomeDirectory()) -> [TerminalLine] {
    let actions = ["service status", "service start", "open", "open workbench"]
    let fallback = actions.map { "\(shellQuote(cli)) \($0)" }
    let link = home + "/.local/bin/airk"
    let pointsToClient = URL(fileURLWithPath: link).resolvingSymlinksInPath().path == cli
    let candidates = actions.map { "\(shellQuote(link)) \($0)" }
    let lines = output.components(separatedBy: "\n").map {
        $0.hasSuffix("\r") ? String($0.dropLast()) : $0
    }
    if let start = lines.lastIndex(of: "Try AIRK in Terminal"),
       let end = lines[(start + 1)...].firstIndex(of: "For VS Code, add the AIRK extension. It reuses this installation.") {
        let block = Array(lines[(start + 1)...end])
        let commands = block.filter { $0.hasPrefix("  '") }.map { String($0.dropFirst(2)) }
        if commands == fallback || (pointsToClient && commands == candidates) {
            let commandDir = URL(fileURLWithPath: commands == fallback ? cli : link).deletingLastPathComponent().path
            let export = "export PATH=\(shellQuote(commandDir)):\"$PATH\""
            return block.filter { !$0.isEmpty }.map { line in
                let candidate = String(line.dropFirst(2))
                let copyable = line.hasPrefix("  ") && (commands.contains(candidate) || candidate == export)
                return TerminalLine(text: copyable ? candidate : line, copy: copyable ? candidate : nil)
            }
        }
    }
    return fallback.map { TerminalLine(text: $0, copy: $0) }
}
