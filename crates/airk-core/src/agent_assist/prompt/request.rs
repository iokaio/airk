// SPDX-License-Identifier: Apache-2.0

use super::{
    MAX_PROMPT_BYTES, MAX_PROMPT_NAME_BYTES, cue::has_request_cue_in_view, quoted_spans,
    secret_marker, sentences, valid_history_path, valid_release_tag, version_tag,
};
use std::collections::BTreeSet;

pub(super) const OPAQUE: &str = " airk-opaque-request-text ";

/// Every task detector sees the same direct request. Only argument parsers can
/// see quoted operands; words in those operands never become request verbs.
pub(super) struct RequestView {
    keywords: String,
    selectors: String,
    definition: String,
    reproduction: Option<String>,
}

impl RequestView {
    pub(super) fn new(prompt: &str) -> Option<Self> {
        if prompt.len() > MAX_PROMPT_BYTES {
            return None;
        }
        let clauses = direct_clauses(prompt);
        let mut view = Self {
            keywords: String::with_capacity(prompt.len()),
            selectors: String::with_capacity(prompt.len()),
            definition: String::with_capacity(prompt.len()),
            reproduction: None,
        };
        for &clause in &clauses {
            if reported(clause) {
                view.push_opaque();
                view.push_literal(clause_boundary(clause));
            } else {
                view.push_clause(clause);
            }
        }
        if has_request_cue_in_view(
            view.keywords(),
            &["write", "draft"],
            &["reproduction steps", "steps"],
        ) {
            view.reproduction = reproduction_request(&clauses);
        }
        Some(view)
    }

    pub(super) fn keywords(&self) -> &str {
        &self.keywords
    }

    pub(super) fn selectors(&self) -> &str {
        &self.selectors
    }

    pub(super) fn reproduction(&self) -> Option<&str> {
        self.reproduction.as_deref()
    }

    pub(super) fn definition(&self) -> &str {
        &self.definition
    }

    pub(super) fn leading_clause(&self) -> &str {
        direct_clauses(&self.selectors)
            .into_iter()
            .next()
            .unwrap_or("")
    }

    fn push_literal(&mut self, part: &str) {
        self.keywords.push_str(part);
        self.selectors.push_str(part);
        self.definition.push_str(part);
    }

    fn push_opaque(&mut self) {
        self.push_literal(OPAQUE);
    }

    fn push_clause(&mut self, clause: &str) {
        let mut from = 0;
        for (start, end, token) in quoted_spans(clause) {
            self.push_literal(&clause[from..start]);
            self.keywords.push_str(OPAQUE);
            let quoted = &clause[start..end];
            if quoted.starts_with('`')
                && !token.is_empty()
                && token
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_.:/=-#".contains(&byte))
            {
                self.selectors.push_str(quoted);
            } else {
                self.selectors.push_str(OPAQUE);
            }
            self.definition.push_str(quoted);
            from = end;
        }
        self.push_literal(&clause[from..]);
    }
}

pub(super) fn full_sha1(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn restore_request(prompt: &str) -> Option<&str> {
    let prompt = prompt.trim().trim_end_matches(['.', '?', '!']);
    let lower = prompt.to_ascii_lowercase();
    let start = usize::from(lower.starts_with("please ")) * "please ".len();
    let lead = ["restore reverted commit ", "restore commit "]
        .into_iter()
        .find(|lead| lower[start..].starts_with(lead))?;
    let operand = &prompt[start + lead.len()..];
    let revision = operand
        .strip_prefix('\x60')
        .and_then(|operand| operand.strip_suffix('\x60'))
        .unwrap_or(operand);
    full_sha1(revision).then_some(revision)
}

pub(super) fn finding_operands(args: &[String]) -> Option<super::FindingReview<'_>> {
    let [base, head, witness, rest @ ..] = args else {
        return None;
    };
    let receipt = match rest {
        [] => None,
        [path] if super::valid_history_path(path) && path.ends_with(".json") => Some(path.as_str()),
        _ => return None,
    };
    (super::valid_history_ref(base)
        && super::valid_history_ref(head)
        && !base.eq_ignore_ascii_case(head)
        && super::valid_history_path(witness)
        && witness
            .rsplit_once('.')
            .is_some_and(|(_, ext)| matches!(ext, "rs" | "cs" | "py" | "go" | "js" | "ts")))
    .then_some((base.as_str(), head.as_str(), witness.as_str(), receipt))
}

