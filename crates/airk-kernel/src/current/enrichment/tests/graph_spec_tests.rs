// SPDX-License-Identifier: Apache-2.0
//! Pure legacy-spec projection plus actual current native WordVector readiness.
use super::*;

#[test]
fn saved_unsupported_graph_spec_never_reports_ready_and_preserves_scoped_metadata() -> Result<()> {
    let (_owner, kernel) = pending_fixture()?;
    kernel.run_scheduled_enrichment()?;
    assert_eq!(
        kernel.status()?.semantic_readiness.state,
        SemanticState::Ready
    );
    let read = kernel.current_reader()?;
    let mut state = read.collection_state()?.context("fixture state missing")?;
    assert_eq!(state.counts.vector_eligible, 1);
    assert_eq!(read.head().graph_head.allocated_count, 0);
    // The plain head has no allocated graph. Check the legacy adapter with
    // retained v1/v2 specification vectors for dimension 2 and a fixed pipeline.
    let pipeline = Sha256Digest::from_bytes([0x37; 32]);
    state.configuration.model.as_mut().unwrap().pipeline_digest = pipeline;
    let mut graph = read.head().graph_head.scope.clone();
    graph.record_bytes = 204;
    graph.specification =
        "1f3720c856066421aaf0719344b6310e1fcfc5a1feab3521394e7855319256da".parse()?;
    assert!(
        graph_specification_readiness(&graph, 2, &state, DefaultSearchPolicy::RequireComplete)?
            .is_none()
    );
    let mut legacy = graph.clone();
    legacy.specification =
        "d5e5579cf3e207fc038566d82d790d5e940471b798e0228793a78dacbc79e281".parse()?;
    assert_ne!(legacy.specification, graph.specification);
    let unavailable =
        graph_specification_readiness(&legacy, 2, &state, DefaultSearchPolicy::RequireComplete)?
            .unwrap();
    assert_eq!(unavailable.state, SemanticState::Unavailable);
    assert_eq!(
        unavailable.default_search_policy,
        DefaultSearchPolicy::RequireComplete
    );
    assert_eq!(unavailable.selected_artifacts, 1);
    assert_eq!(
        (unavailable.completed_artifacts, unavailable.completed_units),
        (0, 0)
    );
    assert_eq!(unavailable.pipeline_digest, Some(pipeline));
    assert_eq!(
        unavailable.selection_digest,
        Some(state.configuration.vector_selection.digest()?)
    );
    assert!(
        unavailable.selected_units.is_none()
            && unavailable.first_ready_unix_ms.is_none()
            && unavailable.fully_ready_unix_ms.is_none()
    );
    assert!(unavailable.failure.unwrap().contains("Rebuild the index"));
    let mut malformed = graph.clone();
    malformed.record_bytes -= 4;
    assert_eq!(
        graph_specification_readiness(&malformed, 2, &state, DefaultSearchPolicy::RequireComplete)?
            .unwrap()
            .state,
        SemanticState::Unavailable
    );
    let mut disabled = state.clone();
    disabled.configuration.model = None;
    assert!(
        graph_specification_readiness(&legacy, 2, &disabled, DefaultSearchPolicy::RequireComplete)?
            .is_none()
    );
    Ok(())
}
