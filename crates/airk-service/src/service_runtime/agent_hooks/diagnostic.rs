// SPDX-License-Identifier: Apache-2.0
//! C7: from a completed search or read, name the reachable branches that throw
//! one shared message and the debug line that distinguishes each. Deliver
//! nothing unless that evidence is complete. Decision A19.

use super::{Context, HookReason, HookReply, Wording, admit_legacy_after_read, generated};
use airk_core::agent_assist::hook::Observation;
use airk_core::agent_assist::settings::AssistSettings;
use airk_core::identity::framed_digest;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::time::Instant;

const MAX_PATHS: usize = 8;
const MAX_FILE_BYTES: u64 = 128 * 1024;
const MAX_TOTAL_BYTES: u64 = 512 * 1024;
const DEBUG_WINDOW: u32 = 4;
const MAX_HEADER: usize = 4096;

/// The switch is on and this turn still has an explicit diagnose request.
pub(super) fn armed(settings: &AssistSettings, scope_open: bool) -> bool {
    settings.fact_diagnostic_branches && scope_open
}

pub(super) async fn after_read(
    cx: &Context<'_>,
    index: &str,
    root: &str,
    observations: &[Observation],
    deadline: Instant,
) -> Option<anyhow::Result<HookReply>> {
    let ticket = cx.ticket.as_ref()?;
    let scope_open = {
        let hooks = cx.state.agent_hooks.lock().ok()?;
        if hooks.sessions.ticket(cx.key).as_ref() != Some(ticket) {
            return None;
        }
        hooks.sessions.diagnose_open(cx.key, root)
    };
    if !armed(cx.s, scope_open) || observations.is_empty() {
        return None;
    }
    let gate = generated::gate_of(&cx.state.agent_hooks)?;
    if Instant::now() >= deadline {
        return Some(Ok(HookReply::nothing(HookReason::Late)));
    }
    let root_path = PathBuf::from(root);
    let observations = observations.to_vec();
    let wording = cx.wording;
    let prepared = match generated::run(&gate, format!("{:?}", cx.key), deadline, move |cancel| {
        prepare(&root_path, &observations, wording, cancel)
    })
    .await
    {
        generated::Run::Done(Some(text)) => text,
        generated::Run::Late => return Some(Ok(HookReply::nothing(HookReason::Late))),
        _ => return Some(Ok(HookReply::nothing(HookReason::NothingToAdd))),
    };
    let digest = framed_digest(
        b"diagnostic-branches/1",
        &[
            index.as_bytes(),
            prepared.worktree.as_os_str().as_encoded_bytes(),
            prepared.identity.as_bytes(),
            prepared.text.as_bytes(),
        ],
    );
    let fact = format!("diagnostic:{digest}");
    Some(Ok(admit_legacy_after_read(
        cx,
        &fact,
        prepared.text,
        deadline,
        |sessions| sessions.diagnose_open(cx.key, root),
    )))
}

struct Prepared {
    worktree: PathBuf,
    identity: String,
    text: String,
}