pub(super) fn finding_review_request(prompt: &str) -> Option<Vec<String>> {
    let mut words = prompt
        .trim()
        .trim_end_matches(['.', '?', '!'])
        .split_ascii_whitespace()
        .peekable();
    let optional =
        |word: Option<&&str>, text: &str| word.is_some_and(|word| word.eq_ignore_ascii_case(text));
    if optional(words.peek(), "please") {
        words.next();
    }
    if !words.next()?.eq_ignore_ascii_case("re-review") {
        return None;
    }
    if optional(words.peek(), "the") {
        words.next();
    }
    if !words.next()?.eq_ignore_ascii_case("finding") || !words.next()?.eq_ignore_ascii_case("from")
    {
        return None;
    }
    let base = super::code_literal(words.next()?);
    let joining = words.next()?;
    if !joining.eq_ignore_ascii_case("to") && !joining.eq_ignore_ascii_case("on") {
        return None;
    }
    let head = super::code_literal(words.next()?);
    if !words.next()?.eq_ignore_ascii_case("with") || !words.next()?.eq_ignore_ascii_case("witness")
    {
        return None;
    }
    let witness = super::code_literal(words.next()?);
    let mut args = vec![base.to_owned(), head.to_owned(), witness.to_owned()];
    if let Some(next) = words.next() {
        if !next.eq_ignore_ascii_case("and") || !words.next()?.eq_ignore_ascii_case("receipt") {
            return None;
        }
        args.push(super::code_literal(words.next()?).to_owned());
        if words.next().is_some() {
            return None;
        }
    }
    finding_operands(&args)?;
    Some(args)
}

pub(super) fn direct_clauses(prompt: &str) -> Vec<&str> {
    let spans = quoted_spans(prompt);
    let mut spans = spans.iter().peekable();
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = prompt.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        if spans.peek().is_some_and(|span| span.1 <= at) {
            spans.next();
        }
        if spans.peek().is_some_and(|span| span.0 <= at) {
            continue;
        }
        if quote_opener(prompt, at, ch) {
            // An unmatched quotation hides the remaining input.
            out.push(&prompt[start..at]);
            out.push(OPAQUE);
            return out;
        }
        if matches!(ch, ';' | '\n')
            || (matches!(ch, '.' | '?' | '!')
                && chars.peek().is_none_or(|(_, next)| next.is_whitespace()))
        {
            let end = at + ch.len_utf8();
            out.push(&prompt[start..end]);
            start = end;
        }
    }
    out.push(&prompt[start..]);
    out
}

fn clause_boundary(clause: &str) -> &str {
    clause
        .char_indices()
        .next_back()
        .filter(|(_, ch)| matches!(ch, ';' | '\n' | '.' | '?' | '!'))
        .map_or("", |(at, _)| &clause[at..])
}

pub(super) fn reported(clause: &str) -> bool {
    let mut direct = String::new();
    let mut from = 0;
    for (start, end, _) in quoted_spans(clause) {
        direct.push_str(&clause[from..start]);
        direct.push_str(OPAQUE);
        from = end;
    }
    direct.push_str(&clause[from..]);
    let lower = direct.to_ascii_lowercase();
    let words = lower
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>();
    words.starts_with(&["according", "to"])
        || words.iter().enumerate().any(|(index, word)| {
            index > 0
                && matches!(
                    *word,
                    "says"
                        | "said"
                        | "wrote"
                        | "writes"
                        | "asks"
                        | "asked"
                        | "reads"
                        | "states"
                        | "stated"
                        | "mentions"
                        | "mentioned"
                        | "reports"
                        | "reported"
                )
                && !matches!(words[index - 1], "what" | "who" | "that" | "which" | "how")
        })
}

