// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::{evidence::EvidenceReadOptions, identity::framed_digest};
use sha2::{Digest, Sha256};

#[test]
fn strict_selected_lines_match_chunked_values_and_exact_conditional_preimages() -> Result<()> {
    let root = crate::unlinked_tempdir()?;
    let data = crate::unlinked_tempdir()?;
    let cases = [
        ("empty.txt", String::new()),
        ("lf.txt", "first\nsecond\n".into()),
        ("crlf.txt", "first\r\nsecond\r\n".into()),
        ("final.txt", "first\nlast".into()),
        ("unicode.txt", "aé界🦀\n\nlast🦀".into()),
        ("dense.txt", "\n".repeat(12_001)),
        ("long.txt", format!("{}🦀\nlast", "x".repeat(65_534))),
    ];
    // Plain text exercises legacy contract 1; HTML exercises actual contract-2
    // native source reconstruction, including partial/plain host syntax.
    let cases = cases
        .into_iter()
        .flat_map(|(path, source)| {
            [
                (path.to_owned(), source.clone()),
                (path.replace(".txt", ".html"), source),
            ]
        })
        .collect::<Vec<_>>();
    for (path, source) in &cases {
        std::fs::write(root.path().join(path), source)?;
    }
    let fixture_root = root.path().canonicalize()?;
    let fixture_root = fixture_root.to_str().context("fixture root is not UTF-8")?;
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    for (path, source) in cases {
        let path = path.as_str();
        let read = kernel.current_reader()?;
        let compact = read.artifact(path)?.context("fixture missing")?;
        assert!(!read.private_query_eligible()?);
        assert!(read.native_line_projection(&kernel.store, path)?.is_none());
        assert!(read.text_range_projection(&kernel.store, path)?.is_none());
        let count = source.split_inclusive('\n').count();
        if count == 0 {
            assert!(kernel.read_file(path, 1, 1, 100).is_err());
            assert!(kernel.context(path, 1, 0, 0, 100).is_err());
            continue;
        }
        for (start, end) in [(1, 1), (1, count), (count, count)] {
            let selected: String = source
                .split_inclusive('\n')
                .skip(start - 1)
                .take(end - start + 1)
                .collect();
            let source_hash = format!("{:x}", Sha256::digest(source.as_bytes()));
            for budget in [1, 3, 7, 65_536] {
                let cut = selected.floor_char_boundary(budget.min(selected.len()));
                let actual = kernel.read_file(path, start, end, budget)?;
                assert_eq!(actual.hits.len(), 1);
                let hit = &actual.hits[0];
                assert_eq!(hit.text, selected[..cut], "{path}:{start}:{end}:{budget}");
                assert_eq!(hit.citation.path, path);
                assert_eq!(hit.citation.content_hash, source_hash);
                assert_eq!(
                    (hit.citation.start_line, hit.citation.end_line),
                    (start, end)
                );
                assert_eq!(actual.truncated, cut < selected.len());
                assert_eq!(hit.truncated, actual.truncated);
                assert_eq!(actual.generation, read.head().sequence);
                let conditional =
                    kernel.read_file_conditional(path, start, end, budget, &Default::default())?;
                let publication = conditional
                    .read
                    .publication
                    .as_ref()
                    .context("fixture publication missing")?;
                assert_eq!(publication.collection, "default");
                assert_eq!(publication.generation, read.head().sequence);
                assert_eq!(
                    conditional.read.original_root.as_deref(),
                    Some(fixture_root)
                );
                assert_eq!(conditional.read.requested_path, path);
                assert_eq!(conditional.read.resolved_path.as_deref(), Some(path));
                assert_eq!(
                    hit.citation.location,
                    airk_core::DocumentLocation::Lines { start, end }
                );

                let representation = serde_json::json!({
                    "collection": "default",
                    "hits": [{
                        "citation": {
                            "path": path,
                            "content_hash": source_hash,
                            "start_line": start,
                            "end_line": end,
                            "location": {"Lines": {"start": start, "end": end}}
                        },
                        "text": &selected[..cut],
                        "truncated": cut < selected.len()
                    }],
                    "truncated": cut < selected.len()
                });
                let retained = compact.retained.as_ref().unwrap();
                let validator = framed_digest(
                    b"current-read-representation/1",
                    &[
                        read.head().scope.incarnation.as_bytes(),
                        path.as_bytes(),
                        source_hash.as_bytes(),
                        retained.object.as_bytes(),
                        fixture_root.as_bytes(),
                        &serde_json::to_vec(&("read_file/1", start, end, budget))?,
                        &serde_json::to_vec(&representation)?,
                    ],
                );
                assert_eq!(conditional.read.validator, Some(validator));
                assert_eq!(
                    serde_json::to_value(conditional.content)?,
                    serde_json::to_value(Some(actual))?
                );
                let unchanged = kernel.read_file_conditional(
                    path,
                    start,
                    end,
                    budget,
                    &EvidenceReadOptions {
                        if_evidence: Some(validator),
                        ..Default::default()
                    },
                )?;
                assert!(unchanged.content.is_none());
            }
        }
        assert!(kernel.read_file(path, 1, count + 1, 100).is_err());
        let ordinary = kernel.context(path, count, 1, 1, 7)?;
        let conditional = kernel.context_conditional(path, count, 1, 1, 7, &Default::default())?;
        assert_eq!(
            serde_json::to_value(ordinary)?,
            serde_json::to_value(conditional.content.unwrap())?
        );
        assert!(kernel.context(path, count + 1, 0, 0, 7).is_err());
    }
    Ok(())
}