fn prepare(
    root: &Path,
    observations: &[Observation],
    wording: Wording,
    cancel: &AtomicBool,
) -> Option<Prepared> {
    if cancel.load(Ordering::Relaxed) || observations.is_empty() {
        return None;
    }
    let mut by_path: BTreeMap<&str, Vec<&Observation>> = BTreeMap::new();
    for item in observations {
        if !safe_relative(&item.path) {
            return None;
        }
        by_path.entry(item.path.as_str()).or_default().push(item);
    }
    if by_path.is_empty() || by_path.len() > MAX_PATHS {
        return None;
    }
    let worktree = std::fs::canonicalize(root).ok()?;
    let mut total = 0u64;
    let mut groups: BTreeMap<(String, u32, String, String), Vec<Site>> = BTreeMap::new();
    for (path, items) in &by_path {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let text = read_named(&worktree, path, &mut total)?;
        let owned: Vec<Observation> = items.iter().map(|item| (*item).clone()).collect();
        let seen = generated::observed_lines(&text, &owned)?;
        if !source_file(path) {
            continue;
        }
        let parsed = parse_source(&text)?;
        let lines: Vec<&str> = text.split('\n').collect();
        for throw in parsed.throws {
            let debug = nearest_debug(&lines, throw.line);
            let end = parsed
                .spans
                .iter()
                .find(|(start, _)| *start == throw.method_line)
                .map(|(_, end)| *end)
                .unwrap_or(throw.line);
            let method = line_slice(&lines, throw.method_line, end);
            let assigned = assignments(&method);
            let key = (
                (*path).to_owned(),
                throw.method_line,
                throw.exception,
                throw.message,
            );
            let sites = groups.entry(key).or_default();
            let (debug_literal, debug_line, receiver, gate) = match debug {
                Some((literal, line_no, raw)) => (
                    literal,
                    line_no,
                    debug_receiver(&raw).unwrap_or_default(),
                    gate_call(&raw, &assigned).unwrap_or("").to_owned(),
                ),
                None => (String::new(), 0, String::new(), String::new()),
            };
            sites.push(Site {
                path: (*path).to_owned(),
                throw_line: throw.line,
                if_line: throw.if_line,
                condition: throw.condition,
                debug_literal,
                debug_line,
                receiver,
                gate,
                seen: seen.contains(&throw.line),
            });
        }
    }
    let mut candidates: Vec<Candidate> = groups
        .into_iter()
        .filter(|(_, sites)| sites.len() >= 2)
        .filter_map(|((_, _, exception, message), sites)| complete(&exception, &message, sites))
        .collect();
    if candidates.len() != 1 {
        return None;
    }
    let candidate = candidates.pop()?;
    let text = render(&candidate, wording)?;
    Some(Prepared {
        worktree,
        identity: format!("{}\n{}", candidate.exception, candidate.message),
        text,
    })
}

fn complete(exception: &str, message: &str, sites: Vec<Site>) -> Option<Candidate> {
    if unsafe_text(message) || !sites.iter().all(|site| site.seen) {
        return None;
    }
    let mut literals = BTreeSet::new();
    for site in &sites {
        if site.debug_literal.is_empty() || unsafe_text(&site.debug_literal) {
            return None;
        }
        if !literals.insert(site.debug_literal.clone()) {
            return None;
        }
    }
    Some(Candidate {
        exception: exception.to_owned(),
        message: message.to_owned(),
        sites,
    })
}

struct Candidate {
    exception: String,
    message: String,
    sites: Vec<Site>,
}

#[derive(Clone)]
struct Site {
    path: String,
    throw_line: u32,
    if_line: u32,
    condition: String,
    debug_literal: String,
    debug_line: u32,
    receiver: String,
    gate: String,
    seen: bool,
}

fn render(candidate: &Candidate, wording: Wording) -> Option<String> {
    let label = if wording.prefix {
        " (AIRK, read from the working folder)"
    } else {
        ""
    };
    let mut out = format!(
        "Diagnostic branches{label}: The message alone cannot select a branch. `{}` (\"{}\") is thrown from {} reachable branches. The shared message does not say which one ran.",
        candidate.exception,
        candidate.message,
        candidate.sites.len()
    );
    let mut sites = candidate.sites.clone();
    sites.sort_by_key(|site| site.throw_line);
    for site in &sites {
        let code = condition_code(&site.condition);
        let at = show_at(&site.path, site.throw_line, wording);
        let cond = code.map(|code| format!(" if `{code}`")).unwrap_or_default();
        let observed = if site.debug_line > 0 {
            show_at(&site.path, site.debug_line, wording)
        } else {
            "the preceding debug call".to_owned()
        };
        let where_seen = visibility(&site.receiver, &site.gate);
        let scope = if site.if_line > 0 {
            format!(
                " Trigger and fix scope: {}.",
                show_at(&site.path, site.if_line, wording)
            )
        } else {
            String::new()
        };
        out.push_str(&format!(
            "\n- {at}{cond}. Distinguishing observation: {observed} Debug \"{}\"{where_seen}.{scope}",
            shown_literal(&site.debug_literal),
        ));
    }
    if wording.full {
        out.push_str(
            "\nThe returned line hashes matched the named files. No branch was selected from the message alone.",
        );
    }
    (out.len() <= wording.max_bytes).then_some(out)
}