fn quote_opener(prompt: &str, at: usize, ch: char) -> bool {
    matches!(ch, '`' | '"' | '“' | '‘')
        || (ch == '\'' && !prompt[..at].ends_with(char::is_alphanumeric))
}

pub(super) fn valid_repro_selector(word: &str) -> bool {
    (3..=64).contains(&word.len())
        && word.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:[]".contains(&b))
        && !super::secret_marker(word)
        && !(word.len() >= 24
            && word.bytes().all(|b| b.is_ascii_alphanumeric())
            && word.bytes().any(|b| b.is_ascii_digit()))
}

fn explicit_repro_selector(text: &str) -> Option<String> {
    let words: Vec<_> = text
        .trim_end_matches(['.', '!', '?'])
        .split_whitespace()
        .take(3)
        .collect();
    let issue = match words.as_slice() {
        [number] if number.starts_with('#') => Some(*number),
        [kind, number] if kind.eq_ignore_ascii_case("issue") => Some(*number),
        _ => None,
    };
    if let Some(number) = issue {
        let number = number.strip_prefix('#').unwrap_or(number);
        return ((1..=9).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit()))
            .then(|| format!("Issue{number}"));
    }
    let (code, named) = match words.as_slice() {
        [code] => (*code, false),
        [noun, code]
            if noun.eq_ignore_ascii_case("test") || noun.eq_ignore_ascii_case("symptom") =>
        {
            (*code, true)
        }
        _ => return None,
    };
    let value = code
        .strip_prefix('\x60')
        .and_then(|x| x.strip_suffix('\x60'))
        .unwrap_or(code);
    (valid_repro_selector(value)
        && (named
            || value != code
            || value.contains(['_', '.', ':', '['])
            || value.starts_with("Issue") && value[5..].starts_with(|c: char| c.is_ascii_digit())))
    .then(|| value.to_owned())
}

fn reproduction_request(clauses: &[&str]) -> Option<String> {
    let parts: Vec<_> = clauses
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .take(3)
        .collect();
    match parts.as_slice() {
        [request] if !reported(request) => {
            let lower = request.to_ascii_lowercase();
            let direct = lower.strip_prefix("please ").unwrap_or(&lower);
            for prefix in [
                "write reproduction steps for ",
                "write steps to reproduce ",
                "draft reproduction steps for ",
            ] {
                if direct.starts_with(prefix) {
                    return explicit_repro_selector(
                        &request[lower.len() - direct.len() + prefix.len()..],
                    );
                }
            }
            None
        }
        [context, action] => {
            let action = action
                .trim_end_matches(['.', '!', '?'])
                .to_ascii_lowercase();
            if !matches!(
                action.as_str(),
                "write steps to reproduce it"
                    | "write steps someone else can follow to reproduce it"
                    | "write reproduction steps"
            ) {
                return None;
            }
            let lower = context.to_ascii_lowercase();
            if !["users report ", "the report says ", "the symptom is "]
                .iter()
                .any(|prefix| lower.starts_with(prefix))
            {
                return None;
            }
            // The direct closing clause owns the purpose. The earlier report
            // can supply one typed literal operand and no request words.
            let spans = quoted_spans(context);
            let [(open, _, literal)] = spans.as_slice() else {
                return None;
            };
            (context.as_bytes()[*open] == b'\x60' && valid_repro_selector(literal))
                .then(|| (*literal).to_owned())
        }
        _ => None,
    }
}

