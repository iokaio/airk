// SPDX-License-Identifier: Apache-2.0
use super::super::budget::StopToken;
use super::*;
use airk_core::agent_assist::hook::line_sha256;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const CODEC: &str = "src/BlockCodec.cs";
const CODES: &str = "src/Codes.cs";
const TESTS: &str = "tests/GoldenTests.cs";
const POLICY: &str = "docs/layout.md";

const CS: &str = r#"
namespace Journal {
    public class BlockCodec {
        public object ReadBlock(Reader reader) { return ReadBlock(reader, FrameVersion.V1); }
        private object ReadBlock(Reader reader, FrameVersion version) { return ReadValue(reader); }
        private object ReadValue(Reader reader) {
            byte typeByte = reader.ReadByte();
            switch (typeByte) {
                case Codes.WallTime: return ReadWallTime(reader);
                case Codes.WallTime2: return reader.ReadInt64();
            }
            return null;
        }
        public void WriteBlock(Writer writer, object value) { WriteValue(writer, value); }
        private void WriteValue(Writer writer, object value) {
            byte typeByte = TypeOf(value);
            switch (typeByte) {
                case Codes.WallTime: writer.Write(value.ToString()); break;
                case Codes.WallTime2: writer.Write(ToBinary(value)); break;
            }
        }
    }
}
"#;

const TAGS: &str = "namespace Journal { internal class Codes { internal const byte WallTime = 0x2a; internal const byte WallTime2 = 0x2b; } }";
const GOLDEN: &str = r#"
public class GoldenTests {
    private byte[] Encode(params object[] values) {
        var codec = new BlockCodec();
        codec.WriteBlock(writer, values);
        return writer.ToArray();
    }

    [Fact]
    public void OldWallTime() {
        var actual = Encode(Example, OtherValue);
        var expected = Reference(w => { w.Write((byte)0x2a); w.Write("2002-06-12"); });
        Assert.Equal(expected, actual);
    }

    [Fact]
    public void CurrentRoundTrip() {
        var codec = new BlockCodec();
        byte[] current = new byte[] { 0x2b, 0x00 };
        Assert.Equal(Example, codec.ReadBlock(new Reader(current)));
    }

    [Fact]
    public void DifferentCodec() {
        var codec = new OtherCodec();
        byte[] old = new byte[] { 0x2a, 0x01 };
        Assert.Equal(Example, codec.ReadBlock(new Reader(old)));
    }
}
"#;

const DOC: &str = "# Block layout\n\n## The v1 frame\n\nOld clients read the block.\nEvery release reads and writes this format.\n\nThe v1 frame is byte-identical to the preceding release.\n";

fn store(root: &Path, path: &str, source: &str) -> IndexedFile {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, source).unwrap();
    IndexedFile {
        path: path.into(),
        hash: content_hash(source),
    }
}

fn line(text: &str, needle: &str) -> u32 {
    u32::try_from(text.lines().position(|line| line.contains(needle)).unwrap() + 1).unwrap()
}

fn read(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text
            .lines()
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn budget(cancel: &AtomicBool) -> ScanBudget<'_> {
    ScanBudget::new(
        StopToken::new(cancel, Some(Instant::now() + Duration::from_secs(10))),
        SCAN_LIMITS,
    )
}

fn wording(wiki: bool) -> Wording {
    Wording {
        wiki,
        prefix: false,
        full: false,
        max_bytes: 8192,
    }
}

fn source_candidate(
    root: &Path,
    source: &str,
    needle: &str,
    time: &ScanBudget<'_>,
) -> Option<Candidate> {
    let first = line(source, needle);
    prepare(
        root,
        &[read(CODEC, source, first, first + 1)],
        &["WallTime".into()],
        time,
    )
}