fn visibility(receiver: &str, gate: &str) -> String {
    let on = if receiver.is_empty() {
        String::new()
    } else {
        format!(" on `{receiver}`")
    };
    if gate.is_empty() {
        on
    } else {
        format!("{on}, written only when `{gate}` is true")
    }
}

/// Names assigned to a call in this method, so a later `if (name)` can cite that call.
fn assignments(method: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for line in method.lines() {
        let Some(eq) = line.find('=') else {
            continue;
        };
        let bytes = line.as_bytes();
        if bytes.get(eq + 1) == Some(&b'=') {
            continue;
        }
        if matches!(bytes.get(eq.wrapping_sub(1)), Some(b'!' | b'<' | b'>')) {
            continue;
        }
        let Some(name) = last_ident(line[..eq].trim()) else {
            continue;
        };
        let right = line[eq + 1..].trim().trim_end_matches(';').trim();
        let Some(call) = call_head(right) else {
            continue;
        };
        found.insert(name, call);
    }
    found
}

fn last_ident(text: &str) -> Option<String> {
    let end = text.trim_end();
    let start = end
        .rfind(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .map(|index| index + 1)
        .unwrap_or(0);
    let name = &end[start..];
    (!name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
    .then(|| name.to_owned())
}

fn call_head(expr: &str) -> Option<String> {
    let paren = expr.find('(')?;
    let head = expr[..paren].trim();
    if head.is_empty()
        || head.contains(' ')
        || !head
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.'))
    {
        return None;
    }
    Some(head.to_owned())
}

fn gate_call<'a>(line: &str, assigned: &'a BTreeMap<String, String>) -> Option<&'a str> {
    let debug_at = line.find(".Debug(")?;
    let before = &line[..debug_at];
    let if_at = before.rfind("if (")?;
    let after = before[if_at + "if (".len()..].trim_start();
    let end = after.find(')')?;
    let name = after[..end].trim();
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    {
        return None;
    }
    assigned.get(name).map(String::as_str)
}

fn debug_receiver(line: &str) -> Option<String> {
    let at = line.find(".Debug(")?;
    let before = line[..at].trim_end();
    let start = before
        .rfind(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_' && ch != '.')
        .map(|index| index + 1)
        .unwrap_or(0);
    let receiver = &before[start..];
    (!receiver.is_empty()).then(|| receiver.to_owned())
}

fn show_at(path: &str, line: u32, wording: Wording) -> String {
    if wording.wiki {
        format!("[[{path}]]:{line}")
    } else {
        format!("`{path}:{line}`")
    }
}

fn shown_literal(literal: &str) -> &str {
    let cut = literal.find('{').unwrap_or(literal.len());
    literal[..cut].trim().trim_end_matches([':', '.']).trim()
}

fn condition_code(header: &str) -> Option<&str> {
    let start = header.find('(')?;
    let end = header.rfind(')')?;
    if end <= start {
        return None;
    }
    let inner = header[start + 1..end].trim();
    (inner.len() <= 80 && !inner.is_empty() && !unsafe_text(inner) && !inner.contains('\n'))
        .then_some(inner)
}

fn line_slice(lines: &[&str], start: u32, end: u32) -> String {
    let first = (start as usize).saturating_sub(1);
    let last = (end as usize).min(lines.len());
    if first >= last {
        return String::new();
    }
    lines[first..last].join("\n")
}

fn nearest_debug(lines: &[&str], throw_line: u32) -> Option<(String, u32, String)> {
    let start = throw_line.saturating_sub(DEBUG_WINDOW).max(1);
    for line_no in (start..throw_line).rev() {
        let line = lines.get(line_no as usize - 1)?;
        let Some(literal) = debug_literal(line) else {
            continue;
        };
        if unsafe_text(&literal) {
            continue;
        }
        return Some((literal, line_no, (*line).to_owned()));
    }
    None
}

fn debug_literal(line: &str) -> Option<String> {
    let at = line.find(".Debug(")?;
    let rest = line[at + ".Debug(".len()..].trim_start();
    let body = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = body.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(escaped) = chars.next() {
                out.push(escaped);
            }
            continue;
        }
        if ch == '"' {
            return Some(out);
        }
        out.push(ch);
    }
    None
}

