// SPDX-License-Identifier: Apache-2.0
//! Default and explicit searches share the same cited lexical results.
use super::*;
use crate::Kernel;
use airk_core::search_execution::ServedMode;
use std::fs;

#[test]
fn product_search_uses_the_expected_profile() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("first.txt"), "Cobalt harbor permit\n")?;
    fs::write(root.path().join("second.txt"), "Cobalt quarry\n")?;
    let kernel = Kernel::open(root.path(), None)?;
    kernel.index()?;
    let query = SearchQuery {
        text: "cobalt harbor".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };

    for (mode, requested_mode) in [
        (CurrentSearchMode::Default, RequestedMode::Default),
        (CurrentSearchMode::Lexical, RequestedMode::Lexical),
    ] {
        let reply =
            kernel.search_response_with_filters(&query, mode, None, &SearchFilters::default())?;
        let execution = reply
            .execution
            .context("missing search execution receipt")?;
        assert_eq!(execution.version, 2);
        assert_eq!(execution.requested_mode, requested_mode);
        assert_eq!(execution.served_mode, ServedMode::Lexical);
        assert!(!reply.truncated);
        assert_eq!(reply.hits.len(), 1);
        assert_eq!(reply.hits[0].citation.path, "first.txt");
        assert_eq!(reply.hits[0].text.trim_end(), "Cobalt harbor permit");
    }
    Ok(())
}