#[test]
fn public_shape_names_old_decoder_encoder_fixture_and_policy() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    assert!(source_candidate(root, CS, "case Codes.WallTime2: return", &time).is_none());
    let tests = store(root, TESTS, GOLDEN);
    let doc = store(root, POLICY, DOC);
    for anchor in ["case Codes.WallTime: return", "case Codes.WallTime: writer"] {
        let candidate = source_candidate(root, CS, anchor, &time).unwrap();
        let result = finish(
            root,
            &candidate,
            std::slice::from_ref(&tests),
            std::slice::from_ref(&doc),
            wording(false),
            &time,
        )
        .unwrap();
        assert_eq!(
            result.text(),
            format!(
                "Old format \x60v1\x60, \x60WallTime\x60 (0x2a).\n- Decoder arm at \x60{CODEC}\x60:9.\n- Golden fixture (encode-only) at \x60{TESTS}\x60:10.\n- Compatibility policy at \x60{POLICY}\x60:6.\n- Compatibility policy at \x60{POLICY}\x60:8.\n- Among the inspected golden fixtures, no fixture decodes the old form: add a decode test before changing it."
            )
        );
    }
}

#[test]
fn old_decode_test_counts_and_current_code_does_not() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    let doc = store(root, POLICY, DOC);
    let changed = GOLDEN.replace("0x2b, 0x00", "0x2a, 0x00");
    let old = store(root, TESTS, &changed);
    let candidate = source_candidate(root, CS, "case Codes.WallTime: return", &time).unwrap();
    let result = finish(root, &candidate, &[old], &[doc], wording(true), &time).unwrap();
    assert!(result.text().contains(&format!(
        "Golden fixture (decode) at [[{TESTS}]]:{}",
        line(GOLDEN, "CurrentRoundTrip()")
    )));
    assert!(!result.text().contains("add a decode test"));
    assert!(
        !result
            .text()
            .contains(&format!("[[{TESTS}]]:{}", line(GOLDEN, "DifferentCodec()")))
    );
}

#[test]
fn retired_default_serializer_without_a_decoder_arm_is_silent() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let clock = AtomicBool::new(false);
    let source =
        "class Serializer { public byte[] Encode(string value) { return Text.Serialize(value); } }";
    store(root, CODEC, source);
    store(root, POLICY, "OldSerializer is retired.\n");
    assert!(
        prepare(
            root,
            &[read(CODEC, source, 1, 1)],
            &["OldSerializer".into()],
            &budget(&clock)
        )
        .is_none()
    );
}

#[test]
fn a_partial_policy_statement_cannot_waive_retired_format_requirements() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    let candidate = source_candidate(root, CS, "case Codes.WallTime: return", &time).unwrap();
    for counterevidence in [
        "Format \x60v1\x60 is compatible with older peers.",
        "Format v1 is compa<!-- remark -->tible with older peers.",
    ] {
        let policy = store(
            root,
            POLICY,
            &format!("# Compatibility\n\nFormat v1 is retired.\n{counterevidence}\n"),
        );
        assert!(finish(root, &candidate, &[], &[policy], wording(false), &time).is_none());
    }
}

#[test]
fn search_reply_rejects_excessive_wrapper_depth() {
    let body =
        serde_json::json!({"collection": "c", "generation": 1, "hits": [], "truncated": false});
    let wrapped = |depth| {
        (0..depth).fold(
            body.clone(),
            |nested, _| serde_json::json!({"data": nested}),
        )
    };
    let reply = |depth| ControlResponse::ToolResult {
        result: serde_json::json!({"structuredContent": wrapped(depth)}),
    };
    assert_eq!(search_reply(reply(3)).unwrap().collection, "c");
    assert!(search_reply(reply(4)).is_none());
}

#[test]
fn explicitly_retired_format_waives_the_requirement() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    let retired = store(
        root,
        POLICY,
        "# Old frame\n\nFormat v1 is no longer supported.\n",
    );
    let candidate = source_candidate(root, CS, "case Codes.WallTime: return", &time).unwrap();
    let result = finish(root, &candidate, &[], &[retired], wording(false), &time).unwrap();
    assert_eq!(
        result.text(),
        format!(
            "format \x60v1\x60 is retired at \x60{POLICY}\x60:3, so it imposes no requirement."
        )
    );
}

