// SPDX-License-Identifier: Apache-2.0
use super::*;
use serde_json::json;

fn fields(query: &str, match_mode: MatchMode, kind: Option<HitKind>) -> SearchExpressionFields {
    SearchExpressionFields {
        query: query.to_owned(),
        match_mode,
        kind,
        filters: ResultFilters::default(),
    }
}

#[test]
fn proposal_examples_have_the_existing_native_fields() {
    use HitKind::*;
    use MatchMode::*;
    let mut definition = fields("SearchInput", Terms, Some(Definition));
    definition.filters.languages = vec!["rust".into()];
    let mut reference = fields("query_name", Terms, Some(Reference));
    reference.filters.exclude_categories = vec![ResultCategory::Tests];
    let mut workbook = fields("PAY-1047", Exact, Some(Text));
    workbook.filters.extensions = vec![".xlsx".into()];
    let mut phrase = fields("settlement date", Phrase, None);
    phrase.filters.exclude_extensions = vec![".md".into()];
    let mut test_passage = fields("retry budget", Terms, None);
    test_passage.filters.categories = vec![ResultCategory::Tests];
    let mut payout = fields("payout", Terms, None);
    payout.filters.extensions = vec![".rs".into(), ".ts".into()];
    for (expr, expected) in [
        ("SearchInput kind:definition language:rust", definition),
        ("query_name kind:reference NOT type:tests", reference),
        ("PAY-1047 kind:text match:exact ext:.xlsx", workbook),
        (r#""settlement date" NOT ext:.md"#, phrase.clone()),
        ("'settlement date' NOT ext:.md", phrase),
        (
            "Cargo.toml kind:file match:exact",
            fields("Cargo.toml", Exact, Some(File)),
        ),
        ("retry   budget type:tests", test_passage),
        ("payout ext:.rs ext:.ts", payout),
    ] {
        assert_eq!(parse(expr), Ok(expected));
    }
}

#[test]
fn quote_styles_and_only_the_two_escapes() {
    for expr in [r#""a 'b' \"c\" \\ d""#, r#"'a \'b\' "c" \\ d'"#] {
        assert_eq!(
            parse(expr),
            Ok(fields(r#"a 'b' "c" \ d"#, MatchMode::Phrase, None))
        );
    }
    let decoded = parse(r#""Auth::authenticate" match:terms language:'visual basic'"#).unwrap();
    assert_eq!(decoded.query, "Auth::authenticate");
    assert_eq!(decoded.match_mode, MatchMode::Terms);
    assert_eq!(decoded.filters.languages, ["visual basic"]);
    for expr in [r#""foo\é""#, r#"'foo\"'"#, r#""foo\'""#, r#""foo\q""#] {
        assert_eq!(
            parse(expr).unwrap_err().code,
            SearchExpressionErrorCode::InvalidEscape
        );
    }
    assert_eq!(
        parse("'abc").unwrap_err().code,
        SearchExpressionErrorCode::UnterminatedQuote
    );
}

#[test]
fn refuses_operators_patterns_and_misplaced_qualifiers() {
    use SearchExpressionErrorCode as Code;
    for operator in ["and", "AnD", "AND", "or", "oR", "OR"] {
        assert_eq!(
            parse(&format!("x {operator} y")).unwrap_err().code,
            Code::ReservedWord
        );
        assert_eq!(parse(&format!("'{operator}'")).unwrap().query, operator);
    }
    for operator in ["not", "nOt", "Not"] {
        let error = parse(&format!("café {operator} type:tests")).unwrap_err();
        assert_eq!(error.code, Code::NotCase);
        assert_eq!(
            (error.start, error.end, error.replacement.as_deref()),
            (Some(6), Some(9), Some("NOT"))
        );
    }
    for (expr, code) in [
        ("x NOT language:rust", Code::InvalidNegation),
        ("x NOT kind:text", Code::InvalidNegation),
        ("x NOT match:terms", Code::InvalidNegation),
        ("x NOT", Code::InvalidNegation),
        ("-payout", Code::InvalidTarget),
        ("x -type:tests", Code::UnknownKey),
        ("/settle/", Code::InvalidTarget),
        ("x ext:", Code::MissingValue),
        ("x ext: .rs", Code::MissingValue),
        ("x repo:private", Code::UnknownKey),
        ("x kind:invalid", Code::InvalidValue),
        ("x ext:.RS", Code::InvalidValue),
        ("x language:OR", Code::ReservedWord),
        ("ext:.rs", Code::MissingTarget),
        ("", Code::MissingTarget),
        ("' '", Code::InvalidTarget),
        ("x ext:.rs retry", Code::InvalidTarget),
        ("x 'two words'", Code::InvalidTarget),
        ("'one'x", Code::ExpectedSpace),
    ] {
        assert_eq!(parse(expr).unwrap_err().code, code, "{expr}");
    }
    assert_eq!(parse("foo/Bar.rs").unwrap().query, "foo/Bar.rs");
    assert_eq!(parse(r#""/settle/""#).unwrap().query, "/settle/");
    assert_eq!(parse(r#""-payout""#).unwrap().query, "-payout");
    assert_eq!(
        parse("x KiNd:text").unwrap_err().replacement.as_deref(),
        Some("kind")
    );
}

#[test]
fn pasted_qualified_names_get_quote_and_match_guidance_without_echoing_the_name() {
    for (expr, key_end) in [("Auth::authenticate", 4), ("std::fs::read", 3)] {
        let error = parse(expr).unwrap_err();
        assert_eq!(error.code, SearchExpressionErrorCode::UnknownKey);
        assert_eq!(
            (error.start, error.end, error.replacement),
            (Some(0), Some(key_end), None)
        );
        assert!(error.message.contains("quote the text and add match:terms"));
        assert!(!error.message.contains(expr));
        assert_eq!(
            parse(&format!("\"{expr}\" match:terms")),
            Ok(fields(expr, MatchMode::Terms, None))
        );
    }
}

#[test]
fn native_limits_and_distinct_list_entries_apply() {
    use SearchExpressionErrorCode as Code;
    let max = format!("{}é", "a".repeat(510));
    assert_eq!(parse(&max).unwrap().query, max);
    let over = format!("{}é", "a".repeat(511));
    let error = parse(&over).unwrap_err();
    assert_eq!(
        (error.code, error.start, error.end),
        (Code::TooLong, Some(511), Some(513))
    );
    let mut aliases: Vec<_> = (0..85)
        .map(|i| {
            format!(
                "{}{}{}{}",
                char::from(b'a' + i / 26),
                char::from(b'a' + i % 26),
                char::from(b'N' + i / 26),
                char::from(b'a' + i % 26),
            )
        })
        .collect();
    aliases.push("q".to_owned()); // 85 triples, plus one term.
    assert!(parse(&aliases.join(" ")).is_ok());
    aliases.push("v".to_owned());
    assert_eq!(
        parse(&aliases.join(" ")).unwrap_err().code,
        Code::TooManyTerms
    );

    let mut suffixes = String::from("x");
    for i in 1..=32 {
        suffixes.push_str(&format!(" ext:.e{i}"));
    }
    let successful = parse(&suffixes).unwrap();
    assert_eq!(successful.filters.extensions.len(), 32);
    assert_eq!(successful.filters.extensions[31], ".e32");
    let error = parse(&(suffixes + " ext:.e33")).unwrap_err();
    assert_eq!(error.code, Code::TooManyValues);
    for input in [
        "x match:terms match:terms",
        "x kind:text kind:file",
        "x type:tests type:'tests'",
        "x NOT type:code NOT type:code",
        "x ext:.rs ext:.rs",
        "x NOT ext:.rs NOT ext:.rs",
        "x language:rust language:rust",
    ] {
        assert_eq!(
            parse(input).unwrap_err().code,
            Code::DuplicateValue,
            "{input}"
        );
    }
    let accepted = parse("x ext:.rs NOT ext:.rs language:Rust language:rust").unwrap();
    assert_eq!(accepted.filters.extensions, [".rs"]);
    assert_eq!(accepted.filters.exclude_extensions, [".rs"]);
    assert_eq!(accepted.filters.languages, ["Rust", "rust"]);
}

#[test]
fn formatter_outputs_only_the_match_override_it_needs() {
    use MatchMode::*;
    for (query, mode, expected) in [
        ("retry budget", Terms, "retry budget"),
        ("retry budget", Phrase, r#""retry budget""#),
        ("retry budget", Exact, "retry budget match:exact"),
        (
            "Auth::authenticate",
            Terms,
            r#""Auth::authenticate" match:terms"#,
        ),
        ("a  b", Terms, r#""a  b" match:terms"#),
        ("AND", Phrase, r#""AND""#),
        ("a 'b' \"c\" \\ d", Phrase, r#""a 'b' \"c\" \\ d""#),
    ] {
        assert_eq!(format(&fields(query, mode, None)).as_deref(), Ok(expected));
    }
    let decoded = parse(
        "payout NOT ext:.md ext:.ts language:rust ext:.rs type:tests NOT type:code kind:reference",
    )
    .unwrap();
    assert_eq!(
        format(&decoded).unwrap(),
        "payout kind:reference language:rust type:tests NOT type:code ext:.ts ext:.rs NOT ext:.md"
    );
}

#[test]
fn format_round_trips_native_fields_and_reports_builder_errors() {
    use MatchMode::*;
    for query in [
        "café", " retry ", "C++", "a/b", "-a", "/a/", "a  b", "OR", "a:b", "a'b", "a\"b", "a\\b",
        "🔎",
    ] {
        for mode in [Terms, Phrase, Exact] {
            for kind in [
                None,
                Some(HitKind::Definition),
                Some(HitKind::Reference),
                Some(HitKind::File),
                Some(HitKind::Text),
            ] {
                let mut expected = fields(query, mode, kind);
                expected.filters.languages =
                    vec!["not".into(), "visual basic".into(), "Rust".into()];
                expected.filters.extensions = vec![".ts".into(), ".d.ts".into()];
                expected.filters.exclude_extensions = vec![".ts".into()];
                expected.filters.categories = vec![ResultCategory::Documents, ResultCategory::Code];
                expected.filters.exclude_categories =
                    vec![ResultCategory::Configuration, ResultCategory::Tests];
                assert_eq!(parse(&format(&expected).unwrap()), Ok(expected));
            }
        }
    }
    let mut over = fields(&"x".repeat(512), Terms, None);
    assert_eq!(format(&over).unwrap().len(), 512);
    over.match_mode = Phrase;
    assert_eq!(
        format(&over).unwrap_err().field,
        Some(SearchExpressionField::Query)
    );
    for (filters, expected_field) in [
        (
            json!({"exclude_extensions":[".RS"]}),
            SearchExpressionField::ExcludeExt,
        ),
        (
            json!({"extensions":[".rs",".rs"]}),
            SearchExpressionField::Ext,
        ),
        (json!({"languages":["\t"]}), SearchExpressionField::Language),
    ] {
        let request = serde_json::from_value(json!({
            "op":"format",
            "fields":{"query":"x","filters":filters}
        }))
        .unwrap();
        let SearchExpressionReply::Error { error } = handle(request) else {
            panic!("invalid builder fields were accepted");
        };
        assert_eq!(error.field, Some(expected_field));
        assert_eq!((error.start, error.end), (None, None));
    }
}

#[test]
fn every_error_range_is_a_utf8_boundary_and_neutral() {
    let pieces = [
        "", "x", "é", "🔎", " ", ":", "-", "/", "\"", "'", "\\", "\t", "\0", "NOT", "type",
        "language", "not", "OR", "tests",
    ];
    for a in pieces {
        for b in pieces {
            for c in pieces {
                let input = format!("{a}{b}{c}");
                if let Err(error) = parse(&input) {
                    let (start, end) = (error.start.unwrap(), error.end.unwrap());
                    assert!(
                        start <= end && input.get(start..end).is_some(),
                        "{input:?} {error}"
                    );
                }
            }
        }
    }
    let error = parse("private-token xyzzy:🔎").unwrap_err();
    assert!(
        !serde_json::to_string(&error)
            .unwrap()
            .contains("private-token")
    );
    assert!(!error.to_string().contains("xyzzy"));
}

#[test]
fn wire_contract_is_closed_and_spells_native_vocabulary() {
    for bad in [
        json!({"op":"parse","expr":"x","other":true}),
        json!({"op":"parse","expr":"x","fields":{"query":"x"}}),
        json!({"op":"format","fields":{"query":"x","filters":{"unknown":[]}}}),
        json!({"op":"format","fields":{"query":"x","limit":8}}),
    ] {
        assert!(serde_json::from_value::<SearchExpressionRequest>(bad).is_err());
    }
    for (key, expected) in [
        ("match", &["terms", "phrase", "exact"][..]),
        ("kind", &["definition", "reference", "file", "text"][..]),
        (
            "type",
            &["code", "tests", "configuration", "documents", "misc"][..],
        ),
    ] {
        for value in expected {
            let parsed = parse(&format!("x {key}:{value}")).unwrap();
            let serialized = serde_json::to_value(parsed).unwrap();
            let actual = if key == "type" {
                &serialized["filters"]["categories"][0]
            } else {
                &serialized[key]
            };
            assert_eq!(actual, value);
        }
    }
    assert_eq!(
        EXPRESSION_KEYS,
        ["match", "kind", "language", "type", "ext"]
    );
    let reply = handle(SearchExpressionRequest::Parse {
        expr: "café".into(),
    });
    assert_eq!(
        serde_json::to_value(reply).unwrap(),
        json!({
            "expr":"café","bytes":5,"fields":{"query":"café","match":"terms","kind":null,"filters":{}}
        })
    );
}
