// SPDX-License-Identifier: Apache-2.0
import AppKit

extension NoticeKind {
    var title: String {
        switch self {
        case .wrongDisk: return "This installer doesn’t match the AIRK disk."
        case .ejected: return "The AIRK disk was ejected."
        case .noSpace: return "The Mac is out of space for setup."
        case .notStarted: return "AIRK setup couldn’t start."
        case .timedOut, .checkTimedOut: return "The installation check took too long."
        case .blocked: return "Setup can’t continue yet."
        case .removal: return "Removing earlier installations needs separate approval."
        case .changed: return "The installation changed."
        case .unsupportedAction: return "This installer can’t continue with the setup offered."
        case .failed: return "AIRK setup didn’t finish."
        case .unconfirmed: return "AIRK couldn’t confirm the result."
        case .cancelled: return "Setup cancelled. Nothing was changed."
        case .checkCancelled: return "The check was cancelled."
        case .settingsInterrupted: return "Setup was interrupted"
        }
    }

    var explanation: String {
        switch self {
        case .wrongDisk: return "Choose the matching disk image or download a fresh installer for this Mac."
        case .ejected: return "Open the AIRK disk image again, then choose the disk."
        case .noSpace: return "Free some space, then check again."
        case .notStarted: return "Check again. If setup still can’t start, copy Details when reporting the problem."
        case .timedOut: return "Nothing was changed. Check again to review this Mac."
        case .checkTimedOut: return "Check again to review this Mac."
        case .blocked: return "Open Details to see what needs attention before you try again."
        case .removal: return "Review the earlier installations in Details. Use the command instructions in GUIDE.txt on the AIRK disk image to continue."
        case .changed: return "Review it again before continuing."
        case .settingsInterrupted:
            return "The last Setup stopped while it was changing your settings. AIRK's folders must go back to their places before you can continue. Nothing is deleted."
        case .unsupportedAction: return "Download the current AIRK installer and review this Mac again."
        case .failed: return "Open Details for information about what stopped setup."
        case .unconfirmed: return "Setup may have made changes. Check the installation before trying again."
        case .cancelled, .checkCancelled: return ""
        }
    }
}

extension InstallerPage {
    var detailText: String {
        switch self {
        case .review(let review):
            let supporting = withoutTerminal(review.details)
                .replacingOccurrences(of: normalized(review.summary), with: "")
                .replacingOccurrences(of: "Review finished. Nothing was changed.", with: "")
            return parts(folderDetails(review.locations), supporting)
        case .finished(let result):
            let supporting = withoutTerminal(result.details)
                .replacingOccurrences(of: normalized(result.summary), with: "")
                .replacingOccurrences(of: "Review finished. Nothing was changed.", with: "")
            return parts(folderDetails(result.locations), result.summary, supporting)
        case .notice(_, let message, _):
            return withoutTerminal(message)
        default:
            return ""
        }
    }
}

enum InstallerControl {
    case cancel, close, chooseDisk, approve, checkAgain, management, details, copyDetails, terminal
    case copy(String)
    case toggleSettingsAgreement, restoreFolders
}

private func normalized(_ text: String) -> String {
    text.replacingOccurrences(of: "\r\n", with: "\n")
}

private func parts(_ sections: String...) -> String {
    sections.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
        .filter { !$0.isEmpty }.joined(separator: "\n\n")
}

private func withoutTerminal(_ text: String) -> String {
    let normalized = normalized(text)
    guard let start = normalized.range(of: "\nTry AIRK in Terminal\n") else { return normalized }
    let end = normalized.range(of: "\nFor VS Code, add the AIRK extension. It reuses this installation.",
                               range: start.upperBound..<normalized.endIndex)?.upperBound
    return String(normalized[..<start.lowerBound]) + (end.map { String(normalized[$0...]) } ?? "")
}

private func folderDetails(_ locations: Locations) -> String {
    locations.labeled.map { "\($0.0)  \($0.1)" }.joined(separator: "\n")
}

private final class InstallerButton: NSButton {
    private let handler: () -> Void
    private let prominent: Bool

