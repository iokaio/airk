// SPDX-License-Identifier: Apache-2.0
//! The printed commands, read back by test-side shell readers. The readers do
//! not use the code under test.
use super::*;
use crate::cli::Cli;
use clap::Parser;
use serde_json::json;

/// The words that `shell` passes to a program for one printed line.
pub(in crate::cli) fn words(line: &str, shell: Shell) -> Vec<String> {
    match shell {
        Shell::Posix => posix_words(line),
        Shell::PowerShell => powershell_words(line),
    }
}

/// The words bash reads from the forms AIRK prints: bare words,
/// `'…'`, `\` outside quotes, and `$'…'` with `\\`, `\'`, `\xHH`, `\uHHHH`
/// and `\UHHHHHHHH`.
fn posix_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.next_if_eq(&' ').is_some() {}
        if chars.peek().is_none() {
            return words;
        }
        let mut word = String::new();
        while let Some(character) = chars.next_if(|character| *character != ' ') {
            match character {
                '\'' => {
                    for character in chars.by_ref() {
                        if character == '\'' {
                            break;
                        }
                        word.push(character);
                    }
                }
                '$' if chars.peek() == Some(&'\'') => {
                    chars.next();
                    let mut bytes = Vec::new();
                    while let Some(character) = chars.next() {
                        match character {
                            '\'' => break,
                            '\\' => match chars.next().unwrap() {
                                escaped @ ('\\' | '\'') => bytes.push(escaped as u8),
                                'x' => {
                                    let digits: String = chars.by_ref().take(2).collect();
                                    bytes.push(u8::from_str_radix(&digits, 16).unwrap());
                                }
                                other => panic!("unexpected escape \\{other} in {line:?}"),
                            },
                            character => {
                                bytes.extend(character.encode_utf8(&mut [0; 4]).bytes());
                            }
                        }
                    }
                    word.push_str(&String::from_utf8(bytes).unwrap());
                }
                '\\' => word.push(chars.next().unwrap()),
                '"' | '`' | '$' | '\t' | '\n' => panic!("unquoted {character:?} in {line:?}"),
                character => word.push(character),
            }
        }
        words.push(word);
    }
}

/// The words PowerShell passes from the forms AIRK prints: bare
/// words, `'…'` with each single quote, typographic ones too, doubled, and
/// `"…"` with backtick escapes of `` ` ``, `"`, `$` and the typographic double
/// quotes, and `$([char]0xNNNN)` or
/// `$([char]::ConvertFromUtf32(0xN))` subexpressions.
fn powershell_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.next_if_eq(&' ').is_some() {}
        if chars.peek().is_none() {
            return words;
        }
        let mut word = String::new();
        while let Some(character) = chars.next_if(|character| *character != ' ') {
            match character {
                '\'' => loop {
                    match chars.next().unwrap() {
                        quote @ ('\'' | '\u{2018}'..='\u{201B}') => {
                            if chars.next_if_eq(&quote).is_none() {
                                break;
                            }
                            word.push(quote);
                        }
                        character => word.push(character),
                    }
                },
                '"' => loop {
                    match chars.next().unwrap() {
                        '"' => break,
                        '`' => match chars.next().unwrap() {
                            escaped @ ('`' | '"' | '$' | '\u{201C}' | '\u{201D}' | '\u{201E}') => {
                                word.push(escaped);
                            }
                            other => panic!("backtick escape `{other} in {line:?}"),
                        },
                        '$' => {
                            let mut expression = String::new();
                            let mut depth = 0;
                            for character in chars.by_ref() {
                                expression.push(character);
                                match character {
                                    '(' => depth += 1,
                                    ')' => depth -= 1,
                                    _ => {}
                                }
                                if depth == 0 {
                                    break;
                                }
                            }
                            let digits = expression
                                .strip_prefix("([char]0x")
                                .and_then(|rest| rest.strip_suffix(')'))
                                .or_else(|| {
                                    expression
                                        .strip_prefix("([char]::ConvertFromUtf32(0x")
                                        .and_then(|rest| rest.strip_suffix("))"))
                                })
                                .unwrap_or_else(|| panic!("subexpression ${expression}"));
                            let code = u32::from_str_radix(digits, 16).unwrap();
                            word.push(char::from_u32(code).unwrap());
                        }
                        '\u{201C}' | '\u{201D}' | '\u{201E}' => {
                            panic!("an unescaped typographic quote in {line:?}")
                        }
                        character => word.push(character),
                    }
                },
                '`' | '$' | '\t' | '\n' => panic!("unquoted {character:?} in {line:?}"),
                character => word.push(character),
            }
        }
        words.push(word);
    }
}

/// The three values that PowerShell can change on their way to a program.
pub(in crate::cli) const CHANGED: [&str; 3] = ["say \"hi\"", "", "My App\\"];

/// Why PowerShell gets no command for them, written out by hand.
pub(in crate::cli) const REASON: &str = "PowerShell may change an argument that is empty, contains a double quote, or contains whitespace and ends with a backslash before the program receives it";