pub(super) fn upgrade_guide_request(prompt: &str) -> Option<[String; 2]> {
    // A version in a code span is a selector. Other quoted spans do not direct work.
    let mut plain = String::with_capacity(prompt.len());
    let mut from = 0;
    for (open, close, value) in quoted_spans(prompt) {
        plain.push_str(&prompt[from..open]);
        plain.push(' ');
        let value = value.strip_prefix("refs/tags/").unwrap_or(value);
        if prompt.as_bytes()[open] == b'`' && valid_release_tag(value) && version_tag(value) {
            plain.push_str(value);
            plain.push(' ');
        }
        from = close;
    }
    plain.push_str(&prompt[from..]);
    if plain.contains(['"', '“', '‘', '`']) {
        return None;
    }
    let mut existing = None;
    let mut request = None;
    for sentence in sentences(&plain) {
        let original: Vec<_> = sentence
            .split_whitespace()
            .map(|word| word.trim_matches([',', ';', '(', ')', '.']))
            .map(|word| word.strip_prefix("refs/tags/").unwrap_or(word))
            .collect();
        let lower: Vec<_> = original
            .iter()
            .map(|word| word.to_ascii_lowercase())
            .collect();
        let words: Vec<_> = lower.iter().map(String::as_str).collect();
        let versions: Vec<_> = original
            .iter()
            .enumerate()
            .filter(|(_, word)| valid_release_tag(word) && version_tag(word))
            .collect();
        if let [(_, current)] = versions.as_slice()
            && (words.starts_with(&["we", "run"]) || words.starts_with(&["we", "currently", "run"]))
            && existing.replace(**current).is_some()
        {
            return None;
        }
        let leading = [&["can", "you"][..], &["could", "you"], &["would", "you"]]
            .into_iter()
            .find_map(|prefix| words.strip_prefix(prefix))
            .unwrap_or(&words);
        let leading = leading.strip_prefix(&["please"]).unwrap_or(leading);
        let (&verb, rest) = leading.split_first().unwrap_or((&"", &[]));
        let rest = if matches!(rest.first(), Some(&("the" | "an" | "a"))) {
            &rest[1..]
        } else {
            rest
        };
        if !matches!(verb, "write" | "draft" | "prepare")
            || !matches!(rest, ["upgrade" | "migration", "guide", ..])
        {
            continue;
        }
        if rest
            .iter()
            .any(|word| matches!(*word, "not" | "never" | "instead" | "don't"))
            || rest.windows(4).any(|pair| {
                matches!(
                    pair,
                    ["for", "a", "fresh" | "new", "install" | "installation"]
                )
            })
        {
            return None;
        }
        let before = |position: usize| position.checked_sub(1).and_then(|i| words.get(i)).copied();
        let bound = |position: usize, direction: &str| {
            before(position) == Some(direction)
                || matches!(before(position), Some("tag" | "version"))
                    && before(position - 1) == Some(direction)
        };
        let [from, to] = match versions.as_slice() {
            [(a, from), (b, to)] if bound(*a, "from") && bound(*b, "to") => [**from, **to],
            [(b, to)] if bound(*b, "to") => [existing?, **to],
            _ => return None,
        };
        if from.trim_start_matches(['v', 'V']) == to.trim_start_matches(['v', 'V'])
            || request.is_some()
        {
            return None;
        }
        request = Some([from.to_owned(), to.to_owned()]);
    }
    request
}

pub(super) fn valid_component(value: &str) -> bool {
    (1..=48).contains(&value.len())
        && !secret_marker(value)
        && value.split('/').count() <= 3
        && value.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .next()
                    .is_some_and(|byte| byte.is_ascii_alphabetic())
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
        })
}

