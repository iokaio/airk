// SPDX-License-Identifier: Apache-2.0
//! References against tokens that `scripts/dev/read_vectors.py` wrote.
use super::*;
use crate::location::{ByteSpan, RegionLocation};

/// One change of the bytes of a token.
type Damage<'a> = &'a dyn Fn(&mut Vec<u8>);

fn reference(path: &str, location: DocumentLocation) -> EvidenceReference {
    EvidenceReference {
        at: Location {
            index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
            source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([3; 16])),
            path: path.into(),
        },
        content_hash: Sha256Digest::from_bytes([4; 32]),
        location,
        cells: None,
    }
}

fn lines(start: usize, end: usize) -> DocumentLocation {
    DocumentLocation::Lines { start, end }
}

/// The token of `body` with its own check value, as another program writes it.
fn sealed(mut body: Vec<u8>) -> String {
    let check = check(&body);
    body.extend(check);
    format!("ref_{}", encode(&body))
}

fn body(token: &str) -> Vec<u8> {
    let mut bytes = decode(&token[4..]).unwrap();
    bytes.truncate(bytes.len() - CHECK);
    bytes
}

const LINE: &str = "ref_AQEBAQEBAQEBAQEBAQEBAQEDAwMDAwMDAwMDAwMDAwMDBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQNc3JjL3BheW91dC5ycwAMDABGRqQBgk5r8A";

#[test]
fn a_reference_has_the_written_token_and_reads_back() {
    let cells = EvidenceReference {
        cells: Some("D18".into()),
        ..reference(
            "Payments.xlsx",
            DocumentLocation::WorksheetRow {
                sheet: "Payouts".into(),
                row: 18,
            },
        )
    };
    for (named, token) in [
        (reference("src/payout.rs", lines(12, 12)), LINE),
        (
            reference("src/payout.rs", lines(127, 100_000)),
            "ref_AQEBAQEBAQEBAQEBAQEBAQEDAwMDAwMDAwMDAwMDAwMDBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQNc3JjL3BheW91dC5ycwB_oI0GAOSUT3hfrVs1",
        ),
        (
            reference("a.docx", DocumentLocation::Block { number: 300 }),
            "ref_AQEBAQEBAQEBAQEBAQEBAQEDAwMDAwMDAwMDAwMDAwMDBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQGYS5kb2N4AawCAE8k3jEWcQ1p",
        ),
        (
            reference("a.pptx", DocumentLocation::Slide { number: 3 }),
            "ref_AQEBAQEBAQEBAQEBAQEBAQEDAwMDAwMDAwMDAwMDAwMDBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQGYS5wcHR4AgMA1cBFf32DAb0",
        ),
        (
            reference("a.docx", DocumentLocation::TableRow { table: 2, row: 200 }),
            "ref_AQEBAQEBAQEBAQEBAQEBAQEDAwMDAwMDAwMDAwMDAwMDBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQGYS5kb2N4AwLIAQBiM7opVHulGw",
        ),
        (
            cells,
            "ref_AQEBAQEBAQEBAQEBAQEBAQEDAwMDAwMDAwMDAwMDAwMDBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQNUGF5bWVudHMueGxzeAQSB1BheW91dHMBA0QxONUvqyp6E8vh",
        ),
    ] {
        assert_eq!(named.token().as_deref(), Some(token));
        assert_eq!(EvidenceReference::parse(token), Ok(named));
    }
}

/// Every character of a token is covered: another character anywhere, a cut
/// or an addition is refused.
#[test]
fn a_damaged_reference_is_refused() {
    assert!(EvidenceReference::parse(LINE).is_ok());
    for place in 0..LINE.len() {
        let mut damaged = LINE.to_owned();
        let other = if LINE.as_bytes()[place] == b'A' {
            "B"
        } else {
            "A"
        };
        damaged.replace_range(place..=place, other);
        assert_eq!(
            EvidenceReference::parse(&damaged),
            Err(InvalidReference),
            "{place}"
        );
        assert!(EvidenceReference::parse(&LINE[..place]).is_err(), "{place}");
    }
    for other in [
        format!("{LINE}A"),
        format!("{LINE}="),
        format!(" {LINE}"),
        LINE.replacen("ref_", "p_", 1),
        LINE.to_uppercase(),
        "ref_".into(),
        String::new(),
    ] {
        assert!(EvidenceReference::parse(&other).is_err(), "{other}");
    }
}