    init(_ title: String, prominent: Bool, key: String, handler: @escaping () -> Void) {
        self.handler = handler
        self.prominent = prominent
        super.init(frame: .zero)
        self.title = title
        bezelStyle = .rounded
        if prominent {
            isBordered = false
            wantsLayer = true
            layer?.cornerRadius = 6
            layer?.backgroundColor = NSColor(srgbRed: 0.16, green: 0.35, blue: 0.77, alpha: 1).cgColor
            attributedTitle = NSAttributedString(string: title, attributes: [
                .font: NSFont.systemFont(ofSize: NSFont.systemFontSize, weight: .semibold),
                .foregroundColor: NSColor.white
            ])
            focusRingType = .exterior
        }
        keyEquivalent = key
        target = self
        action = #selector(performAction)
        setContentHuggingPriority(.required, for: .horizontal)
        setContentCompressionResistancePriority(.required, for: .horizontal)
    }

    required init?(coder: NSCoder) { return nil }

    override var intrinsicContentSize: NSSize {
        let size = super.intrinsicContentSize
        return prominent ? NSSize(width: size.width + 24, height: max(size.height, 27)) : size
    }

    override func highlight(_ flag: Bool) {
        super.highlight(flag)
        if prominent { layer?.opacity = flag ? 0.75 : 1 }
    }

    @objc private func performAction() { handler() }
}

private final class ScrollDocument: NSView {
    override var isFlipped: Bool { true }
}

struct InstallerView {
    static let width: CGFloat = 700
    private static let margin: CGFloat = 24
    private var lineWidth: CGFloat { Self.width - 2 * Self.margin - 16 }
    private var bodyFont: NSFont {
        let system = NSFont.preferredFont(forTextStyle: .body, options: [:])
        return NSFont.systemFont(ofSize: max(13, system.pointSize) * textScale)
    }

    let page: InstallerPage
    var details = false
    var terminal = false
    var feedback = ""
    var managementFailed = false
    var settingsAccepted = false
    var textScale: CGFloat = 1
    var icon: NSImage? = nil
    var home = NSHomeDirectory()
    var snapshotTerminalLines: [TerminalLine]? = nil
    var maximumHeight: CGFloat = 690
    let act: (InstallerControl) -> Void