#[test]
fn rust_uses_literal_tag_tests_and_format_policy() {
    const RUST: &str = "\
enum Code { Legacy = 0x17, Current = 0x18 }
pub fn decode(tag: Code, reader: Reader) -> Value {
    match tag {
        Code::Legacy => read_text(reader),
        Code::Current => read_binary(reader),
    }
}
";
    const TEST: &str = "\
use codec::decode;
#[test]
fn old_fixture() {
    let bytes = [0x17, 0x02];
    let value = decode(&bytes);
    assert_eq!(value, old_value());
}
";
    let root = airk_host::test_support::tempdir().unwrap();
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    store(root.path(), "src/codec.rs", RUST);
    let test = store(root.path(), "tests/golden.rs", TEST);
    let guide = store(
        root.path(),
        POLICY,
        "The Legacy format is compatible with older peers.\n",
    );
    let candidate = prepare(root.path(), &[read("src/codec.rs", RUST, 4, 4)], &[], &time).unwrap();
    let result = finish(
        root.path(),
        &candidate,
        &[test],
        &[guide],
        wording(false),
        &time,
    )
    .unwrap();
    assert!(
        result
            .text()
            .contains("Decoder arm at \x60src/codec.rs\x60:4.")
    );
    assert!(
        result
            .text()
            .contains("Golden fixture (decode) at \x60tests/golden.rs\x60:3.")
    );
}

#[test]
fn c5_liveness_cfg_dead_rust_decoder_is_silent() {
    let source = r#"enum Code { Legacy = 0x17, Current = 0x18 }
#[cfg(any())]
pub fn decode(tag: Code, reader: Reader) -> Value {
    match tag {
        Code::Legacy => read_text(reader),
        Code::Current => read_binary(reader),
    }
}
"#;
    let tree = airk_host::test_support::tempdir().unwrap();
    let path = "src/codec.rs";
    store(tree.path(), path, source);
    let cancel = AtomicBool::new(false);
    assert!(
        prepare(
            tree.path(),
            &[read(path, source, 5, 5)],
            &["Legacy".to_owned()],
            &budget(&cancel),
        )
        .is_none()
    );
}

#[test]
fn c5_liveness_csharp_if_decoder_is_silent() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let altered = CS.replace(
        "                case Codes.WallTime: return ReadWallTime(reader);",
        "#if false\n                case Codes.WallTime: return ReadWallTime(reader);\n#endif",
    );
    store(root, CODEC, &altered);
    store(root, CODES, TAGS);
    let cancel = AtomicBool::new(false);
    assert!(
        source_candidate(
            root,
            &altered,
            "case Codes.WallTime: return",
            &budget(&cancel)
        )
        .is_none()
    );
}

#[test]
fn c5_liveness_csharp_deconstruction_cannot_prove_a_decode_fixture() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let cancel = AtomicBool::new(false);
    let time = budget(&cancel);
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    let candidate = source_candidate(root, CS, "case Codes.WallTime: return", &time).unwrap();
    let doc = store(root, POLICY, DOC);
    let live = r#"public class GoldenTests {
    [Fact]
    public void OldWallTime() {
        var codec = new BlockCodec();
        byte[] old = new byte[] { 0x2a, 0x01 };
        Assert.Equal(Example, codec.ReadBlock(new Reader(old)));
    }
}"#;
    let fixture = store(root, TESTS, live);
    let fact = finish(
        root,
        &candidate,
        &[fixture],
        std::slice::from_ref(&doc),
        wording(false),
        &time,
    )
    .unwrap();
    assert!(fact.text().contains("Golden fixture (decode)"));

    let altered = live.replace(
        "        byte[] old",
        "        (codec, _) = (new OtherCodec(), 0);\n        byte[] old",
    );
    let fixture = store(root, TESTS, &altered);
    assert!(finish(root, &candidate, &[fixture], &[doc], wording(false), &time).is_none());
}