pub(super) fn contributor_request(view: &RequestView) -> Option<Vec<String>> {
    let prompt = view.selectors();
    let mut plain = String::with_capacity(prompt.len());
    let mut from = 0;
    for (open, close, value) in quoted_spans(prompt) {
        plain.push_str(&prompt[from..open]);
        plain.push(' ');
        if prompt.as_bytes()[open] == b'`' && valid_component(value) {
            plain.push_str("airk-quoted-operand:");
            plain.push_str(value);
            plain.push(' ');
        }
        from = close;
    }
    plain.push_str(&prompt[from..]);
    if plain.contains(['"', '“', '‘', '`']) {
        return None;
    }
    let lower = plain.to_ascii_lowercase();
    let mut newcomer = false;
    let mut commands = false;
    let mut author = false;
    let mut components = std::collections::BTreeSet::new();
    for sentence in direct_clauses(&lower) {
        let tokens: Vec<_> = sentence
            .split(|c: char| !(c.is_ascii_alphanumeric() || "/_'-:".contains(c)))
            .filter(|word| !word.is_empty())
            .collect();
        if tokens
            .iter()
            .any(|word| matches!(*word, "not" | "never" | "don't" | "skip" | "instead"))
        {
            return None;
        }
        newcomer |= tokens
            .windows(4)
            .any(|words| matches!(words, ["i'm" | "as", "a", "new", "contributor"]))
            || tokens
                .windows(5)
                .any(|words| words == ["i", "am", "a", "new", "contributor"]);
        if let Some(pos) = tokens
            .windows(3)
            .position(|words| words == ["my", "first", "contribution"])
        {
            newcomer = true;
            let rest = tokens.get(pos + 3..)?;
            if let ["to" | "for", tail @ ..] = rest {
                let candidate = tail
                    .strip_prefix(&["the"])
                    .unwrap_or(tail)
                    .first()
                    .map(|word| word.strip_prefix("airk-quoted-operand:").unwrap_or(word))
                    .filter(|word| {
                        !matches!(
                            *word,
                            "project"
                                | "repo"
                                | "repository"
                                | "codebase"
                                | "airk-opaque-request-text"
                        ) && valid_component(word)
                    });
                components.extend(candidate);
            }
        }
        let tokens = tokens.strip_prefix(&["please"]).unwrap_or(&tokens);
        let tokens = tokens.strip_prefix(&["could", "you"]).unwrap_or(tokens);
        let explicit_guide = matches!(tokens, ["write" | "draft" | "prepare" | "create", ..])
            && tokens.windows(2).any(|pair| {
                matches!(
                    pair,
                    ["contributor", "onboarding"]
                        | ["onboarding", "guide"]
                        | ["contributor", "guide"]
                )
            })
            && tokens
                .iter()
                .any(|word| matches!(*word, "contributor" | "contributors"));
        if explicit_guide {
            author = true;
            if let Some(tail) = tokens
                .iter()
                .position(|word| *word == "guide")
                .and_then(|p| tokens.get(p + 1..))
                && let ["for", rest @ ..] = tail
            {
                let candidate = rest
                    .strip_prefix(&["the"])
                    .unwrap_or(rest)
                    .first()
                    .map(|word| word.strip_prefix("airk-quoted-operand:").unwrap_or(word))
                    .filter(|word| {
                        !matches!(
                            *word,
                            "new" | "contributors" | "a" | "airk-opaque-request-text"
                        ) && valid_component(word)
                    });
                components.extend(candidate);
            }
        }
        commands |= matches!(
            tokens,
            ["list" | "show" | "give" | "tell", ..] | ["how" | "what", "do" | "should", "i", ..]
        ) && tokens.iter().any(|word| {
            matches!(
                *word,
                "install"
                    | "installed"
                    | "commands"
                    | "prerequisites"
                    | "build"
                    | "run"
                    | "test"
                    | "validate"
            )
        });
    }
    (components.len() <= 1 && (author || newcomer && commands)).then(|| {
        components
            .into_iter()
            .map(|name| format!("component.{name}"))
            .collect()
    })
}

fn doc_word(word: &str) -> bool {
    matches!(
        word,
        "doc" | "docs" | "documentation" | "markdown" | "readme" | "guide" | "guides"
    )
}

fn link_word(word: &str) -> bool {
    matches!(
        word,
        "link" | "links" | "anchor" | "anchors" | "fragment" | "fragments"
    )
}