/// The JSON of a disclosure that gives `reason`.
pub(in crate::cli) fn disclosed(text: &str, reason: &str) -> Value {
    let start = format!("no command can replay this request ({reason}); the complete request is ");
    let json = text
        .strip_prefix(&start)
        .unwrap_or_else(|| panic!("no disclosure: {text}"));
    serde_json::from_str(json).unwrap()
}

/// The next page of each command that prints one: the same command with its
/// new token, or the complete request.
#[test]
fn a_next_page_asks_the_same_request_or_shows_it_whole() {
    // The command, and what the next page keeps of it before the token and
    // after it.
    type Case = (
        &'static [&'static str],
        &'static [&'static str],
        &'static [&'static str],
    );
    let cases: [Case; 5] = [
        (&["search", "VALUE"], &["search", "VALUE"], &[]),
        (
            &["search", "x", "--in", "VALUE", "--refresh", "--limit", "3"],
            &["search", "x", "--in", "VALUE", "--limit", "3"],
            &[],
        ),
        (
            &["search", "--continue", "p_1", "--strict", "--", "VALUE"],
            &["search", "--strict"],
            &["--", "VALUE"],
        ),
        (
            &["read", "VALUE", "--sheet", "A", "--continue=p_1"],
            &["read", "VALUE", "--sheet", "A"],
            &[],
        ),
        (
            &["folder", "tree", "--in", "Work", "--path", "VALUE"],
            &["folder", "tree", "--in", "Work", "--path", "VALUE"],
            &[],
        ),
    ];
    for (given, kept, after) in cases {
        for value in CHANGED.into_iter().chain(["it's a b", "a\u{2019}b"]) {
            let put = |words: &[&str]| -> Vec<String> {
                let put = |word: &&str| word.replace("VALUE", value);
                words.iter().map(put).collect()
            };
            let given: Vec<OsString> = put(given).into_iter().map(Into::into).collect();
            let wanted = [put(kept), put(&["--continue", "p 2"]), put(after)].concat();

            let posix = next_page(&given, "p 2", Shell::Posix);
            let mut line = words(&posix, Shell::Posix);
            assert_eq!(line.remove(0), "airk");
            assert_eq!(line, wanted, "{posix}");

            let powershell = next_page(&given, "p 2", Shell::PowerShell);
            if CHANGED.contains(&value) {
                let request = disclosed(&powershell, REASON);
                assert_eq!(request, json!({"arguments": wanted}), "{powershell}");
            } else {
                let mut line = words(&powershell, Shell::PowerShell);
                assert_eq!(line.remove(0), "airk");
                assert_eq!(line, wanted, "{powershell}");
            }
            if !value.is_empty() {
                let line = std::iter::once("airk").chain(wanted.iter().map(String::as_str));
                assert!(Cli::try_parse_from(line).is_ok(), "{wanted:?}");
            }
        }
    }
}

/// `airk search 'say "hi"'` with a second page, as it is printed.
#[test]
fn a_query_with_double_quotes_keeps_them_on_its_next_page() {
    let given: Vec<OsString> = ["search", "say \"hi\""].map(Into::into).into();
    assert_eq!(
        next_page(&given, "p_2", Shell::Posix),
        "airk search 'say \"hi\"' --continue p_2"
    );
    assert_eq!(
        next_page(&given, "p_2", Shell::PowerShell),
        format!(
            "no command can replay this request ({REASON}); the complete request is {}",
            r#"{"arguments":["search","say \"hi\"","--continue","p_2"]}"#
        )
    );
}

/// The UTF-16 units of the JSON string that follows `before`, read by hand. A
/// JSON parser for text refuses an unpaired unit.
#[cfg(windows)]
pub(in crate::cli) fn units_after(text: &str, before: &str) -> Vec<u16> {
    let (_, json) = text.split_once(before).expect("the member");
    let mut chars = json.strip_prefix('"').expect("a JSON string").chars();
    let mut units = Vec::new();
    loop {
        match chars.next().expect("a closing quote") {
            '"' => return units,
            '\\' => match chars.next().unwrap() {
                'u' => {
                    let digits: String = chars.by_ref().take(4).collect();
                    units.push(u16::from_str_radix(&digits, 16).unwrap());
                }
                escaped @ ('\\' | '"') => units.push(escaped as u16),
                other => panic!("escape {other} in {json}"),
            },
            character => units.extend(character.encode_utf16(&mut [0; 2]).iter()),
        }
    }
}