#[test]
fn c5_liveness_csharp_local_class_cannot_prove_a_decode_fixture() {
    const FIXTURE: &str = "\
public class GoldenTests {
    private sealed class BlockCodec {
        public object ReadBlock(Reader reader) { return null; }
    }
    [Fact]
    public void OldWallTime() {
        var codec = new BlockCodec();
        byte[] old = new byte[] { 0x2a, 0x01 };
        Assert.Equal(Example, codec.ReadBlock(new Reader(old)));
    }
}
";
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let cancel = AtomicBool::new(false);
    let time = budget(&cancel);
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    let candidate = source_candidate(root, CS, "case Codes.WallTime: return", &time).unwrap();
    let doc = store(root, POLICY, DOC);
    let fixture = store(root, TESTS, FIXTURE);
    assert!(finish(root, &candidate, &[fixture], &[doc], wording(false), &time).is_none());
}

#[test]
fn c5_liveness_rust_for_loop_shadow_cannot_prove_a_decode_fixture() {
    const SOURCE: &str = "\
enum Code { Legacy = 0x17, Current = 0x18 }
pub fn decode(tag: Code, reader: Reader) -> Value {
    match tag {
        Code::Legacy => read_text(reader),
        Code::Current => read_binary(reader),
    }
}
";
    const FIXTURE: &str = "\
use codec::decode;
fn fake(_: &[u8]) -> Value { old_value() }
#[test]
fn old_fixture() {
    let bytes = [0x17, 0x02];
    for decode in [fake] {
        let value = decode(&bytes);
        assert_eq!(value, old_value());
    }
}
";
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let cancel = AtomicBool::new(false);
    let time = budget(&cancel);
    store(root, "src/codec.rs", SOURCE);
    let candidate = prepare(root, &[read("src/codec.rs", SOURCE, 4, 4)], &[], &time).unwrap();
    let doc = store(
        root,
        POLICY,
        "The Legacy format is compatible with older peers.\n",
    );
    let fixture = store(root, "tests/golden.rs", FIXTURE);
    assert!(finish(root, &candidate, &[fixture], &[doc], wording(false), &time).is_none());
}

#[test]
fn c5_liveness_csharp_owner_member_and_parameter_are_inconclusive() {
    let cancel = AtomicBool::new(false);
    for (imports, member, args) in [
        (
            "",
            "private readonly OtherCodec BlockCodec = new OtherCodec();",
            "",
        ),
        ("", "", "OtherCodec BlockCodec"),
        ("using static Other.Host;", "", ""),
    ] {
        let time = budget(&cancel);
        let fixture = format!(
            "{imports}\npublic class GoldenTests {{\n{member}\n[Fact]\npublic void OldWallTime({args}) {{\n    byte[] old = new byte[] {{ 0x2a, 0x01 }};\n    Assert.Equal(Example, BlockCodec.ReadBlock(new Reader(old)));\n}}\n}}\n"
        );
        let projected = Language::CSharp.project(&fixture, &time).unwrap();
        let parsed = Source::parse(Language::CSharp, &projected, &time).unwrap();
        let entries = ["ReadBlock".to_string()].into_iter().collect();
        assert!(
            parsed
                .fixtures(
                    0x2a,
                    &entries,
                    &BTreeSet::new(),
                    Some("BlockCodec"),
                    "",
                    &time
                )
                .is_none(),
            "{fixture}"
        );
    }
}

#[test]
fn c5_liveness_rust_patterns_items_and_helper_parameters_are_inconclusive() {
    let cancel = AtomicBool::new(false);
    for (helper, call) in [
        (
            "",
            "match Some(noop) { Some(decode) => decode(&bytes), None => {} }",
        ),
        ("", "apply(|decode| decode(&bytes));"),
        ("", "const decode: fn(&[u8]) = noop; decode(&bytes);"),
        ("", "static decode: fn(&[u8]) = noop; decode(&bytes);"),
        (
            "fn run(decode: fn(&[u8]), bytes: &[u8]) { decode(bytes); }",
            "run(noop, &bytes);",
        ),
    ] {
        let time = budget(&cancel);
        let fixture = format!(
            "use my_crate::codec::decode;\n{helper}\n#[test]\nfn old_fixture() {{ let bytes = [0x17, 0x02]; {call} }}"
        );
        let projected = Language::Rust.project(&fixture, &time).unwrap();
        let parsed = Source::parse(Language::Rust, &projected, &time).unwrap();
        let entries = ["decode".to_string()].into_iter().collect();
        assert!(
            parsed
                .fixtures(0x17, &entries, &BTreeSet::new(), None, "codec", &time)
                .is_none(),
            "{fixture}"
        );
    }
}