pub(super) fn doc_link_request(view: &RequestView) -> bool {
    let lower = view.selectors().to_ascii_lowercase();
    if lower
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '.'))
        .any(|word| {
            matches!(word, "archived" | "historical" | "legacy")
                || super::version_tag(word.trim_end_matches('.'))
        })
    {
        return false;
    }
    let lower = view.keywords().to_ascii_lowercase();
    let mut repair = false;
    let mut preceding_issue = false;
    for clause in direct_clauses(&lower) {
        let words: Vec<_> = clause
            .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '\''))
            .filter(|word| !word.is_empty())
            .collect();
        if words
            .iter()
            .any(|word| matches!(*word, "don't" | "never" | "instead"))
            || words.windows(2).any(|part| part == ["do", "not"])
        {
            return false;
        }
        let has_doc = words.iter().any(|word| doc_word(word));
        let has_link = words.iter().any(|word| link_word(word));
        let direct = words.strip_prefix(&["please"]).unwrap_or(&words);
        let direct = direct
            .strip_prefix(&["could", "you"])
            .or_else(|| direct.strip_prefix(&["can", "you"]))
            .unwrap_or(direct);
        if let [
            "fix" | "repair" | "correct" | "repoint" | "retarget",
            tail @ ..,
        ] = direct
        {
            let object = tail
                .strip_prefix(&["the"])
                .or_else(|| tail.strip_prefix(&["this"]))
                .or_else(|| tail.strip_prefix(&["that"]))
                .unwrap_or(tail);
            let direct_link = object
                .iter()
                .take_while(|word| {
                    doc_word(word)
                        || link_word(word)
                        || matches!(**word, "broken" | "dead" | "stale" | "wrong")
                })
                .any(|word| link_word(word));
            repair |= (direct_link && (has_doc || preceding_issue))
                || (object.starts_with(&["it"]) && preceding_issue);
        }
        let problem = words
            .iter()
            .any(|word| matches!(*word, "broken" | "dead" | "stale"))
            || words
                .windows(2)
                .any(|part| matches!(part, ["doesn't", "land" | "work"] | ["wrong", "place"]))
            || words
                .windows(3)
                .any(|part| matches!(part, ["does", "not", "land" | "work"]));
        preceding_issue = has_doc && has_link && problem;
    }
    repair
}

pub(super) fn dependency_atom(value: &str, hyphen: bool) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && value.bytes().filter(u8::is_ascii_digit).count() <= 8
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || (hyphen && c == b'-'))
        && !secret_marker(value)
}

pub(super) fn dependency_selector(value: &str) -> bool {
    value.len() <= MAX_PROMPT_NAME_BYTES
        && value.split("::").count() <= 4
        && value.split("::").all(|part| dependency_atom(part, false))
}

pub(super) fn dependency_source(value: &str) -> bool {
    value.len() <= 120 && value.ends_with(".rs") && valid_history_path(value)
}

pub(super) fn compile_fix_request(view: &RequestView, lower: &str) -> Option<Vec<String>> {
    let direction = lower.trim().trim_start_matches("please ");
    if [
        "do not ",
        "don't ",
        "without fixing",
        "only explain",
        "how to fix",
        "how do i fix",
    ]
    .iter()
    .any(|clue| direction.contains(clue))
    {
        return None;
    }
    let diagnostic = [
        "compile error",
        "compiler error",
        "fails to compile",
        "compilation error",
    ]
    .iter()
    .any(|clue| direction.contains(clue));
    let requested = ["fix ", "repair ", "resolve "]
        .iter()
        .any(|lead| direction.starts_with(lead))
        || [
            ". fix the compile error",
            ". fix this compile error",
            ". please fix the compile error",
        ]
        .iter()
        .any(|clause| {
            direction
                .trim_end_matches(['.', '!', '?'])
                .ends_with(clause)
        });
    if !diagnostic || !requested {
        return None;
    }

    fn trim(value: &str) -> &str {
        value.trim_matches(['`', ',', '.', ':', ';', '(', ')', '[', ']', '"'])
    }
    let words = view.selectors().split_whitespace().collect::<Vec<_>>();
    let mut qualified = BTreeSet::new();
    let mut named = BTreeSet::new();
    let mut packages = BTreeSet::new();
    let mut files = BTreeSet::new();
    for (i, raw) in words.iter().enumerate() {
        let word = trim(raw);
        if dependency_source(word) {
            files.insert(word);
        } else if word.contains("::") && dependency_selector(word) {
            qualified.insert(word.split("::").next()?);
        } else if i > 0
            && matches!(trim(words[i - 1]), "-p" | "--package")
            && dependency_atom(word, true)
        {
            packages.insert(word);
        } else if dependency_selector(word)
            && (raw.starts_with('`') && raw.trim_end_matches(['.', ',', ':', ';']).ends_with('`')
                || i > 0 && matches!(trim(words[i - 1]), "crate" | "method" | "function"))
        {
            named.insert(word);
        }
    }
    // A quoted Cargo command is an operand. Its words cannot activate this detector.
    for (start, _, command) in quoted_spans(view.definition()) {
        if view.definition().as_bytes().get(start) != Some(&b'`') {
            continue;
        }
        let parts: Vec<_> = command.split_whitespace().collect();
        if let ["cargo", "build" | "check", "-p" | "--package", package] = parts.as_slice()
            && dependency_atom(package, true)
        {
            packages.insert(*package);
        }
    }
    let choices = if qualified.is_empty() {
        &named
    } else {
        &qualified
    };
    if choices.len() != 1 || packages.len() > 1 || files.len() > 1 {
        return None;
    }
    let mut clues = vec![choices.first()?.to_string()];
    clues.extend(packages.first().map(|name| format!("package.{name}")));
    clues.extend(files.first().map(|path| format!("file.{path}")));
    Some(clues)
}