/// A Windows argument can have an unpaired UTF-16 unit, which no shell passes
/// on. The request shows the unit, apart from the same six characters as text.
#[cfg(windows)]
#[test]
fn an_unpaired_unit_is_disclosed_and_can_be_read_back() {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let mut units: Vec<u16> = r"D:\ud800 \".encode_utf16().collect();
    units.extend([0xD800, 0x61, 0xDC00, 0x202E, 0xD83D, 0xDE00]);
    let odd = OsString::from_wide(&units);
    let given: Vec<OsString> = vec!["--service-runtime-dir".into(), odd.clone(), "search".into()];
    for shell in [Shell::Posix, Shell::PowerShell] {
        let shown = next_page(&given, "p_2", shell);
        assert_eq!(
            shown,
            "no command can replay this request (one of its arguments is not valid Unicode; \\uXXXX in the request is one UTF-16 unit of it); the complete request is {\"arguments\":[\"--service-runtime-dir\",\"D:\\\\ud800 \\\\\\ud800a\\udc00\\u202e\u{1F600}\",\"search\",\"--continue\",\"p_2\"]}"
        );
        let read = units_after(&shown, r#""--service-runtime-dir","#);
        assert_eq!(read, odd.encode_wide().collect::<Vec<_>>());
    }
}

/// A POSIX argument is bytes, and its shell can write each of them.
#[test]
fn bytes_that_are_no_text_are_written_for_a_posix_shell() {
    assert_eq!(
        posix_escaped(b"/srv/it's \\xff\xff/\xe2\x80a\xe2\x80\xae"),
        r"$'/srv/it\'s \\xff\xff/\xe2\x80a\xe2\x80\xae'"
    );
}

#[cfg(unix)]
#[test]
fn a_posix_argument_that_is_no_text_is_part_of_the_command() {
    use std::os::unix::ffi::OsStringExt;
    let odd = OsString::from_vec(b"/srv/a\xff".to_vec());
    let given: Vec<OsString> = vec!["--service-runtime-dir".into(), odd.clone(), "search".into()];
    assert_eq!(
        next_page(&given, "p_2", Shell::Posix),
        r"airk --service-runtime-dir $'/srv/a\xff' search --continue p_2"
    );
    // A request that is shown for another reason keeps the exact bytes too.
    assert_eq!(
        with_member(&json!({"in": "Work"}), Some(("service_runtime_dir", &odd))),
        r#"{"in":"Work","service_runtime_dir":{"shell_word":"$'/srv/a\\xff'"}}"#
    );
}

/// Options that a person adds to a command.
#[test]
fn printed_options_carry_their_values_or_show_them() {
    let sheet = |value: &str, shell| {
        options(
            &[("--sheet", value), ("--range", "C18")],
            shell,
            Style::Text,
        )
    };
    for value in CHANGED {
        let posix = sheet(value, Shell::Posix);
        assert_eq!(
            words(&posix, Shell::Posix),
            ["--sheet", value, "--range", "C18"]
        );
        assert_eq!(
            disclosed(&sheet(value, Shell::PowerShell), REASON),
            json!({"sheet": value, "range": "C18"})
        );
    }
    for shell in [Shell::Posix, Shell::PowerShell] {
        assert_eq!(sheet("Payouts", shell), "--sheet Payouts --range C18");
        assert_eq!(sheet("Q1 $x", shell), "--sheet 'Q1 $x' --range C18");
        // The parser would take a separate `-Q1` as an option.
        assert_eq!(sheet("-Q1", shell), "--sheet=-Q1 --range C18");
    }
}

/// The rule for one word.
#[test]
fn powershell_changes_only_three_kinds_of_word() {
    for (word, passes) in [
        ("", false),
        ("North\"West\"Ops", false),
        ("My App\\", false),
        ("a\tb\\", false),
        ("App\\", true),
        ("C:\\dir\\x", true),
        ("My App", true),
        ("core\tlib", true),
    ] {
        assert_eq!(powershell_passes(word), passes, "{word:?}");
    }
}

#[test]
fn shell_words_read_back_unchanged() {
    let cases = [
        ("group:Payments", "group:Payments", "group:Payments"),
        ("src/csv.rs", "src/csv.rs", "src/csv.rs"),
        ("--at=-draft.md", "--at=-draft.md", "--at=-draft.md"),
        ("--", "--", "--"),
        ("-legacy.old", "-legacy.old", "'-legacy.old'"),
        ("Résumé", "Résumé", "Résumé"),
        ("", "''", "''"),
        (
            "folder:My Payments",
            "'folder:My Payments'",
            "'folder:My Payments'",
        ),
        ("owner's app", "'owner'\\''s app'", "'owner''s app'"),
        ("a\tb", "$'a\\x09b'", "\"a$([char]0x0009)b\""),
        (
            "a\u{202E}b",
            "$'a\\xe2\\x80\\xaeb'",
            "\"a$([char]0x202e)b\"",
        ),
        (
            "a\u{E0041}b",
            "$'a\\xf3\\xa0\\x81\\x81b'",
            "\"a$([char]::ConvertFromUtf32(0xe0041))b\"",
        ),
        ("it's $x", "'it'\\''s $x'", "'it''s $x'"),
        (
            "a\u{2019}b\u{201B}",
            "'a\u{2019}b\u{201B}'",
            "'a\u{2019}\u{2019}b\u{201B}\u{201B}'",
        ),
    ];
    for (value, posix, powershell) in cases {
        assert_eq!(word(value, Shell::Posix), posix, "{value:?}");
        assert_eq!(word(value, Shell::PowerShell), powershell, "{value:?}");
        assert_eq!(posix_words(posix), [value], "{posix}");
        assert_eq!(powershell_words(powershell), [value], "{powershell}");
    }
}