#[test]
fn c5_liveness_rust_competing_fixture_names_are_inconclusive() {
    let cancel = AtomicBool::new(false);
    for prefix in [
        "mod codec { pub fn decode(_: &[u8]) {} }",
        "use fake as codec;",
        "use fake::{decode};",
        "use fake::*;",
        "fn r#decode(_: &[u8]) {}",
    ] {
        let time = budget(&cancel);
        let fixture = format!(
            "{prefix}\n#[test]\nfn old_fixture() {{ let bytes = [0x17, 0x02]; codec::decode(&bytes); }}"
        );
        let projected = Language::Rust.project(&fixture, &time).unwrap();
        if let Some(parsed) = Source::parse(Language::Rust, &projected, &time) {
            let entries = ["decode".to_string()].into_iter().collect();
            assert!(
                parsed
                    .fixtures(0x17, &entries, &BTreeSet::new(), None, "codec", &time)
                    .is_none(),
                "{prefix}"
            );
        } else {
            assert_eq!(prefix, "fn r#decode(_: &[u8]) {}");
        }
    }
}

#[test]
fn switch_is_off_and_only_source_reads_are_eligible() {
    let observation = read(CODEC, CS, 9, 9);
    let mut settings = AssistSettings::default();
    assert!(!eligible(&settings, std::slice::from_ref(&observation)));
    settings.fact_persisted_formats = true;
    assert!(eligible(&settings, &[observation]));
    assert!(!eligible(&settings, &[read(POLICY, DOC, 1, 1)]));
}

#[test]
fn rust_literal_and_module_byte_constant_tags_are_supported() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let time_flag = AtomicBool::new(false);
    let time = budget(&time_flag);
    let codec = "src/codec.rs";
    for (label, format, declaration) in [
        ("0x17", "0x17", ""),
        ("LEGACY", "LEGACY", "const LEGACY: u8 = 0x17;"),
    ] {
        let source = format!(
            "{declaration}\npub fn decode(tag: u8) -> Value {{\n    match tag {{\n        {label} => read_text(),\n        _ => no_value(),\n    }}\n}}"
        );
        store(tree.path(), codec, &source);
        let candidate = prepare(tree.path(), &[read(codec, &source, 4, 4)], &[], &time).unwrap();
        assert_eq!(candidate.code, 0x17);
        assert_eq!(candidate.format, format);
    }
}

#[test]
fn failed_evidence_and_stale_index_paths_decline() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    let doc = store(root, POLICY, DOC);
    let fixture = store(root, TESTS, GOLDEN);
    let candidate = source_candidate(root, CS, "case Codes.WallTime: return", &time).unwrap();
    assert!(
        finish(
            root,
            &candidate,
            std::slice::from_ref(&fixture),
            &[],
            wording(false),
            &time
        )
        .is_none()
    );
    assert!(
        finish(
            root,
            &candidate,
            &[],
            std::slice::from_ref(&doc),
            wording(false),
            &time
        )
        .is_none()
    );
    store(root, TESTS, &format!("{GOLDEN}\n"));
    assert!(finish(root, &candidate, &[fixture], &[doc], wording(false), &time).is_none());
    assert!(prepare(root, &[read(CODEC, "mismatched", 1, 1)], &[], &time).is_none());
}