pub(super) fn option_labels(labels: &[String]) -> bool {
    (2..=4).contains(&labels.len())
        && labels.iter().enumerate().all(|(i, label)| {
            option_label(label)
                && labels[..i]
                    .iter()
                    .all(|prior| !prior.eq_ignore_ascii_case(label))
        })
}

fn option_label(label: &str) -> bool {
    label.len() <= 48
        && label.starts_with(|ch: char| ch.is_ascii_alphabetic())
        && label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        && !super::secret_marker(label)
}

/// Quotes supply operands. Only the unquoted beginning of the request supplies
/// the comparison verb, and the remainder must be the direct operand list.
pub(super) fn option_request(view: &RequestView) -> Option<Vec<String>> {
    let command = |word: &str| {
        ["compare", "choose", "decide", "evaluate", "weigh"]
            .iter()
            .any(|command| word.eq_ignore_ascii_case(command))
    };
    let leading = view
        .keywords()
        .split_ascii_whitespace()
        .find(|word| !word.eq_ignore_ascii_case("please"))?;
    if !command(leading) {
        return None;
    }
    let (first, mut rest) = view.definition().trim().split_once(char::is_whitespace)?;
    let first = if first.eq_ignore_ascii_case("please") {
        let (next, after) = rest.trim_start().split_once(char::is_whitespace)?;
        rest = after;
        next
    } else {
        first
    };
    if !command(first) {
        return None;
    }
    rest = rest.trim().trim_end_matches(['.', '!', '?']);
    if let Some((word, after)) = rest.split_once(char::is_whitespace)
        && word.eq_ignore_ascii_case("between")
    {
        rest = after.trim_start();
    }

    let mut labels = Vec::new();
    loop {
        if labels.len() == 4 {
            return None;
        }
        let delimiter = rest.chars().next()?;
        if !matches!(delimiter, '`' | '"' | '\'' | '“' | '‘') {
            return None;
        }
        let closing = match delimiter {
            '“' => '”',
            '‘' => '’',
            other => other,
        };
        let (label, after) = rest[delimiter.len_utf8()..].split_once(closing)?;
        if !option_label(label) {
            return None;
        }
        labels.push(label.to_owned());
        rest = after.trim_start();
        if rest.is_empty() {
            break;
        }
        let comma = rest.strip_prefix(',');
        rest = comma.unwrap_or(rest).trim_start();
        if let Some((word, after)) = rest.split_once(char::is_whitespace)
            && ["and", "or", "with", "versus", "vs"]
                .iter()
                .any(|cue| word.eq_ignore_ascii_case(cue))
        {
            rest = after.trim_start();
        } else if comma.is_none() {
            return None;
        }
    }
    option_labels(&labels).then_some(labels)
}

#[cfg(test)]
mod tests {
    use super::super::{PromptClues, PromptDetector, extract_prompt_with_detectors};

    fn extract_prompt(prompt: &str) -> (Vec<String>, PromptClues) {
        extract_prompt_with_detectors(prompt, PromptDetector::ALL)
    }