fn unsafe_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "passphrase",
        "secret",
        "api key",
        "api_key",
        "apikey",
        "bearer",
        "token",
        "canary",
    ]
    .iter()
    .any(|mark| lower.contains(mark))
}

fn source_file(path: &str) -> bool {
    path.rsplit('.')
        .next()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cs"))
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && !path.starts_with('/')
        && !path
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':' | '`' | '*' | '<' | '>' | '|' | '"'))
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

fn read_named(root: &Path, relative: &str, total: &mut u64) -> Option<String> {
    let canonical = std::fs::canonicalize(root.join(relative)).ok()?;
    if !canonical.starts_with(root) {
        return None;
    }
    let before = std::fs::symlink_metadata(&canonical).ok()?;
    if !before.file_type().is_file() || before.len() > MAX_FILE_BYTES {
        return None;
    }
    let remaining = MAX_TOTAL_BYTES.saturating_sub(*total);
    if before.len() > remaining {
        return None;
    }
    let file = File::open(&canonical).ok()?;
    let after = file.metadata().ok()?;
    if !after.is_file() || !same_file(&before, &after) {
        return None;
    }
    let limit = MAX_FILE_BYTES.min(remaining);
    let (read, bytes) = generated::read_bounded(file, limit);
    *total = total.saturating_add(read);
    String::from_utf8(bytes?).ok()
}

fn same_file(before: &std::fs::Metadata, after: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        before.dev() == after.dev() && before.ino() == after.ino()
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        before.creation_time() == after.creation_time()
            && before.last_write_time() == after.last_write_time()
            && before.file_size() == after.file_size()
    }
    #[cfg(not(any(unix, windows)))]
    {
        before.len() == after.len() && before.modified().ok() == after.modified().ok()
    }
}

struct Parsed {
    throws: Vec<RawThrow>,
    spans: Vec<(u32, u32)>,
}

struct RawThrow {
    method_line: u32,
    line: u32,
    if_line: u32,
    exception: String,
    message: String,
    condition: String,
}

#[derive(Clone)]
enum Frame {
    Method { brace_line: u32 },
    If { line: u32, condition: String },
    Other,
}

fn parse_source(text: &str) -> Option<Parsed> {
    let mut scan = Scan::new(text);
    scan.run();
    if scan.refused || scan.depth != 0 {
        return None;
    }
    Some(Parsed {
        throws: scan.throws,
        spans: scan.spans,
    })
}

struct Scan {
    chars: Vec<char>,
    i: usize,
    line: u32,
    depth: i32,
    paren: i32,
    header: String,
    statement_line: u32,
    frames: Vec<Frame>,
    throws: Vec<RawThrow>,
    spans: Vec<(u32, u32)>,
    refused: bool,
}

impl Scan {
    fn new(text: &str) -> Self {
        Self {
            chars: text.chars().collect(),
            i: 0,
            line: 1,
            depth: 0,
            paren: 0,
            header: String::new(),
            statement_line: 0,
            frames: Vec::new(),
            throws: Vec::new(),
            spans: Vec::new(),
            refused: false,
        }
    }