/// A check value that fits does not make another form acceptable: a caller can
/// compute one, and it proves nothing.
#[test]
fn a_reference_has_one_version_one_form_and_one_spelling() {
    let good = body(LINE);
    assert_eq!(sealed(good.clone()), LINE);
    let changed = |change: Damage| {
        let mut bytes = good.clone();
        change(&mut bytes);
        EvidenceReference::parse(&sealed(bytes))
    };
    let end = good.len();
    // 1 version, 16 folder, 16 source root and 32 hash bytes, then the path.
    let path = 65;
    let cases: [(&str, Damage); 9] = [
        ("another version", &|bytes| bytes[0] = 2),
        ("no version", &|bytes| bytes.clear()),
        ("a path above the root", &|bytes| {
            bytes[path + 1..path + 4].copy_from_slice(b"../");
        }),
        ("a path that is no text", &|bytes| bytes[path + 1] = 0xff),
        ("an unknown locator", &|bytes| bytes[end - 4] = 9),
        ("line zero", &|bytes| bytes[end - 3] = 0),
        ("lines backwards", &|bytes| bytes[end - 2] = 11),
        ("more than one citation", &|bytes| bytes.push(0)),
        // 12 written in two bytes is the same number and another token.
        ("a second spelling", &|bytes| {
            bytes.splice(end - 3..end - 2, [0x8c, 0x00]);
        }),
    ];
    for (name, change) in cases {
        assert_eq!(changed(change), Err(InvalidReference), "{name}");
    }
    // The last character of this token holds bits that no byte uses.
    let short = reference("src/payout1.rs", lines(1, 1)).token().unwrap();
    let last = ALPHABET
        .iter()
        .position(|letter| char::from(*letter) == short.chars().last().unwrap())
        .unwrap();
    assert_ne!(decode(&short[4..]).unwrap().len() % 3, 0);
    let twin = format!(
        "{}{}",
        &short[..short.len() - 1],
        char::from(ALPHABET[last + 1])
    );
    assert_eq!(decode(&twin[4..]), decode(&short[4..]));
    assert!(EvidenceReference::parse(&twin).is_err());
}

/// An ordinary reference stays short, the longest path still has one, and a
/// citation that needs more has none.
#[test]
fn a_reference_is_never_shortened() {
    assert!(LINE.len() <= 130, "{}", LINE.len());
    let long = |part: usize| {
        let path = vec!["\u{e4}".repeat(100); part].join("/");
        reference(&path, lines(1, 1_000_000))
    };
    // 20 parts of 200 bytes, near the longest path that Windows opens.
    let token = long(20).token().unwrap();
    assert!(token.len() > 5_000 && token.len() <= MAX_REFERENCE_CHARS);
    assert_eq!(EvidenceReference::parse(&token), Ok(long(20)));
    assert_eq!(long(31).token(), None);
    let token = format!("{LINE}{}", "A".repeat(MAX_REFERENCE_CHARS));
    assert!(EvidenceReference::parse(&token).is_err());
}

#[test]
fn a_mapped_passage_keeps_its_whole_locator() {
    let named = reference(
        "a.html",
        DocumentLocation::Mapped {
            region: RegionLocation::Embedded {
                region_id: "script:1".into(),
                local_span: ByteSpan { start: 0, end: 20 },
                original_spans: vec![ByteSpan { start: 40, end: 60 }],
            },
        },
    );
    let token = named.token().unwrap();
    assert_eq!(EvidenceReference::parse(&token), Ok(named));
}

/// The publication is not part of a reference, and everything else is.
#[test]
fn a_reference_outlives_a_new_index_run() {
    let citation = |revision: &str, hash: u8, line| EvidenceCitation {
        at: reference("a.rs", lines(1, 1)).at,
        revision: revision.parse().unwrap(),
        content_hash: Sha256Digest::from_bytes([hash; 32]),
        location: lines(line, line),
        cells: None,
    };
    let revision = |generation: u32| {
        format!(
            "airk-r1:{}:{generation}:{}",
            "02".repeat(16),
            "05".repeat(32)
        )
    };
    let first = citation(&revision(4), 4, 1);
    let token = reference_to(&first);
    assert_eq!(token, reference_to(&citation(&revision(5), 4, 1)));
    assert_ne!(token, reference_to(&citation(&revision(4), 5, 1)));
    assert_ne!(token, reference_to(&citation(&revision(4), 4, 2)));
    assert!(belongs(token.as_deref(), Some(&first)));
    assert!(!belongs(None, Some(&first)) && !belongs(token.as_deref(), None));
    assert!(belongs(None, None));
}
