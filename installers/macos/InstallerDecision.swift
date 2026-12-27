// SPDX-License-Identifier: Apache-2.0
import Foundation

enum NoticeKind {
    case wrongDisk, ejected, noSpace, notStarted, timedOut, blocked, removal, changed
    case failed, unconfirmed, cancelled, checkCancelled, checkTimedOut, unsupportedAction, settingsInterrupted
}

enum InstallerPage {
    case checking(String)
    case chooseDisk
    case review(Review)
    case applying(SetupAction)
    case restoring
    case finished(Completed)
    case notice(NoticeKind, String, text: String = "")
}

// Native refusals put stable codes on their own lines or before a colon.
func installerSentences(_ text: String) -> String {
    func isCode(_ value: String) -> Bool {
        value.range(of: #"^[a-z][a-z0-9]*_[a-z0-9_]+$"#, options: .regularExpression) != nil
    }
    return text.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        .compactMap { line -> String? in
            var sentence = line
            for prefix in ["AIRK installer: ", "Error: "] where sentence.hasPrefix(prefix) {
                sentence = String(sentence.dropFirst(prefix.count))
            }
            let trimmed = sentence.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix(terminalReviewPrefix) || isCode(trimmed) ||
                trimmed.range(of: #"^Exit [0-9]+$"#, options: .regularExpression) != nil {
                return nil
            }
            var message = trimmed
            while let colon = message.firstIndex(of: ":"), isCode(String(message[..<colon])) {
                message = message[message.index(after: colon)...].trimmingCharacters(in: .whitespaces)
            }
            return message == trimmed ? line : message
        }.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
}

// These are diagnostics emitted during normal Setup preparation. Suppress only
// the recognized shapes on success; Details always keeps the original stream.
private let resumeSetup = " __airk_role setup --operation "

func recoveryInstruction(_ line: String) -> (command: String, canCopy: Bool)? {
    let command = line.trimmingCharacters(in: .whitespaces)
    // Both arguments use Setup's POSIX single-quote form (including embedded apostrophes).
    let quotedPath = #"'/[^'\r\n]*(?:(?:'"'"'|'\\'')[^'\r\n]*)*"#
    let operation = quotedPath + #"/operation-request\.json'"#
    let native = "(?:AIRK_MAC_SKIP_TERMINAL_PATH=1 )?" + quotedPath + #"/airksvc'"# + resumeSetup + operation
    let wrapper = quotedPath + #"/Install AIRK\.command' --resume "# + operation
    let relativeWrapper = #"'\./Install AIRK\.command' --resume "# + operation
    if command.range(of: "^(" + native + "|" + wrapper + ")$", options: .regularExpression) != nil {
        return (command, true)
    }
    if command.range(of: "^" + relativeWrapper + "$", options: .regularExpression) != nil {
        return (command, false)
    }
    return nil
}

func completedSetupWarnings(_ text: String, repeatingSummary summary: String? = nil) -> String {
    let lines = text.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
    let summaryLines = summary?.replacingOccurrences(of: "\r\n", with: "\n")
        .trimmingCharacters(in: .newlines).components(separatedBy: "\n") ?? []
    let savedFolders = summaryLines.dropFirst().prefix { !$0.isEmpty }
    let duplicateSettings = savedFolders.first?.hasPrefix("Setup kept the earlier folder") == true
        ? ["AIRK uses new settings."] + savedFolders : []
    var duplicateIndexNotices = Set(summaryLines.filter {
        $0.hasPrefix("AIRK cannot rebuild the index") ||
            $0.hasPrefix("AIRK has not indexed this folder yet:") ||
            $0.hasPrefix("AIRK has not indexed these folders yet:")
    })
    for (line, indexes) in zip(summaryLines, summaryLines.dropFirst())
        where line == "AIRK queued these indexes for rebuilding. Check their status in AIRK Management."
            && indexes.hasPrefix("Indexes: ") {
        duplicateIndexNotices.insert("\(line) \(indexes)")
    }
    let detailFields: Set = ["  restarts_old_service: true", "  restarts_old_service: false"]
    let hasFullList = lines.contains(where: detailFields.contains) && !lines.contains {
        $0.range(of: #"^  - and [0-9]+ more(?: folders)?$"#, options: .regularExpression) != nil
    }
    var visible: [String] = []
    var startupObservations: Set<String> = []
    var index = 0
    while index < lines.count {
        let line = lines[index]
        let next = index + 1 < lines.count ? lines[index + 1] : ""
        if !duplicateSettings.isEmpty, lines[index...].starts(with: duplicateSettings) {
            index += duplicateSettings.count
            continue
        }
        if line == "If setup is interrupted, run the same installer again or finish the original operation with:",
           next.contains(resumeSetup), recoveryInstruction(next) != nil {
            index += 2
            continue
        }
        if hasFullList, line == "Files kept in place and other setup observations",
           next.range(of: #"^  - Other setup observations in the report: [0-9]+\.$"#,
                      options: .regularExpression) != nil, index + 2 < lines.count,
           lines[index + 2].hasPrefix("Summary only. Full details: /") {
            index += 3
            continue
        }
        switch line {
        case _ where detailFields.contains(line) || duplicateIndexNotices.contains(line): break
        case "":
            if visible.last != "" { visible.append(line) }
        default:
            if !line.hasPrefix("AIRK sign-in startup: not verified: ") || startupObservations.insert(line).inserted {
                visible.append(line)
            }
        }
        index += 1
    }
    return visible.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
}

// What native Setup confirmed about a new Terminal window. Both sentences come
// from it as whole lines.
private let terminalResults = [
    "New Terminal windows already know the airk command.",
    "Another command uses the name airk. Use the full path in Try AIRK in Terminal."
]

extension Completed {
    /// The text below the heading. The summary of a reused installation offers
    /// a repair that this window cannot make and can name files, so only an
    /// exact Terminal result is taken from it. Details keep the whole summary.
    var outcome: String {
        guard reused else { return summary }
        let lines = summary.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        let result = terminalResults.first { lines.contains($0) }
        return ["It passed its check. Nothing was changed.", result].compactMap { $0 }.joined(separator: "\n")
    }
}

enum InstallerDecision {
    case show(InstallerPage)
    case reviewAgain

    static func assess(_ invocation: Invocation, version: String, after review: Review? = nil) -> InstallerDecision {
        let result = invocation.result
        let status = invocation.transcript.status
        let details = ["Exit \(status)", result?.code ?? "", result?.message ?? "",
                       result?.summary ?? "", invocation.transcript.details]
            .filter { !$0.isEmpty }.joined(separator: "\n\n")

        func notice(_ kind: NoticeKind) -> InstallerDecision {
            var sentences: [String] = []
            let reviewText = result?.state == "reviewed" ? [result?.summary ?? "", result?.damage ?? ""] +
                (result?.blockers ?? []) : []
            let failureText = result?.state == "failed" ? result?.message ?? "" : ""
            for text in reviewText + [invocation.transcript.errors, failureText] {
                let message = installerSentences(text)
                if !message.isEmpty && !sentences.contains(where: { $0.contains(message) }) {
                    sentences.append(message)
                }
            }
            return .show(.notice(kind, details, text: sentences.joined(separator: "\n\n")))
        }

        let pendingSettings = "settings_reset_interrupted"
        let externalText = [invocation.transcript.errors, result?.message ?? ""] + (result?.blockers ?? [])
        if result?.code == pendingSettings || externalText.contains(where: { text in
            text.split(whereSeparator: \.isNewline).contains { line in
                let value = line.trimmingCharacters(in: .whitespaces)
                return ["", "Error: ", "AIRK installer: "].contains { prefix in
                    value == prefix + pendingSettings || value.hasPrefix(prefix + pendingSettings + ":")
                }
            }
        }) {
            return .show(.notice(.settingsInterrupted, details))
        }

        if let review {
            if status == 13 { return notice(.unconfirmed) }
            // A rejected second plan has never started placement. The wrapper
            // withdraws reviewed results before applying any changes.
            let reviewRejected = invocation.transcript.errors.split(separator: "\n").contains {
                $0.hasPrefix("AIRK installer: setup_action_changed: ")
            }
            if (status != 0 && (result?.state == "reviewed" || reviewRejected)) ||
                result?.code == "setup_review_changed" || result?.code == "setup_action_changed" {
                return .show(.notice(.changed, details))
            }
            if result?.state == "failed" { return notice(.failed) }
            guard status == 0, let result else { return notice(.unconfirmed) }
            if result.state == "reviewed", result.action == .reuse { return .reviewAgain }
            do {
                return .show(.finished(try Completed(result: result, review: review, transcript: invocation.transcript)))
            } catch {
                return notice(.unconfirmed)
            }
        }

        guard status == 0, let result, result.state == "reviewed" else {
            return notice(.blocked)
        }
        if result.action == .unsupported {
            return .show(.notice(.unsupportedAction, details))
        }
        do {
            let verified = try Review(result: result, version: version, transcript: invocation.transcript)
            if verified.needsAcknowledgement {
                return notice(.removal)
            }
            if !verified.blockers.isEmpty {
                return notice(.blocked)
            }
            if verified.action == .reuse {
                return .show(.finished(try Completed(reusing: verified)))
            }
            _ = try verified.locations.approvalArguments(for: verified.action)
            return .show(.review(verified))
        } catch {
            return notice(.blocked)
        }
    }

    static func afterRestore(_ outcome: Result<Invocation, Error>) -> InstallerDecision {
        switch outcome {
        case .success(let invocation) where invocation.transcript.status == 0:
            return .reviewAgain
        case .success(let invocation):
            let stream = invocation.transcript.errors
            let message = installerSentences(stream)
            let busy = "another AIRK Service setup or uninstall is running for this user"
            if message == "Error: " + busy {
                return .show(.notice(.settingsInterrupted, invocation.transcript.details, text: busy))
            }
            return .show(.notice(.settingsInterrupted, invocation.transcript.details,
                                 text: message.isEmpty ? "Open Details to see why the folders could not be restored." : message))
        case .failure(let error):
            let code = (error as? InstallerProblem)?.code
            let message: String
            switch code {
            case "installer_disk_ejected": message = "Open the AIRK disk image again before restoring the folders."
            case "installer_no_space": message = "Free some space, then try restoring the folders again."
            case "installer_disk_unavailable", "installer_script_changed":
                message = "Open the matching AIRK disk image before restoring the folders."
            default: message = "Setup could not start restoring the folders. Open Details for more information."
            }
            return .show(.notice(.settingsInterrupted, code ?? error.localizedDescription, text: message))
        }
    }

    static func couldNotStart(_ error: Error, afterAttempt: Bool = false) -> InstallerPage {
        let code = (error as? InstallerProblem)?.code
        let notice: NoticeKind
        switch code {
        case "review_cancelled": notice = afterAttempt ? .checkCancelled : .cancelled
        case "review_timed_out": notice = afterAttempt ? .checkTimedOut : .timedOut
        case "installer_disk_ejected": notice = .ejected
        case "installer_no_space": notice = .noSpace
        case "installer_disk_unavailable", "installer_script_changed",
             "installer_file_unavailable", "installer_file_unverified": notice = .wrongDisk
        default:
            let underlying = error as NSError
            notice = underlying.domain == NSCocoaErrorDomain && underlying.code == NSFileWriteOutOfSpaceError ?
                .noSpace : .notStarted
        }
        return .notice(notice, code ?? error.localizedDescription)
    }
}