    fn run(&mut self) {
        while self.i < self.chars.len() && !self.refused {
            let ch = self.chars[self.i];
            let next = self.chars.get(self.i + 1).copied();
            if ch == '\n' {
                self.push_header(ch);
                self.line += 1;
                self.i += 1;
                continue;
            }
            if ch == '/' && next == Some('/') {
                self.skip_line_comment();
                continue;
            }
            if ch == '/' && next == Some('*') {
                self.skip_block_comment();
                continue;
            }
            if self.untracked_string(ch, next) {
                self.refused = true;
                break;
            }
            if ch == '"' {
                if self.skip_string().is_none() {
                    self.refused = true;
                    break;
                }
                self.push_header_str("\"\"");
                continue;
            }
            if ch == '\'' {
                self.skip_char();
                continue;
            }
            if ch == '(' {
                self.paren += 1;
                self.push_header(ch);
                self.i += 1;
                continue;
            }
            if ch == ')' {
                self.paren = self.paren.saturating_sub(1);
                self.push_header(ch);
                self.i += 1;
                continue;
            }
            if ch == ';' && self.paren == 0 {
                self.header.clear();
                self.statement_line = 0;
                self.i += 1;
                continue;
            }
            if ch == '{' {
                self.open_frame();
                continue;
            }
            if ch == '}' {
                self.close_frame();
                continue;
            }
            if self.at_word("throw") && self.take_throw() {
                continue;
            }
            self.push_header(ch);
            self.i += 1;
        }
    }

    fn untracked_string(&self, ch: char, next: Option<char>) -> bool {
        (ch == '$' && matches!(next, Some('"' | '@')))
            || (ch == '@' && matches!(next, Some('"' | '$')))
    }

    fn push_header(&mut self, ch: char) {
        if self.header.len() >= MAX_HEADER {
            self.refused = true;
            return;
        }
        if self.statement_line == 0 && !ch.is_whitespace() {
            self.statement_line = self.line;
        }
        self.header.push(ch);
    }

    fn push_header_str(&mut self, text: &str) {
        if self.header.len() + text.len() > MAX_HEADER {
            self.refused = true;
            return;
        }
        if self.statement_line == 0 {
            self.statement_line = self.line;
        }
        self.header.push_str(text);
    }

    fn open_frame(&mut self) {
        let kind = classify(&self.header);
        self.depth += 1;
        match kind {
            Class::Method => {
                self.frames.push(Frame::Method {
                    brace_line: self.line,
                });
            }
            Class::If => {
                let line = if self.statement_line == 0 {
                    self.line
                } else {
                    self.statement_line
                };
                self.frames.push(Frame::If {
                    line,
                    condition: collapse(&self.header),
                });
            }
            Class::Other => self.frames.push(Frame::Other),
        }
        self.header.clear();
        self.statement_line = 0;
        self.i += 1;
    }

    fn close_frame(&mut self) {
        self.depth -= 1;
        if let Some(Frame::Method { brace_line }) = self.frames.pop() {
            self.spans.push((brace_line, self.line));
        }
        self.header.clear();
        self.statement_line = 0;
        self.paren = 0;
        self.i += 1;
    }

    fn take_throw(&mut self) -> bool {
        let saved = (self.i, self.line);
        if let Some(throw) = self.parse_throw() {
            self.throws.push(throw);
            true
        } else {
            self.i = saved.0;
            self.line = saved.1;
            false
        }
    }

    fn parse_throw(&mut self) -> Option<RawThrow> {
        let throw_line = self.line;
        self.i += "throw".len();
        self.skip_ws()?;
        if !self.at_word("new") {
            return None;
        }
        self.i += "new".len();
        self.skip_ws()?;
        let exception = self.ident()?;
        self.skip_ws()?;
        if self.peek() != Some('(') {
            return None;
        }
        self.i += 1;
        self.skip_ws()?;
        if self.peek() != Some('"') {
            return None;
        }
        self.i += 1;
        let message = self.string_body()?;
        self.skip_ws()?;
        if self.peek() != Some(')') {
            return None;
        }
        self.i += 1;
        let method_line = self.method_line()?;
        let (if_line, condition) = self.innermost_if();
        Some(RawThrow {
            method_line,
            line: throw_line,
            if_line,
            exception,
            message,
            condition,
        })
    }