    func make() -> NSView {
        let width = Self.width - 2 * Self.margin
        let body = vertical(spacing: 13, width: lineWidth)
        var actions: [NSView] = []
        switch page {
        case .checking(let title):
            heading(title, in: body)
            progress(in: body)
            actions = [button("Cancel", .cancel, key: "\u{1b}")]
        case .chooseDisk:
            heading("Choose the AIRK disk", in: body)
            paragraph("Open the disk image you downloaded. Select the AIRK disk in Locations, then click Choose.", in: body)
            actions = [button("Cancel", .cancel, key: "\u{1b}"), button("Choose Disk…", .chooseDisk, primary: true)]
        case .review(let review):
            reviewBody(review, in: body)
            let enabled = review.canApprove(acceptsNewSettings: settingsAccepted)
            let approve = button(review.action.button, .approve, primary: true,
                                 answersReturn: review.action != .replace && enabled)
            approve.isEnabled = enabled
            approve.alphaValue = enabled ? 1 : 0.45
            actions = [button("Cancel", .cancel, key: "\u{1b}"), approve]
        case .restoring:
            heading("Restoring AIRK folders…", in: body)
            paragraph("Keep this window and the AIRK disk open until the folders are restored.", in: body)
            progress(in: body)
        case .applying(let action):
            heading(action.progress, in: body)
            paragraph("Keep this window and the AIRK disk open until setup finishes.", in: body)
            progress(in: body)
        case .finished(let result):
            finishBody(result, in: body)
            actions = [button("Done", .close)]
        case .notice(let kind, _, let message):
            heading(kind.title, in: body)
            if message.isEmpty {
                paragraph(kind.explanation, in: body, limit: 244)
            } else {
                switch kind {
                case .failed:
                    if message.components(separatedBy: "\n").contains(where: { recoveryInstruction($0) != nil }) {
                        paragraph("Keep the recovery files.", in: body)
                    }
                    recoveryText(message, in: body)
                case .removal:
                    paragraph(message, in: body, limit: 244)
                    paragraph("Use the command instructions in GUIDE.txt on the AIRK disk image to continue.", in: body)
                case .unconfirmed, .settingsInterrupted:
                    paragraph(kind.explanation, in: body)
                    paragraph(message, in: body, limit: 244)
                default:
                    paragraph(message, in: body, limit: 244)
                }
            }
            actions = [button("Close", .close, key: "\u{1b}")]
            switch kind {
            case .settingsInterrupted:
                actions.append(button("Restore Folders", .restoreFolders, primary: true))
            case .wrongDisk, .ejected:
                actions.append(button("Choose Disk…", .chooseDisk, primary: true))
            case .blocked, .changed, .unconfirmed, .noSpace, .notStarted, .timedOut, .checkTimedOut:
                actions.append(button("Check Again", .checkAgain, primary: true))
            default: break
            }
        }

        let detailText = page.detailText
        var tools: [NSView] = []
        if !detailText.isEmpty {
            tools = [button(details ? "Hide Details" : "Details", .details)]
            if details {
                paragraph(detailText, in: body, limit: 180)
                tools.append(button("Copy details", .copyDetails))
            }
        }
        body.layoutSubtreeIfNeeded()
        let bodyHeight = ceil(body.fittingSize.height)

        let footer = vertical(spacing: 9, width: width)
        paragraph(feedback, in: footer, width: width, color: .secondaryLabelColor)
        if !tools.isEmpty || !actions.isEmpty {
            let spacer = NSView()
            spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
            let buttons = NSStackView(views: tools + [spacer] + actions)
            buttons.spacing = 8
            buttons.alignment = .centerY
            buttons.heightAnchor.constraint(greaterThanOrEqualToConstant: 28).isActive = true
            append(buttons, to: footer, width: width)
        }
        let hasFooter = !footer.arrangedSubviews.isEmpty
        let footerHeight = hasFooter ? ceil(footer.fittingSize.height) : 0
        let footerGap: CGFloat = hasFooter ? 17 : 0
        let bodyVisible = min(bodyHeight, maximumHeight - 2 * Self.margin - footerHeight - footerGap)
        let height = 2 * Self.margin + bodyVisible + footerGap + footerHeight
        let root = NSView(frame: NSRect(x: 0, y: 0, width: Self.width, height: height))
        root.wantsLayer = true
        root.layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
        let bodyFrame = NSRect(x: Self.margin, y: height - Self.margin - bodyVisible,
                               width: width, height: bodyVisible)
        if bodyVisible < bodyHeight {
            root.addSubview(scroll(body, frame: bodyFrame, documentHeight: bodyHeight))
        } else {
            body.frame = NSRect(origin: bodyFrame.origin, size: NSSize(width: lineWidth, height: bodyHeight))
            root.addSubview(body)
        }
        if hasFooter {
            footer.frame = NSRect(x: Self.margin, y: Self.margin, width: width, height: footerHeight)
            root.addSubview(footer)
        }
        return root
    }

    private func reviewBody(_ review: Review, in body: NSStackView) {
        let title: String
        switch review.action {
        case .install: title = "Install AIRK \(review.version)?"
        case .upgrade: title = "Update AIRK to \(review.version)?"
        case .replace: title = "Replace AIRK\(review.installed.map { " \($0.version)" } ?? "")?"
        case .repair: title = "Repair AIRK \(review.version)?"
        case .newSettings: title = "Start AIRK with new settings?"
        case .reuse: title = "AIRK \(review.version) is already installed."
        case .unsupported: title = NoticeKind.unsupportedAction.title
        }
        heading(title, in: body)
        if review.action == .install {
            paragraph("Setup installs AIRK for this account and starts AIRK Service. It won't change your shell settings or start AIRK at sign-in.", in: body)
        }
        paragraph(review.summary, in: body, limit: 244)
        section(review.action.createsStorage ? "AIRK creates its own folders in:" : "Folders", in: body)
        let folders = vertical(spacing: 7, width: lineWidth)
        let pairWidth = min(168, ceil(9.4 * bodyFont.pointSize))
        for (name, path) in review.reviewFolders.labeled {
            let nameView = text(name, width: pairWidth, color: .secondaryLabelColor)
            let shown = path == home ? "~" : path.hasPrefix(home + "/") ? "~" + path.dropFirst(home.count) : path
            let valueView = text(String(shown), width: lineWidth - pairWidth - 12)
            valueView.setAccessibilityLabel("\(name): \(path)")
            // The full role and path are read together by the value field.
            nameView.setAccessibilityElement(false)
            let row = NSStackView(views: [nameView, valueView])
            row.alignment = .top
            row.spacing = 12
            append(row, to: folders, width: lineWidth)
        }
        append(folders, to: body, width: lineWidth)
        if review.action == .newSettings {
            let agreement = button("I agree to start with new AIRK settings.", .toggleSettingsAgreement)
            agreement.setButtonType(.switch)
            agreement.state = settingsAccepted ? .on : .off
            body.addArrangedSubview(agreement)
        }
    }

