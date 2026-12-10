# Developer model preparation and evaluation

AIRK loads its two embedded CPU models in the native service. To prepare or
verify their offline cache, use [the checkpoint converter](../../scripts/indexing-plan/README.md#offline-model-cache).
Run the MiniLM numerical panel with the retrieval crate's
`minilm_fidelity_against_all_frozen_windows_vectors` Nextest case and the
verified cache in `AIRK_BUNDLED_MODEL_DIR`. The independent reference files
and their original hashes are in [fixtures/inference-reference](../../fixtures/inference-reference/).
For one gte CPU measurement run `python -B tools/retrieval-train/resource_probe.py --service <airksvc>`.
The service emits its own timing receipt.

The remaining developer tools prepare source data and grade retained studies.
Original observations and weights stay under `artifacts/`. The 24 questions in
`pilot.json` carry the original author, retrieved source revision and evidence
anchors. To recheck an existing pilot report, run
`python -B tools/retrieval-train/baseline.py --receipt <report> --receipt-sha256 <original-hash>`.
This reads the source at the frozen Git revision and recomputes both ranking cutoffs.

For historical development encoder inputs, `verify_encoder_inputs.py` checks
the twelve recorded cases and the digest of their source receipt.
`verify_encoder_fp32.py` compares the separately retained eager and reference
vectors. Both require the original receipt hashes as arguments.
`compile_reference.py` verifies archived candidate tokenization and prompt
positions using its pinned local tokenizer. Its `--help` lists the inputs.

`development-adoptions.json` records exact reviewed paper hashes, attribution,
license/version and permitted scope. `qasper_development.py` materializes the one
approved QASPER development view from the privately retained verified archive and
arXiv metadata. It preserves all original human annotation alternatives and the
publisher validation split, excludes quote-bearing passages and figures/tables,
and reports unresolved alignment and disagreement. It does not invent consensus,
training permission or final evaluation gold. Its output and original annotations
remain private under `artifacts/`.

The following tools preserve the development corpus and its evaluation procedures.

- `human_corpus.py` retains original QASPER/Hotpot human alternatives and exact
  rights decisions. Hotpot is evaluation-only and never feeds weight training.
- `materialize_sources.py` preserves whole-source paragraph order, original byte
  mappings and pre-score goal IDs. `goal_rubric.py` projects original answers and
  evidence to exact source spans; its utility labels are mechanical projections,
  not human judgments of AIRK actions, authority, gaps or sufficiency.
- `native_goal_client.py` retains complete native requests/results through the
  original-instance persistent W4/I2 session and checks actual helper/child exit.
  `goal_sources.py` authenticates original source/citation bytes and publication;
  `goal_trial.py` drives equal-budget local-agent followups and same-alternative
  human grading. `calibration_labels.py` labels actual native counterfactual reads
  without leaking another choice's observation or inventing human action labels.
- `split_model_assets.py` creates private ordered parts no larger than1GiB and
  verifies their complete logical digest. It emits developer evidence, not a
  handwritten native download schema, and never hosts or uploads payloads.
- `aggregate_native_retrieval.py` requires all six complete native family
  receipts, the same frozen 205 questions, model identities, source closure and
  query budget before human grading. It preserves original raw fields and
  artifact identities. Legacy retrospective source bindings remain explicitly
  retrospective; they never manufacture a before-run source seal.
- `audit_sources.py` checks the complete licensed source roster and hashes twice
  with actual UTC observations. Its requested phase label does not establish
  timing relative to a different process. `grade_native_retrieval.py` grades
  actual returned byte ranges against original alternatives, never whole-paper
  membership or unions of different human alternatives.
- `goal_summary.py` accounts for all fixed-population trials and reports both
  paired controls. The primary turns gate uses the baseline selected only by
  baseline completion, then its own completed-task turns, then the frozen
  deterministic tie break; an empty common-success set cannot pass.

`context_action_facts.py --protocol <private-protocol.json> --protocol-sha256 <sha256> --output <fresh-private-output>`
prepares data-only publisher facts from pinned inputs. Its protocol supplies input
paths and hashes; the repository contains no human answers or private protocol.
The producer inspects structural split metadata before decoding text: only approved
QASPER TRAIN and the exact CAL question roster enter the output. It rejects paper
family overlap, ambiguous selectors and changed source/rights hashes. All Hotpot,
TEST, developer evaluation and other closed populations remain excluded. Original
human alternatives stay separate, and original answers are archived separately.

Reference completion and a useful support addition are mechanical projections of
original annotations, not new human action, gap, role or sufficiency judgments.
Full-paragraph controls do not certify cropped native evidence windows. The native
owner must validate actual returned spans and every whole-card hypothesis. Requests
is one TRAIN-only source family: pinned archive/LICENSE/NOTICE bytes and read-only
AST/doctest parsing support structural predicates; source and examples never run.
There is no independent structural CAL population here, so those classes remain
unqualified. Clarification, counterevidence and general sufficiency are unsupported.
No model, native request/roster, prompt, tensor or qualification is produced. Run
`python -B tools/retrieval-train/test_context_action_facts.py` for seven synthetic
split, annotation, rights/source and structural-predicate controls.

The baseline, goal, source-presentation and resource freeze JSON files preserve
the approved before-score rules. The additional CPU8 proposal is a distinct
hardware profile; it does not waive failed CPU1 measurements or transfer
qualification.