#[test]
fn file_count_size_and_cancellation_are_bounded() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    let candidate = source_candidate(root, CS, "case Codes.WallTime: return", &time).unwrap();
    let oversized = format!("{GOLDEN}\n//{}\n", "x".repeat(130 * 1024));
    let large = store(root, TESTS, &oversized);
    let docs = store(root, POLICY, DOC);
    assert!(finish(root, &candidate, &[large], &[docs], wording(false), &time).is_none());
    let too_many: Vec<_> = (0..7)
        .map(|n| store(root, &format!("tests/{n}.cs"), GOLDEN))
        .collect();
    assert!(finish(root, &candidate, &too_many, &[], wording(false), &time).is_none());
    clock.store(true, Ordering::Relaxed);
    assert!(source_candidate(root, CS, "case Codes.WallTime: return", &time).is_none());
}

#[test]
fn source_and_policy_canaries_never_appear() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    let canary = "sk_live_FIXTURECANARY";
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    let fixture = store(root, TESTS, &GOLDEN.replace("2002-06-12", canary));
    let docs = store(
        root,
        POLICY,
        &format!("{DOC}\nThe v1 path is compatible with {canary}.\n"),
    );
    let candidate = source_candidate(root, CS, "case Codes.WallTime: return", &time).unwrap();
    let result = finish(root, &candidate, &[fixture], &[docs], wording(false), &time).unwrap();
    assert!(!result.text().contains(canary));
}

#[test]
fn examples_and_negated_compatibility_do_not_supply_policy() {
    let cancel = AtomicBool::new(false);
    let text = "\x60\x60\x60text\nv1 is compatible with older peers\n\x60\x60\x60\n> v1 is compatible with older peers\n\nv1 is not compatible with older peers.\n<!-- v1 reads and writes -->\n<p hidden>v1 is compatible with older peers</p>\n";
    let found = policy(text, "v1", &budget(&cancel)).unwrap();
    assert!(found.compatible.is_empty() && found.retired.is_empty());
}

#[test]
fn qualified_or_bare_removal_does_not_waive_old_fixtures() {
    let cancel = AtomicBool::new(false);
    let scan = budget(&cancel);
    for line in [
        "v1 is removed from the CLI selector.",
        "Format v1 is no longer supported by the experimental writer.",
        "Format v1 is retired if a peer enables the new mode.",
        "Format v1 support was removed from a test.",
        "    Format v1 is retired.",
        "Format v1 is retired...",
    ] {
        assert!(
            policy(line, "v1", &scan).unwrap().retired.is_empty(),
            "{line}"
        );
    }
    assert_eq!(
        policy("Support for format v1 was removed.", "v1", &scan)
            .unwrap()
            .retired,
        [1]
    );
}

#[test]
fn c5_keeps_its_hook_future_out_of_the_shared_stack_frame() {
    fn inline_bytes<F: std::future::Future>(
        _: impl FnOnce(&'static Context<'static>) -> F,
    ) -> usize {
        std::mem::size_of::<F>()
    }
    assert_eq!(
        inline_bytes(|cx| after_read(cx, "", "", &[], Instant::now())),
        std::mem::size_of::<usize>()
    );
}

#[test]
fn nested_groups_stop_at_a_fixed_depth() {
    let cancel = AtomicBool::new(false);
    let scan = budget(&cancel);
    for lang in [syntax::Language::CSharp, syntax::Language::Rust] {
        let within = format!("{}{}", "{".repeat(64), "}".repeat(64));
        let projected = lang.project(&within, &scan).unwrap();
        assert!(syntax::Source::parse(lang, &projected, &scan).is_some());
        let beyond = format!("{}{}", "{".repeat(65), "}".repeat(65));
        assert!(
            lang.project(&beyond, &scan).is_none_or(|projected| {
                syntax::Source::parse(lang, &projected, &scan).is_none()
            })
        );
    }
}