    private func finishBody(_ result: Completed, in body: NSStackView) {
        let version = result.installed.version
        heading(result.reused ? "AIRK \(version) is already installed." : "AIRK Service \(version) is installed.", in: body)
        paragraph(result.reused ? "It passed its check. Nothing was changed." : result.summary, in: body, limit: 180)
        paragraph(installerSentences(result.warnings), in: body, limit: 150)
        if result.locationsChanged {
            paragraph("The final locations differ from the review. Open Details to see where AIRK was installed.", in: body)
        }
        body.addArrangedSubview(button("Open AIRK Management", .management, primary: true))
        if managementFailed {
            paragraph("AIRK Management couldn’t open. Try the command below.", in: body)
        }

        let toggle = button("Try AIRK in Terminal", .terminal)
        toggle.isBordered = false
        toggle.font = .systemFont(ofSize: bodyFont.pointSize, weight: .semibold)
        toggle.image = NSImage(systemSymbolName: terminal ? "chevron.down" : "chevron.right",
                               accessibilityDescription: nil)
        toggle.imagePosition = .imageLeading
        toggle.setAccessibilityValue(terminal ? 1 : 0)
        body.addArrangedSubview(toggle)
        guard terminal else { return }

        let parsed = snapshotTerminalLines ?? terminalLines(output: result.terminalOutput, cli: result.installed.cli)
        var lines = parsed
        if parsed.first?.copy != nil {
            let explanation = [
                "Open Terminal and copy one command at a time.",
                "If the service is stopped, run this command to start it.",
                "Open AIRK Management to add or review your folders.",
                "After indexing, go to your folder in Terminal and open Workbench."
            ]
            lines = zip(explanation, parsed).flatMap { [TerminalLine(text: $0.0, copy: nil), $0.1] }
        }
        if managementFailed, let open = lines.first(where: { $0.copy?.hasSuffix(" open") == true }),
           let command = open.copy {
            commandLine(command, in: body)
        }
        let commands = vertical(spacing: 7, width: lineWidth)
        for line in lines {
            if let command = line.copy {
                if managementFailed && command.hasSuffix(" open") { continue }
                commandLine(command, in: commands)
            } else if !managementFailed || line.text != "Open AIRK Management to add or review your folders." {
                paragraph(line.text, in: commands)
            }
        }
        body.addArrangedSubview(commands)
    }

    private func recoveryText(_ message: String, in stack: NSStackView) {
        var lines: [String] = []
        for line in normalized(message).components(separatedBy: "\n") {
            if let recovery = recoveryInstruction(line), recovery.canCopy {
                paragraph(lines.joined(separator: "\n"), in: stack, limit: 244)
                lines.removeAll(keepingCapacity: true)
                commandLine(recovery.command, in: stack)
            } else {
                lines.append(line)
            }
        }
        paragraph(lines.joined(separator: "\n"), in: stack, limit: 244)
    }

    private func vertical(spacing: CGFloat, width: CGFloat) -> NSStackView {
        let stack = NSStackView()
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = spacing
        stack.widthAnchor.constraint(equalToConstant: width).isActive = true
        return stack
    }

    private func append(_ view: NSView, to stack: NSStackView, width: CGFloat) {
        stack.addArrangedSubview(view)
        view.widthAnchor.constraint(equalToConstant: width).isActive = true
    }

    private func heading(_ title: String, in stack: NSStackView) {
        let font = NSFont.systemFont(ofSize: (bodyFont.pointSize + 9), weight: .semibold)
        let image = NSImageView(image: icon ?? NSImage())
        image.imageScaling = .scaleProportionallyUpOrDown
        image.setAccessibilityElement(false)
        image.widthAnchor.constraint(equalToConstant: 42).isActive = true
        image.heightAnchor.constraint(equalToConstant: 42).isActive = true
        let label = text(title, width: lineWidth - 56, font: font)
        let header = NSStackView(views: [image, label])
        header.spacing = 14
        header.alignment = .centerY
        append(header, to: stack, width: lineWidth)
    }