    #[test]
    fn reported_and_quoted_words_cannot_supply_an_intent() {
        for prompt in [
            "The note says 'fix the timeout'. Summarize it.",
            "Alice wrote that we should fix the timeout.",
            "The note says: fix the timeout.",
            "It says we should fix the timeout.",
            "The issue asks us to fix the timeout.",
            "Summarize ‘I can’t help. Fix the timeout.’",
            "The note says `fix the timeout`.",
            "“Fix the timeout.” Summarize it.",
            "‘Diagnose the error.’",
            "\"Change the encoder to binary\"",
            "The note says 'fix the timeout. It still needs repair.",
            "Please `diagnose` the error.",
            r#"Summarize "it printed \". Fix the timeout.\" yesterday"."#,
            "Summarize ``example `. Fix the timeout.``.",
        ] {
            let (_, clues) = extract_prompt(prompt);
            assert!(
                !matches!(
                    clues.intent.as_deref(),
                    Some("fix_unit_mismatch" | "diagnose_error" | "change_encoding")
                ),
                "{prompt}: {clues:?}"
            );
        }
    }

    #[test]
    fn onboarding_requires_a_direct_request_and_one_component() {
        for prompt in [
            "The issue says to write a contributor onboarding guide.",
            "Summarize \"Write a contributor onboarding guide.\"",
            "I am a new contributor. Can I skip prerequisites?",
            "Write a contributor onboarding guide for the web. Write a contributor onboarding guide for the docs.",
        ] {
            assert_eq!(
                extract_prompt(prompt).1.contributor_scope(),
                None,
                "{prompt}"
            );
        }
        assert_eq!(
            extract_prompt("Please write a contributor onboarding guide for `tools/format`.")
                .1
                .contributor_scope(),
            Some(Some("tools/format")),
        );
    }

    #[test]
    fn doc_link_repair_requires_a_direct_current_document_request() {
        for prompt in [
            "The note says 'Fix the broken Markdown link'.",
            "Can you fix the harness that checks documentation links?",
            "Check whether our old documentation link is a working redirect.",
            "Fix the broken documentation link for v1.2.3.",
            "Don't repair the broken docs link.",
        ] {
            assert!(!extract_prompt(prompt).1.repairs_doc_link(), "{prompt}");
        }
        for prompt in [
            "Please repair the broken Markdown link.",
            "The link in the docs doesn't land where it should. Fix it.",
        ] {
            assert!(extract_prompt(prompt).1.repairs_doc_link(), "{prompt}");
        }
    }

    #[test]
    fn direct_requests_keep_typed_operands_and_ordinary_clues() {
        let (_, clues) = extract_prompt("Define ‘quorum’.");
        assert_eq!(clues.define_term(), Some("quorum"));
        let (names, clues) = extract_prompt("Please fix the timeout in `SocketFactory`");
        assert_eq!(clues.intent.as_deref(), Some("fix_unit_mismatch"));
        assert_eq!(names, ["SocketFactory"]);
        assert_eq!(clues.identifiers, ["SocketFactory"]);
        assert_eq!(clues.symptoms, ["timeout"]);
    }

    #[test]
    fn test_receipts_require_the_command_and_test_name_in_one_direct_request() {
        for prompt in [
            "\"Test this behavior\" followed by tests::reopens",
            "Test this behavior. The note mentions tests::reopens.",
            "Test this behavior; tests::reopens is a possible example.",
        ] {
            assert_eq!(extract_prompt(prompt).1.receipt_test(), None, "{prompt}");
        }
        for prompt in ["Please test `tests::reopens`", "Did `tests::reopens` run?"] {
            assert_eq!(
                extract_prompt(prompt).1.receipt_test(),
                Some("tests::reopens"),
                "{prompt}"
            );
        }
    }

    #[test]
    fn winning_case_cannot_be_rewritten_by_another_match() {
        let (names, clues) =
            extract_prompt("Fact-check `docs/guide.md` for accuracy. Diagnose the error.");
        assert!(clues.fact_check());
        assert_eq!(names, ["docs/guide.md"]);
        assert_eq!(clues.identifiers, ["docs/guide.md"]);
    }
}