#[test]
fn a_cut_search_or_file_set_refuses_conclusions_that_need_every_result() {
    let tree = airk_host::test_support::tempdir().unwrap();
    let root = tree.path();
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    store(root, CODEC, CS);
    store(root, CODES, TAGS);
    let tests = store(root, TESTS, GOLDEN);
    let doc = store(root, POLICY, DOC);
    let candidate = source_candidate(root, CS, "case Codes.WallTime: return", &time).unwrap();
    let run = |fixtures: bool, policies: bool| {
        finish_covered(
            root,
            &candidate,
            std::slice::from_ref(&tests),
            std::slice::from_ref(&doc),
            Coverage { fixtures, policies },
            wording(false),
            &time,
        )
    };
    assert!(run(true, true).is_some());
    // A retirement in an unreturned policy file could conflict with the cited policy.
    assert!(run(true, false).is_none());
    // The only fixture encodes, so "no fixture decodes" needs a complete fixture search.
    assert!(run(false, true).is_none());
    // A decode fixture is positive evidence and stands without the rest of the search.
    let decoding = store(
        root,
        "tests/DecodeTests.cs",
        &GOLDEN.replace("new OtherCodec()", "new BlockCodec()"),
    );
    let with_decode = finish_covered(
        root,
        &candidate,
        &[tests, decoding],
        std::slice::from_ref(&doc),
        Coverage {
            fixtures: false,
            policies: true,
        },
        wording(false),
        &time,
    )
    .unwrap();
    assert!(
        with_decode.text().contains("Golden fixture (decode)"),
        "{}",
        with_decode.text()
    );
    assert!(!with_decode.text().contains("no fixture decodes"));
}

#[test]
fn search_replies_report_truncation_and_the_file_cap() {
    let clock = AtomicBool::new(false);
    let time = budget(&clock);
    let reply = |count: usize, truncated: bool| SearchResponse {
        execution: None,
        publication: None,
        semantic_readiness: None,
        discovery_readiness: None,
        generation: 1,
        collection: "c".into(),
        hits: (0..count)
            .map(|n| airk_core::Hit {
                citation: airk_core::Citation {
                    path: format!("docs/p{n}.md"),
                    content_hash: "a".repeat(64),
                    start_line: 1,
                    end_line: 1,
                    location: airk_core::DocumentLocation::Lines { start: 1, end: 1 },
                },
                text: String::new(),
                truncated: false,
            })
            .collect(),
        truncated,
    };
    let md = |path: &str| path.ends_with(".md");
    let (files, complete) = paths(&reply(2, false), md, MAX_POLICY_FILES, &time).unwrap();
    assert_eq!((files.len(), complete), (2, true));
    let mut clipped_excerpt = reply(2, false);
    clipped_excerpt.hits[0].truncated = true;
    let (files, complete) = paths(&clipped_excerpt, md, MAX_POLICY_FILES, &time).unwrap();
    assert_eq!((files.len(), complete), (2, true));
    assert!(
        !paths(&reply(2, true), md, MAX_POLICY_FILES, &time)
            .unwrap()
            .1
    );
    let (files, complete) = paths(&reply(7, false), md, MAX_POLICY_FILES, &time).unwrap();
    assert_eq!((files.len(), complete), (MAX_POLICY_FILES, false));
    let (files, complete) = paths(&reply(6, false), md, MAX_POLICY_FILES, &time).unwrap();
    assert_eq!((files.len(), complete), (6, true));
}

#[test]
fn fences_close_only_with_the_same_character_and_length() {
    let cancel = AtomicBool::new(false);
    let scan = budget(&cancel);
    let longer = "\x60\x60\x60\x60markdown\n\x60\x60\x60\ninner\n\x60\x60\x60\nv1 reads and writes the old frame\n\x60\x60\x60\x60\n";
    assert!(policy(longer, "v1", &scan).unwrap().compatible.is_empty());
    let mixed = "~~~\n\x60\x60\x60\nv1 reads and writes the old frame\n~~~\n";
    assert!(policy(mixed, "v1", &scan).unwrap().compatible.is_empty());
    let info = "\x60\x60\x60\n\x60\x60\x60text\nv1 reads and writes the old frame\n\x60\x60\x60\n";
    assert!(policy(info, "v1", &scan).unwrap().compatible.is_empty());
    let after =
        "\x60\x60\x60\x60\nexample\n\x60\x60\x60\x60\x60\nv1 reads and writes the old frame\n";
    assert_eq!(policy(after, "v1", &scan).unwrap().compatible, [4]);
}