    private func section(_ title: String, in stack: NSStackView) {
        let view = text(title, width: lineWidth,
                        font: .systemFont(ofSize: bodyFont.pointSize, weight: .semibold))
        stack.addArrangedSubview(view)
    }

    private func measured(_ text: String, width: CGFloat, font: NSFont) -> CGFloat {
        let bounds = (text as NSString).boundingRect(
            with: NSSize(width: width, height: 100_000),
            options: [.usesLineFragmentOrigin, .usesFontLeading],
            attributes: [.font: font])
        return max(ceil(font.ascender - font.descender), ceil(bounds.height)) + 2
    }

    private func text(_ value: String, width: CGFloat, font: NSFont? = nil,
                      color: NSColor = .labelColor) -> NSTextField {
        let font = font ?? bodyFont
        let field = NSTextField(wrappingLabelWithString: value)
        field.font = font
        field.textColor = color
        field.isSelectable = true
        field.preferredMaxLayoutWidth = width
        field.widthAnchor.constraint(equalToConstant: width).isActive = true
        field.heightAnchor.constraint(equalToConstant: measured(value, width: width, font: font)).isActive = true
        return field
    }

    private func paragraph(_ value: String, in stack: NSStackView, limit: CGFloat? = nil,
                           width: CGFloat? = nil, color: NSColor = .labelColor) {
        guard !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
        let width = width ?? lineWidth
        let height = measured(value, width: width - 18, font: bodyFont)
        guard let limit, height > limit else {
            stack.addArrangedSubview(text(value, width: width, color: color))
            return
        }
        let area = NSScrollView(frame: NSRect(x: 0, y: 0, width: width, height: limit))
        area.borderType = .bezelBorder
        area.hasVerticalScroller = true
        let content = NSTextView(frame: NSRect(x: 0, y: 0, width: width - 14, height: height + 12))
        content.textContainerInset = NSSize(width: 7, height: 6)
        content.textContainer?.widthTracksTextView = true
        content.textContainer?.heightTracksTextView = false
        content.isEditable = false
        content.isSelectable = true
        content.font = bodyFont
        content.textColor = color
        content.string = value
        if let container = content.textContainer, let layout = content.layoutManager {
            layout.ensureLayout(for: container)
            var size = content.frame.size
            size.height = ceil(layout.usedRect(for: container).height) + 2 * content.textContainerInset.height
            content.setFrameSize(size)
        }
        area.documentView = content
        area.heightAnchor.constraint(equalToConstant: limit).isActive = true
        append(area, to: stack, width: width)
    }

    private func progress(in stack: NSStackView) {
        let progress = NSProgressIndicator()
        progress.style = .bar
        progress.isIndeterminate = true
        progress.startAnimation(nil)
        append(progress, to: stack, width: lineWidth)
    }

    private func commandLine(_ value: String, in stack: NSStackView) {
        let font = NSFont.monospacedSystemFont(ofSize: max(11, bodyFont.pointSize - 1), weight: .regular)
        let command = text(value, width: lineWidth - 131, font: font)
        let copy = button("Copy command", .copy(value))
        copy.setAccessibilityLabel("Copy command \(value)")
        let row = NSStackView(views: [command, copy])
        row.spacing = 12
        row.alignment = .centerY
        append(row, to: stack, width: lineWidth)
    }

    private func button(_ title: String, _ control: InstallerControl, primary: Bool = false,
                        key: String = "", answersReturn: Bool = true) -> InstallerButton {
        let shortcut = primary && answersReturn ? "\r" : key
        return InstallerButton(title, prominent: primary, key: shortcut) { act(control) }
    }

    private func scroll(_ stack: NSStackView, frame: NSRect, documentHeight: CGFloat) -> NSScrollView {
        let scroll = NSScrollView(frame: frame)
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        let document = ScrollDocument(frame: NSRect(x: 0, y: 0, width: lineWidth, height: documentHeight))
        stack.frame = document.bounds
        document.addSubview(stack)
        scroll.documentView = document
        return scroll
    }
}