    fn method_line(&self) -> Option<u32> {
        self.frames.iter().rev().find_map(|frame| match frame {
            Frame::Method { brace_line } => Some(*brace_line),
            _ => None,
        })
    }

    fn innermost_if(&self) -> (u32, String) {
        self.frames
            .iter()
            .rev()
            .find_map(|frame| match frame {
                Frame::If { line, condition } => Some((*line, condition.clone())),
                _ => None,
            })
            .unwrap_or((0, String::new()))
    }

    fn ident(&mut self) -> Option<String> {
        let start = self.i;
        if !self
            .peek()
            .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '_')
        {
            return None;
        }
        self.i += 1;
        while self
            .peek()
            .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.')
        {
            self.i += 1;
        }
        Some(self.chars[start..self.i].iter().collect())
    }

    fn string_body(&mut self) -> Option<String> {
        let mut out = String::new();
        while let Some(ch) = self.peek() {
            self.i += 1;
            if ch == '\\' {
                out.push(self.peek()?);
                self.i += 1;
                continue;
            }
            if ch == '"' {
                return Some(out);
            }
            if ch == '\n' {
                return None;
            }
            out.push(ch);
        }
        None
    }

    fn skip_ws(&mut self) -> Option<()> {
        while let Some(ch) = self.peek() {
            if !ch.is_whitespace() {
                return Some(());
            }
            if ch == '\n' {
                self.line += 1;
            }
            self.i += 1;
        }
        None
    }

    fn skip_line_comment(&mut self) {
        while self.i < self.chars.len() && self.chars[self.i] != '\n' {
            self.i += 1;
        }
    }

    fn skip_block_comment(&mut self) {
        self.i += 2;
        while self.i + 1 < self.chars.len()
            && !(self.chars[self.i] == '*' && self.chars[self.i + 1] == '/')
        {
            if self.chars[self.i] == '\n' {
                self.line += 1;
            }
            self.i += 1;
        }
        self.i = (self.i + 2).min(self.chars.len());
    }

    fn skip_string(&mut self) -> Option<()> {
        self.i += 1;
        while let Some(ch) = self.peek() {
            self.i += 1;
            if ch == '\\' {
                self.peek()?;
                self.i += 1;
                continue;
            }
            if ch == '"' {
                return Some(());
            }
            if ch == '\n' {
                return None;
            }
        }
        None
    }

    fn skip_char(&mut self) {
        self.i += 1;
        if self.peek() == Some('\\') {
            self.i += 2;
        } else if self.peek().is_some() {
            self.i += 1;
        }
        if self.peek() == Some('\'') {
            self.i += 1;
        }
    }

    fn at_word(&self, word: &str) -> bool {
        let word: Vec<char> = word.chars().collect();
        if self.i + word.len() > self.chars.len() {
            return false;
        }
        if self.chars[self.i..self.i + word.len()] != word[..] {
            return false;
        }
        let before = self.i == 0
            || (!self.chars[self.i - 1].is_ascii_alphanumeric() && self.chars[self.i - 1] != '_');
        let after = self.i + word.len() == self.chars.len() || {
            let ch = self.chars[self.i + word.len()];
            !ch.is_ascii_alphanumeric() && ch != '_'
        };
        before && after
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.i).copied()
    }
}

enum Class {
    Method,
    If,
    Other,
}

fn classify(header: &str) -> Class {
    let text = header.trim();
    let first = text
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
        .find(|word| !word.is_empty())
        .unwrap_or("");
    const CONTROL: &[&str] = &[
        "if",
        "else",
        "for",
        "foreach",
        "while",
        "switch",
        "catch",
        "do",
        "using",
        "lock",
        "fixed",
        "try",
        "get",
        "set",
        "add",
        "remove",
        "checked",
        "unchecked",
        "unsafe",
    ];
    if CONTROL.contains(&first) {
        return if first == "if" {
            Class::If
        } else {
            Class::Other
        };
    }
    if text.contains('(') && text.contains(')') {
        Class::Method
    } else {
        Class::Other
    }
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests;
