# SPDX-License-Identifier: Apache-2.0
FROM node:24.15.0-bookworm-slim AS node-toolchain
FROM rust:1.100.1-slim-bookworm AS toolchain
# Node/npm are build tools only; the final runtime stage copies native payloads.
COPY --from=node-toolchain /usr/local/bin/node /usr/local/bin/node
COPY --from=node-toolchain /usr/local/lib/node_modules/npm /usr/local/lib/node_modules/npm
RUN ln -s ../lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm
RUN apt-get update && apt-get install -y --no-install-recommends build-essential python3 curl ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /build
ENV CARGO_BUILD_JOBS=2
ENV CARGO_INCREMENTAL=0
# Verify the pinned test tool for the build host; CI qualifies Linux x64.
RUN case "$(uname -m)" in \
      x86_64) nextest_arch=x86_64; nextest_sha=223ba936714cc861a9cdedad5a8eb664dfdd69d6fbdf6cea6aa8184f523290dc ;; \
      aarch64) nextest_arch=aarch64; nextest_sha=81469eb963ef883fd590e60189e77d6aba3d91b418591d3391f50fe3e9480d2b ;; \
      *) exit 1 ;; esac \
    && curl --fail --location --retry 3 -o /tmp/nextest.tar.gz \
      "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-0.9.148/cargo-nextest-0.9.148-${nextest_arch}-unknown-linux-gnu.tar.gz" \
    && echo "${nextest_sha}  /tmp/nextest.tar.gz" | sha256sum -c - \
    && tar -xzf /tmp/nextest.tar.gz -C /usr/local/cargo/bin cargo-nextest \
    && rm /tmp/nextest.tar.gz
FROM python:3.13.7-slim-bookworm AS model-inputs
WORKDIR /build
COPY scripts/model-build-inputs.py scripts/provision-local-model.py ./scripts/
COPY crates/airk-retrieval/src/model_catalog.json ./crates/airk-retrieval/src/
COPY scripts/workbench-scoring/gte-catalog.json ./scripts/workbench-scoring/
COPY scripts/indexing-plan/convert_checkpoints.py ./scripts/indexing-plan/
COPY third_party/models/minilm-LICENSE.txt ./third_party/models/
COPY scripts/workbench-scoring/LICENSE-Apache-2.0.txt scripts/workbench-scoring/NOTICE.md ./scripts/workbench-scoring/
RUN python -m pip install --no-cache-dir --only-binary=:all: numpy==2.3.2
RUN python -I -B scripts/model-build-inputs.py fetch --destination /build/model-sources \
    && python -I -B scripts/provision-local-model.py --source-directory /build/model-sources --destination /build/model-assets \
    && rm -r /build/model-sources

FROM toolchain AS source
COPY --from=model-inputs /build/model-assets /build/model-assets
COPY Dockerfile .dockerignore ./
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY .cargo/config.toml ./.cargo/config.toml
COPY crates ./crates
# Native and extension tests share this exact public authority-digest fixture.
COPY packages/vscode/src/test/fixtures/httpAuthorityDigest.json ./packages/vscode/src/test/fixtures/httpAuthorityDigest.json
COPY .config/nextest.toml ./.config/nextest.toml
COPY scripts/ci-metrics.py scripts/ci-prune-target.py ./scripts/
COPY scripts/license-notices.py scripts/provision-local-model.py scripts/model-build-inputs.py ./scripts/
COPY scripts/indexing-plan/convert_checkpoints.py ./scripts/indexing-plan/convert_checkpoints.py
COPY scripts/model-policy.py scripts/macho-identity.py ./scripts/
COPY scripts/build-service-runtime.py scripts/build-service-container.py ./scripts/
COPY scripts/workbench-scoring/gte-catalog.json scripts/workbench-scoring/LICENSE-Apache-2.0.txt scripts/workbench-scoring/NOTICE.md ./scripts/workbench-scoring/
COPY scripts/workbench-scoring/gte-panel-fp32.json ./scripts/workbench-scoring/gte-panel-fp32.json
COPY scripts/workbench-scoring/gte-panel-tensors.json ./scripts/workbench-scoring/gte-panel-tensors.json
COPY scripts/workbench-scoring/gte-reference.json ./scripts/workbench-scoring/gte-reference.json
COPY scripts/container-build-user.sh ./scripts/
COPY LICENSE NOTICE THIRD_PARTY_NOTICES.md ./
COPY third_party/models/minilm-LICENSE.txt ./third_party/models/minilm-LICENSE.txt
# Verify the service smoke against the native catalog before packaging.
COPY fixtures/models/model-policy.json ./fixtures/models/model-policy.json
ENV AIRK_BUNDLED_MODEL_DIR=/build/model-assets

COPY third_party/licenses ./third_party/licenses
COPY fixtures/inference-reference/gte-inputs.json ./fixtures/inference-reference/gte-inputs.json
COPY fixtures/inference-reference/gte-panel-fp32.json ./fixtures/inference-reference/gte-panel-fp32.json
COPY fixtures/inference-reference/gte-precision-controls.json ./fixtures/inference-reference/gte-precision-controls.json
COPY fixtures/inference-reference/gte-scores.json ./fixtures/inference-reference/gte-scores.json
COPY fixtures/inference-reference/minilm.f32le ./fixtures/inference-reference/minilm.f32le
COPY fixtures/inference-reference/minilm-inputs.json ./fixtures/inference-reference/minilm-inputs.json

# Exact transitive Admin and generated metadata inputs.
COPY packages/admin/src/ReviewScreen.tsx ./packages/admin/src/ReviewScreen.tsx
COPY packages/admin/src/EvidenceToolsScreen.tsx ./packages/admin/src/EvidenceToolsScreen.tsx
COPY packages/admin/src/searchScope.ts ./packages/admin/src/searchScope.ts
COPY packages/admin/src/BrowserAgentProfiles.tsx ./packages/admin/src/BrowserAgentProfiles.tsx
COPY packages/admin/src/addFolder.tsx ./packages/admin/src/addFolder.tsx
COPY packages/admin/src/browserReview.ts ./packages/admin/src/browserReview.ts
COPY packages/admin/src/browserEvidenceRoutes.ts ./packages/admin/src/browserEvidenceRoutes.ts
COPY packages/admin/src/catalogChange.tsx ./packages/admin/src/catalogChange.tsx
COPY packages/admin/src/catalogList.tsx ./packages/admin/src/catalogList.tsx
COPY packages/admin/src/evidenceExports.ts ./packages/admin/src/evidenceExports.ts
COPY packages/admin/src/folderPrefill.ts ./packages/admin/src/folderPrefill.ts
COPY packages/admin/src/guidedEvidence.ts ./packages/admin/src/guidedEvidence.ts
COPY packages/admin/src/indexPage.tsx ./packages/admin/src/indexPage.tsx
COPY packages/admin/src/pageParts.tsx ./packages/admin/src/pageParts.tsx
COPY packages/admin/src/projectsPage.tsx ./packages/admin/src/projectsPage.tsx
COPY packages/admin/src/reviewRead.ts ./packages/admin/src/reviewRead.ts
COPY packages/ui/src/destinations.ts ./packages/ui/src/destinations.ts
COPY packages/ui/src/workbench-page-titles.json ./packages/ui/src/workbench-page-titles.json
COPY packages/ui/src/evidenceCore.ts ./packages/ui/src/evidenceCore.ts
COPY packages/ui/src/nativeMetadataCodec.ts ./packages/ui/src/nativeMetadataCodec.ts
COPY packages/ui/src/review.ts ./packages/ui/src/review.ts
COPY packages/ui/src/terms.ts ./packages/ui/src/terms.ts
COPY packages/vscode/package-lock.json ./packages/vscode/package-lock.json
COPY packages/vscode/package.json ./packages/vscode/package.json
COPY packages/vscode/scripts/build-metadata-codec.cjs ./packages/vscode/scripts/build-metadata-codec.cjs
COPY packages/vscode/src/evidenceRows.ts ./packages/vscode/src/evidenceRows.ts
COPY packages/vscode/src/explorerContracts.ts ./packages/vscode/src/explorerContracts.ts
COPY packages/vscode/src/explorerErrors.ts ./packages/vscode/src/explorerErrors.ts
COPY packages/vscode/src/explorerEvidenceCore.ts ./packages/vscode/src/explorerEvidenceCore.ts
COPY packages/vscode/src/explorerFacts.ts ./packages/vscode/src/explorerFacts.ts
COPY packages/vscode/src/explorerReviewCore.ts ./packages/vscode/src/explorerReviewCore.ts
COPY packages/vscode/src/explorerSearch.ts ./packages/vscode/src/explorerSearch.ts
COPY packages/vscode/src/explorerStatus.ts ./packages/vscode/src/explorerStatus.ts
COPY packages/vscode/src/generated/readBudget.ts ./packages/vscode/src/generated/readBudget.ts
COPY packages/vscode/src/indexingCatalog.ts ./packages/vscode/src/indexingCatalog.ts
COPY packages/vscode/src/managementStatus.ts ./packages/vscode/src/managementStatus.ts
COPY packages/vscode/src/nativeMessageLimits.ts ./packages/vscode/src/nativeMessageLimits.ts
COPY packages/vscode/src/nativeMetadataCodec.d.ts ./packages/vscode/src/nativeMetadataCodec.d.ts
COPY packages/vscode/src/nativeMetadataCodec.js ./packages/vscode/src/nativeMetadataCodec.js
COPY packages/vscode/src/publications.ts ./packages/vscode/src/publications.ts
COPY packages/vscode/src/sourceVerification.ts ./packages/vscode/src/sourceVerification.ts

# Exact external test inputs are reviewed in scripts/container-inputs.json.
COPY fixtures/split/i2/transport_budget.json ./fixtures/split/i2/transport_budget.json
COPY packages/admin/src/dataRootDefault.ts ./packages/admin/src/dataRootDefault.ts
COPY packages/admin/src/preparedActions.tsx ./packages/admin/src/preparedActions.tsx
COPY packages/admin/src/preparedMutations.ts ./packages/admin/src/preparedMutations.ts
COPY packages/ui/src/usagePresentation.ts ./packages/ui/src/usagePresentation.ts
COPY fixtures/split/i3/events_and_rates.json ./fixtures/split/i3/events_and_rates.json
COPY packages/vscode/src/adminUiContract.ts ./packages/vscode/src/adminUiContract.ts
COPY packages/ui/src/navigation.ts ./packages/ui/src/navigation.ts
COPY packages/ui/src/nativeSessionLifetime.ts ./packages/ui/src/nativeSessionLifetime.ts
COPY packages/ui/src/apiPort.ts ./packages/ui/src/apiPort.ts
COPY packages/admin/src/generatedActions.ts ./packages/admin/src/generatedActions.ts
COPY fixtures/split/i4/inno_handoff.json ./fixtures/split/i4/inno_handoff.json
COPY fixtures/split/native_admin/chunks.json ./fixtures/split/native_admin/chunks.json
COPY fixtures/split/catalog/split_grouping.json ./fixtures/split/catalog/split_grouping.json
COPY fixtures/split/i4/wrapper_utf8_operation.json ./fixtures/split/i4/wrapper_utf8_operation.json
COPY docs/cli-reference.md ./docs/cli-reference.md
COPY docs/research/contracts-v190/fixtures.json ./docs/research/contracts-v190/fixtures.json
COPY fixtures/schema/airk-state-1/catalog-schema11-backup.meta.json ./fixtures/schema/airk-state-1/catalog-schema11-backup.meta.json
COPY fixtures/schema/airk-state-1/catalog-schema11-backup.objects.json ./fixtures/schema/airk-state-1/catalog-schema11-backup.objects.json
COPY fixtures/schema/airk-state-1/current.service.meta.json ./fixtures/schema/airk-state-1/current.service.meta.json
COPY fixtures/schema/airk-state-1/current.service.objects.json ./fixtures/schema/airk-state-1/current.service.objects.json
COPY fixtures/schema/airk-state-1/current.standalone.meta.json ./fixtures/schema/airk-state-1/current.standalone.meta.json
COPY fixtures/schema/airk-state-1/current.standalone.objects.json ./fixtures/schema/airk-state-1/current.standalone.objects.json
COPY fixtures/schema/airk-state-1/scheduler-1.2.meta.json ./fixtures/schema/airk-state-1/scheduler-1.2.meta.json
COPY fixtures/schema/airk-state-1/scheduler-1.2.objects.json ./fixtures/schema/airk-state-1/scheduler-1.2.objects.json
COPY fixtures/schema/airk-state-1/service-1.4.adopted-policy0.meta.json ./fixtures/schema/airk-state-1/service-1.4.adopted-policy0.meta.json
COPY fixtures/schema/airk-state-1/service-1.4.adopted-policy0.objects.json ./fixtures/schema/airk-state-1/service-1.4.adopted-policy0.objects.json
COPY fixtures/schema/airk-state-1/service-1.4.adopted-policy1.meta.json ./fixtures/schema/airk-state-1/service-1.4.adopted-policy1.meta.json
COPY fixtures/schema/airk-state-1/service-1.4.adopted-policy1.objects.json ./fixtures/schema/airk-state-1/service-1.4.adopted-policy1.objects.json
COPY fixtures/schema/airk-state-1/service-1.4.authority0.meta.json ./fixtures/schema/airk-state-1/service-1.4.authority0.meta.json
COPY fixtures/schema/airk-state-1/service-1.4.authority0.objects.json ./fixtures/schema/airk-state-1/service-1.4.authority0.objects.json
COPY fixtures/schema/airk-state-1/service-1.4.authority1-armed.meta.json ./fixtures/schema/airk-state-1/service-1.4.authority1-armed.meta.json
COPY fixtures/schema/airk-state-1/service-1.4.authority1-armed.objects.json ./fixtures/schema/airk-state-1/service-1.4.authority1-armed.objects.json
COPY fixtures/schema/airk-state-1/service-1.4.authority1.meta.json ./fixtures/schema/airk-state-1/service-1.4.authority1.meta.json
COPY fixtures/schema/airk-state-1/service-1.4.authority1.objects.json ./fixtures/schema/airk-state-1/service-1.4.authority1.objects.json
COPY fixtures/schema/airk-state-1/service-1.4.policy1-armed.meta.json ./fixtures/schema/airk-state-1/service-1.4.policy1-armed.meta.json
COPY fixtures/schema/airk-state-1/service-1.4.policy1-armed.objects.json ./fixtures/schema/airk-state-1/service-1.4.policy1-armed.objects.json
COPY fixtures/schema/airk-state-1/service-1.4.policy1.meta.json ./fixtures/schema/airk-state-1/service-1.4.policy1.meta.json
COPY fixtures/schema/airk-state-1/service-1.4.policy1.objects.json ./fixtures/schema/airk-state-1/service-1.4.policy1.objects.json
COPY fixtures/schema/airk-state-1/service-1.4.schema11.meta.json ./fixtures/schema/airk-state-1/service-1.4.schema11.meta.json
COPY fixtures/schema/airk-state-1/service-1.4.schema11.objects.json ./fixtures/schema/airk-state-1/service-1.4.schema11.objects.json
COPY fixtures/schema/airk-state-1/usage.base.meta.json ./fixtures/schema/airk-state-1/usage.base.meta.json
COPY fixtures/schema/airk-state-1/usage.base.objects.json ./fixtures/schema/airk-state-1/usage.base.objects.json
COPY fixtures/schema/airk-state-1/usage.supplemental.meta.json ./fixtures/schema/airk-state-1/usage.supplemental.meta.json
COPY fixtures/schema/airk-state-1/usage.supplemental.objects.json ./fixtures/schema/airk-state-1/usage.supplemental.objects.json
COPY fixtures/schema/airk-state-1-terminal/manifest.json ./fixtures/schema/airk-state-1-terminal/manifest.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority0.meta.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority0.meta.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority0.objects.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority0.objects.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority1-schema13.meta.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority1-schema13.meta.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority1-schema13.objects.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority1-schema13.objects.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority1.meta.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority1.meta.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority1.objects.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-authority1.objects.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1-descriptions.meta.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1-descriptions.meta.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1-descriptions.objects.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1-descriptions.objects.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1-schema13.meta.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1-schema13.meta.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1-schema13.objects.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1-schema13.objects.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1.meta.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1.meta.json
COPY fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1.objects.json ./fixtures/schema/airk-state-1-terminal/service-1.4.terminal-policy1.objects.json
COPY fixtures/split/i2/error_lines.json ./fixtures/split/i2/error_lines.json
COPY fixtures/split/i2/exit_codes.json ./fixtures/split/i2/exit_codes.json
COPY fixtures/split/i2/status.json ./fixtures/split/i2/status.json
COPY fixtures/split/i2/version.json ./fixtures/split/i2/version.json
COPY fixtures/split/i3/admin_operations.json ./fixtures/split/i3/admin_operations.json
COPY fixtures/split/i3/cpu-scoring.json ./fixtures/split/i3/cpu-scoring.json
COPY fixtures/split/i3/mutation_preparation.json ./fixtures/split/i3/mutation_preparation.json
COPY fixtures/split/i3/admission_cases.json ./fixtures/split/i3/admission_cases.json
COPY fixtures/split/i3/agent_inventory_cases.json ./fixtures/split/i3/agent_inventory_cases.json
COPY fixtures/split/i3/envelopes.json ./fixtures/split/i3/envelopes.json
COPY fixtures/split/i3/headers.json ./fixtures/split/i3/headers.json
COPY fixtures/split/i3/launch_exchange.json ./fixtures/split/i3/launch_exchange.json
COPY fixtures/split/i3/native_outcomes.json ./fixtures/split/i3/native_outcomes.json
COPY fixtures/split/i3/recovery_reviews.json ./fixtures/split/i3/recovery_reviews.json
COPY fixtures/split/i4/i4_cases.json ./fixtures/split/i4/i4_cases.json
COPY fixtures/split/i1/control_methods.json ./fixtures/split/i1/control_methods.json
COPY fixtures/split/i1/tools_call_read_attempt.json ./fixtures/split/i1/tools_call_read_attempt.json
COPY fixtures/split/i1/window_plane.json ./fixtures/split/i1/window_plane.json
COPY fixtures/split/i1/admin_launch_code.json ./fixtures/split/i1/admin_launch_code.json
COPY fixtures/split/agents/covering-tree/src/Notebook/PageCursor.cs ./fixtures/split/agents/covering-tree/src/Notebook/PageCursor.cs
COPY fixtures/split/agents/covering-tree/src/Notebook/Notebook.csproj ./fixtures/split/agents/covering-tree/src/Notebook/Notebook.csproj
COPY fixtures/split/agents/covering-tree/tests/Notebook.Tests/BookmarkTests.cs ./fixtures/split/agents/covering-tree/tests/Notebook.Tests/BookmarkTests.cs
COPY fixtures/split/agents/covering-tree/tests/Notebook.Tests/MarginTests.cs ./fixtures/split/agents/covering-tree/tests/Notebook.Tests/MarginTests.cs
COPY fixtures/split/agents/covering-tree/tests/Notebook.Tests/Notebook.Tests.csproj ./fixtures/split/agents/covering-tree/tests/Notebook.Tests/Notebook.Tests.csproj
COPY fixtures/split/agents/config_cases.json ./fixtures/split/agents/config_cases.json
COPY fixtures/split/agents/config_edits/cases.json ./fixtures/split/agents/config_edits/cases.json
COPY fixtures/split/agents/config_edits/linux-conflict.json ./fixtures/split/agents/config_edits/linux-conflict.json
COPY fixtures/split/agents/config_edits/linux-deletion-refused.json ./fixtures/split/agents/config_edits/linux-deletion-refused.json
COPY fixtures/split/agents/config_edits/linux-open-writer-oversized.json ./fixtures/split/agents/config_edits/linux-open-writer-oversized.json
COPY fixtures/split/agents/config_edits/linux-prepared.json ./fixtures/split/agents/config_edits/linux-prepared.json
COPY fixtures/split/agents/config_edits/linux-published.json ./fixtures/split/agents/config_edits/linux-published.json
COPY fixtures/split/agents/config_edits/linux-started.json ./fixtures/split/agents/config_edits/linux-started.json
COPY fixtures/split/agents/config_edits/linux-unknown.json ./fixtures/split/agents/config_edits/linux-unknown.json
COPY fixtures/split/agents/config_edits/macos-published.json ./fixtures/split/agents/config_edits/macos-published.json
COPY fixtures/split/agents/config_edits/marker-unix.json ./fixtures/split/agents/config_edits/marker-unix.json
COPY fixtures/split/agents/config_edits/marker-windows.json ./fixtures/split/agents/config_edits/marker-windows.json
COPY fixtures/split/agents/config_edits/windows-error-1177.json ./fixtures/split/agents/config_edits/windows-error-1177.json
COPY fixtures/split/agents/config_edits/windows-published.json ./fixtures/split/agents/config_edits/windows-published.json
COPY fixtures/split/agents/entry_remove_cases.json ./fixtures/split/agents/entry_remove_cases.json
COPY fixtures/split/agents/open_access.json ./fixtures/split/agents/open_access.json
COPY fixtures/split/agents/registry-policy3-descriptions.objects.json ./fixtures/split/agents/registry-policy3-descriptions.objects.json
COPY fixtures/split/agents/registry-policy3-descriptions.meta.json ./fixtures/split/agents/registry-policy3-descriptions.meta.json
COPY scripts/vector-engine-fixture/sample.md ./scripts/vector-engine-fixture/sample.md
COPY fixtures/vector-engine-predecessor ./fixtures/vector-engine-predecessor
COPY fixtures/split/parity ./fixtures/split/parity
COPY fixtures/split/i1/request_recovery.json ./fixtures/split/i1/request_recovery.json
COPY fixtures/split/i1/selection_authority.json ./fixtures/split/i1/selection_authority.json
COPY fixtures/split/i4/role_admission.json ./fixtures/split/i4/role_admission.json
COPY fixtures/split/i4/interruptions.json ./fixtures/split/i4/interruptions.json
COPY fixtures/split/i4/setup_recovery.json ./fixtures/split/i4/setup_recovery.json
COPY fixtures/split/i4/setup_active.json ./fixtures/split/i4/setup_active.json
COPY fixtures/split/i4/portable_cases.json ./fixtures/split/i4/portable_cases.json
COPY fixtures/split/ui_pilot ./fixtures/split/ui_pilot
COPY fixtures/split/receipts/runtime_metadata_cases.json ./fixtures/split/receipts/runtime_metadata_cases.json
COPY fixtures/split/receipts/pair_metadata_3.json ./fixtures/split/receipts/pair_metadata_3.json
COPY fixtures/wire/airkctl_session_frames.json ./fixtures/wire/airkctl_session_frames.json
COPY fixtures/wire/catalog_receipt.json ./fixtures/wire/catalog_receipt.json
COPY fixtures/wire/combined_budgets.json ./fixtures/wire/combined_budgets.json
COPY fixtures/wire/native_outcomes.json ./fixtures/wire/native_outcomes.json
COPY fixtures/wire/read_retry_decisions.json ./fixtures/wire/read_retry_decisions.json
COPY fixtures/wire/read_retry_envelopes.json ./fixtures/wire/read_retry_envelopes.json
COPY fixtures/wire/session_frames.json ./fixtures/wire/session_frames.json
COPY fixtures/wire/usage_page.json ./fixtures/wire/usage_page.json
COPY packages/admin/src/bundledHelp.tsx ./packages/admin/src/bundledHelp.tsx
COPY packages/admin/src/pilotPane.tsx ./packages/admin/src/pilotPane.tsx
COPY packages/ui/generated/help-manifest.json ./packages/ui/generated/help-manifest.json
COPY packages/ui/src/browserPilot.ts ./packages/ui/src/browserPilot.ts
COPY packages/ui/src/helpMarkdown.ts ./packages/ui/src/helpMarkdown.ts
COPY packages/ui/src/helpRoute.ts ./packages/ui/src/helpRoute.ts
COPY packages/ui/src/helpSchema.ts ./packages/ui/src/helpSchema.ts
COPY packages/ui/src/helpSearch.ts ./packages/ui/src/helpSearch.ts
COPY packages/ui/src/helpToolPresentation.ts ./packages/ui/src/helpToolPresentation.ts
COPY packages/ui/src/pilotContract.ts ./packages/ui/src/pilotContract.ts
COPY packages/ui/src/pilotPresentation.ts ./packages/ui/src/pilotPresentation.ts
COPY packages/ui/src/pilotProjection.ts ./packages/ui/src/pilotProjection.ts
COPY packages/vscode/src/generated/i2.ts ./packages/vscode/src/generated/i2.ts
COPY packages/vscode/src/uiPilotContract.ts ./packages/vscode/src/uiPilotContract.ts
COPY packages/vscode/src/serviceLifecycle.ts ./packages/vscode/src/serviceLifecycle.ts
COPY packages/contracts-gen/vector_engine.ts ./packages/contracts-gen/vector_engine.ts
COPY packages/contracts-gen/vector_engine.schema.json ./packages/contracts-gen/vector_engine.schema.json
COPY packages/contracts-gen/i3.schema.json ./packages/contracts-gen/i3.schema.json
COPY packages/vscode/src/generated/i2.schema.json ./packages/vscode/src/generated/i2.schema.json
COPY scripts/check-container.py ./scripts/check-container.py
COPY scripts/test_time.py ./scripts/test_time.py
COPY scripts/check-macos-direct-runtime.py ./scripts/check-macos-direct-runtime.py
COPY scripts/check-managed-runtime.py ./scripts/check-managed-runtime.py
COPY scripts/check-runtime-activation.py ./scripts/check-runtime-activation.py
COPY scripts/check-service-clients.py ./scripts/check-service-clients.py
COPY scripts/check-service-install.py ./scripts/check-service-install.py
COPY scripts/check-tokenizer-calibration.py ./scripts/check-tokenizer-calibration.py
COPY scripts/check-usage-inputs.py ./scripts/check-usage-inputs.py
COPY scripts/container-inputs.json ./scripts/container-inputs.json
COPY scripts/signing-identity.json ./scripts/signing-identity.json
COPY tools/parser-train/conversational-regression-v4.json ./tools/parser-train/conversational-regression-v4.json
COPY tools/parser-train/evaluation.json ./tools/parser-train/evaluation.json
COPY tools/parser-train/fixtures-v2.json ./tools/parser-train/fixtures-v2.json
COPY tools/parser-train/fixtures.json ./tools/parser-train/fixtures.json
COPY tools/parser-train/inference.json ./tools/parser-train/inference.json
COPY tools/parser-train/manifest.json ./tools/parser-train/manifest.json
COPY tools/parser-train/novel-role-queries.json ./tools/parser-train/novel-role-queries.json
COPY tools/parser-train/role-queries.json ./tools/parser-train/role-queries.json
COPY tools/parser-train/safety.json ./tools/parser-train/safety.json

COPY packages/admin/build.mjs ./packages/admin/build.mjs
COPY packages/admin/package-lock.json ./packages/admin/package-lock.json
COPY packages/admin/package.json ./packages/admin/package.json
COPY packages/admin/src/activity.tsx ./packages/admin/src/activity.tsx
COPY packages/admin/src/activityRequests.ts ./packages/admin/src/activityRequests.ts
COPY packages/admin/src/agents.tsx ./packages/admin/src/agents.tsx
COPY packages/admin/src/api.ts ./packages/admin/src/api.ts
COPY packages/admin/src/app.css ./packages/admin/src/app.css
COPY packages/admin/src/browser.css ./packages/admin/src/browser.css
COPY packages/admin/src/browserComposer.css ./packages/admin/src/browserComposer.css
COPY packages/admin/src/workbenchSearch.css ./packages/admin/src/workbenchSearch.css
COPY packages/ui/src/workbench/palette.css ./packages/ui/src/workbench/palette.css
COPY packages/ui/src/workbench/shell.css ./packages/ui/src/workbench/shell.css
COPY packages/admin/src/app.tsx ./packages/admin/src/app.tsx
COPY packages/admin/src/catalogRequests.ts ./packages/admin/src/catalogRequests.ts
COPY packages/admin/src/concurrencyNote.tsx ./packages/admin/src/concurrencyNote.tsx
COPY packages/admin/src/envelope.ts ./packages/admin/src/envelope.ts
COPY packages/admin/src/folderPicker.tsx ./packages/admin/src/folderPicker.tsx
COPY packages/admin/src/index.html ./packages/admin/src/index.html
COPY packages/admin/src/indexLibrary.tsx ./packages/admin/src/indexLibrary.tsx
COPY packages/admin/src/indexStatus.ts ./packages/admin/src/indexStatus.ts
COPY packages/admin/src/main.tsx ./packages/admin/src/main.tsx
COPY packages/admin/src/operations.ts ./packages/admin/src/operations.ts
COPY packages/admin/src/pageVisibility.ts ./packages/admin/src/pageVisibility.ts
COPY packages/admin/src/pages.tsx ./packages/admin/src/pages.tsx
COPY packages/admin/src/progress.tsx ./packages/admin/src/progress.tsx
COPY packages/admin/src/render.tsx ./packages/admin/src/render.tsx
COPY packages/admin/src/scopeConcurrency.ts ./packages/admin/src/scopeConcurrency.ts
COPY packages/admin/src/session.ts ./packages/admin/src/session.ts
COPY packages/admin/src/usage.tsx ./packages/admin/src/usage.tsx
COPY packages/admin/tsconfig.json ./packages/admin/tsconfig.json
COPY packages/contracts-gen/i3.agent-catalog.ts ./packages/contracts-gen/i3.agent-catalog.ts
COPY packages/contracts-gen/i3.ts ./packages/contracts-gen/i3.ts
COPY scripts/build-admin-assets.py ./scripts/build-admin-assets.py
COPY scripts/combined_evidence.py ./scripts/combined_evidence.py
COPY scripts/http_fixture.py ./scripts/http_fixture.py
COPY scripts/registry-settlements.json ./scripts/registry-settlements.json
COPY scripts/split_receipts.py ./scripts/split_receipts.py
COPY scripts/standalone-installer-contract.py ./scripts/standalone-installer-contract.py
# Additional exact Workbench source and test inputs.
COPY fixtures/split/agent_document/contract.json ./fixtures/split/agent_document/contract.json
COPY fixtures/split/agent_document/export.docx ./fixtures/split/agent_document/export.docx
COPY fixtures/split/agent_document/policy.pdf ./fixtures/split/agent_document/policy.pdf
COPY fixtures/split/catalog/public_tool_names.json ./fixtures/split/catalog/public_tool_names.json
COPY fixtures/split/i1/window_connection.json ./fixtures/split/i1/window_connection.json
COPY fixtures/split/i1/workbench_recording_proposal.json ./fixtures/split/i1/workbench_recording_proposal.json
COPY fixtures/split/i2/workbench_lifecycle/agent_permissions.json ./fixtures/split/i2/workbench_lifecycle/agent_permissions.json
COPY fixtures/split/i2/workbench_lifecycle/cases.json ./fixtures/split/i2/workbench_lifecycle/cases.json
COPY fixtures/split/i2/workbench_lifecycle/child-supervision-wire.json ./fixtures/split/i2/workbench_lifecycle/child-supervision-wire.json
COPY fixtures/split/i2/workbench_lifecycle/copilot_trust_feedback.json ./fixtures/split/i2/workbench_lifecycle/copilot_trust_feedback.json
COPY fixtures/split/i2/workbench_lifecycle/native-admission-claim.json ./fixtures/split/i2/workbench_lifecycle/native-admission-claim.json
COPY fixtures/split/i3/browser_access_cases.json ./fixtures/split/i3/browser_access_cases.json
COPY fixtures/split/i3/browser_feedback_cases.json ./fixtures/split/i3/browser_feedback_cases.json
COPY fixtures/split/i3/browser_feedback_owner_cases.json ./fixtures/split/i3/browser_feedback_owner_cases.json
COPY fixtures/split/i3/browser_permission_cases.json ./fixtures/split/i3/browser_permission_cases.json
COPY fixtures/split/i3/browser_preview_cases.json ./fixtures/split/i3/browser_preview_cases.json
COPY fixtures/split/i3/local_trust_cases.json ./fixtures/split/i3/local_trust_cases.json
COPY fixtures/split/i3/workbench_route_cases.json ./fixtures/split/i3/workbench_route_cases.json
COPY fixtures/split/i3/project_disposition_cases.json ./fixtures/split/i3/project_disposition_cases.json
COPY fixtures/split/i3/scoped_logs.json ./fixtures/split/i3/scoped_logs.json
COPY fixtures/split/i3/stale_review_answers.json ./fixtures/split/i3/stale_review_answers.json
COPY fixtures/split/i3/workbench_event_cases.json ./fixtures/split/i3/workbench_event_cases.json
COPY fixtures/split/i4/i4_records_2.json ./fixtures/split/i4/i4_records_2.json
COPY fixtures/split/i4/inno_handoff_2.json ./fixtures/split/i4/inno_handoff_2.json
COPY fixtures/split/i4/portable_records_2.json ./fixtures/split/i4/portable_records_2.json
COPY fixtures/split/i4/setup_active_2.json ./fixtures/split/i4/setup_active_2.json
COPY fixtures/split/i4/setup_recovery_2.json ./fixtures/split/i4/setup_recovery_2.json
COPY fixtures/split/receipts/build_receipt_3.json ./fixtures/split/receipts/build_receipt_3.json
COPY fixtures/split/receipts/pair_metadata_4.json ./fixtures/split/receipts/pair_metadata_4.json
COPY fixtures/split/workbench_help/no-project.json ./fixtures/split/workbench_help/no-project.json
COPY fixtures/split/workbench_help/ranking.json ./fixtures/split/workbench_help/ranking.json
COPY fixtures/wire/read_retry_member_states.json ./fixtures/wire/read_retry_member_states.json
COPY fixtures/wire/workbench_scope_evidence_cases.json ./fixtures/wire/workbench_scope_evidence_cases.json
COPY fixtures/wire/service_starting_status.json ./fixtures/wire/service_starting_status.json
COPY fixtures/workbench-v2/workspace/contracts/export-contract.docx ./fixtures/workbench-v2/workspace/contracts/export-contract.docx
COPY fixtures/workbench-v2/workspace/exporter/checks/test_csv_export.py ./fixtures/workbench-v2/workspace/exporter/checks/test_csv_export.py
COPY fixtures/workbench-v2/workspace/exporter/docs/export.md ./fixtures/workbench-v2/workspace/exporter/docs/export.md
COPY fixtures/workbench-v2/workspace/exporter/reviews/candidate-v2.rs ./fixtures/workbench-v2/workspace/exporter/reviews/candidate-v2.rs
COPY fixtures/workbench-v2/workspace/exporter/src/csv.rs ./fixtures/workbench-v2/workspace/exporter/src/csv.rs
COPY fixtures/workbench-v2/workspace/importer/tests/payout.rs ./fixtures/workbench-v2/workspace/importer/tests/payout.rs
COPY fixtures/workbench-v2/workspace/manuscript/docs/compatibility.md ./fixtures/workbench-v2/workspace/manuscript/docs/compatibility.md
COPY fixtures/workbench-v2/workspace/manuscript/revisions/patched/docx_writer.rs ./fixtures/workbench-v2/workspace/manuscript/revisions/patched/docx_writer.rs
COPY fixtures/workbench-v2/workspace/manuscript/src/docx_writer.rs ./fixtures/workbench-v2/workspace/manuscript/src/docx_writer.rs
COPY fixtures/workbench-v2/workspace/payments/payments-spec.md ./fixtures/workbench-v2/workspace/payments/payments-spec.md
COPY fixtures/workbench-v2/workspace/payments/Payments.xlsx ./fixtures/workbench-v2/workspace/payments/Payments.xlsx
COPY fixtures/workbench-v2/workspace/qa-exports/fixtures/two-scene.fixture.json ./fixtures/workbench-v2/workspace/qa-exports/fixtures/two-scene.fixture.json
COPY fixtures/workbench-v2/workspace/qa-exports/out/manuscript-old.docx ./fixtures/workbench-v2/workspace/qa-exports/out/manuscript-old.docx
COPY fixtures/workbench-v2/workspace/qa-exports/out/manuscript-patched.docx ./fixtures/workbench-v2/workspace/qa-exports/out/manuscript-patched.docx
COPY fixtures/workbench-v2/workspace/qa-exports/runs/command-launched.md ./fixtures/workbench-v2/workspace/qa-exports/runs/command-launched.md
COPY fixtures/workbench-v2/workspace/qa-exports/runs/qa-17.md ./fixtures/workbench-v2/workspace/qa-exports/runs/qa-17.md
COPY fixtures/workbench-v2/workspace/qa-exports/runs/qa-18.md ./fixtures/workbench-v2/workspace/qa-exports/runs/qa-18.md
COPY fixtures/workbench-v2/workspace/qa-exports/runs/receipt-cited-earlier-output.md ./fixtures/workbench-v2/workspace/qa-exports/runs/receipt-cited-earlier-output.md
COPY fixtures/workbench-v2/workspace/qa-exports/runs/retest-exit-zero.md ./fixtures/workbench-v2/workspace/qa-exports/runs/retest-exit-zero.md
COPY packages/admin/src/AgentProfiles.tsx ./packages/admin/src/AgentProfiles.tsx
COPY packages/admin/src/AgentRecovery.tsx ./packages/admin/src/AgentRecovery.tsx
COPY packages/admin/src/AgentTrailSessions.tsx ./packages/admin/src/AgentTrailSessions.tsx
COPY packages/admin/src/BrowserComposer.tsx ./packages/admin/src/BrowserComposer.tsx
COPY packages/admin/src/BrowserFeedback.tsx ./packages/admin/src/BrowserFeedback.tsx
COPY packages/admin/src/browserProjectNavigation.ts ./packages/admin/src/browserProjectNavigation.ts
COPY packages/admin/src/BrowserProjectPage.tsx ./packages/admin/src/BrowserProjectPage.tsx
COPY packages/admin/src/BrowserProjects.tsx ./packages/admin/src/BrowserProjects.tsx
COPY packages/admin/src/BrowserSearch.tsx ./packages/admin/src/BrowserSearch.tsx
COPY packages/admin/src/browserProjectTree.ts ./packages/admin/src/browserProjectTree.ts
COPY packages/admin/src/browserRoutes.ts ./packages/admin/src/browserRoutes.ts
COPY packages/admin/src/browserServiceHelp.tsx ./packages/admin/src/browserServiceHelp.tsx
COPY packages/admin/src/BrowserWorkbench.tsx ./packages/admin/src/BrowserWorkbench.tsx
COPY packages/admin/src/bundledHelpView.tsx ./packages/admin/src/bundledHelpView.tsx
COPY packages/admin/src/CaseReview.tsx ./packages/admin/src/CaseReview.tsx
COPY packages/admin/src/CatalogObservation.tsx ./packages/admin/src/CatalogObservation.tsx
COPY packages/admin/src/CatalogProjectSettings.tsx ./packages/admin/src/CatalogProjectSettings.tsx
COPY packages/admin/src/composeEvents.ts ./packages/admin/src/composeEvents.ts
COPY packages/admin/src/composerApi.ts ./packages/admin/src/composerApi.ts
COPY packages/admin/src/EditorialReview.tsx ./packages/admin/src/EditorialReview.tsx
COPY packages/admin/src/graphicalWorkbench.ts ./packages/admin/src/graphicalWorkbench.ts
COPY packages/admin/src/help.css ./packages/admin/src/help.css
COPY packages/admin/src/helpMarkdownView.tsx ./packages/admin/src/helpMarkdownView.tsx
COPY packages/admin/src/helpText.tsx ./packages/admin/src/helpText.tsx
COPY packages/admin/src/impact/BrowserImpact.tsx ./packages/admin/src/impact/BrowserImpact.tsx
COPY packages/admin/src/jobsAndLogs.tsx ./packages/admin/src/jobsAndLogs.tsx
COPY packages/admin/src/localScoring.tsx ./packages/admin/src/localScoring.tsx
COPY packages/admin/src/logs.tsx ./packages/admin/src/logs.tsx
COPY packages/admin/src/management.css ./packages/admin/src/management.css
COPY packages/admin/src/overview.tsx ./packages/admin/src/overview.tsx
COPY packages/admin/src/ProjectDispositions.tsx ./packages/admin/src/ProjectDispositions.tsx
COPY packages/admin/src/ProjectRecords.tsx ./packages/admin/src/ProjectRecords.tsx
COPY packages/admin/src/ProjectRunActivity.tsx ./packages/admin/src/ProjectRunActivity.tsx
COPY packages/admin/src/RecordedActivity.tsx ./packages/admin/src/RecordedActivity.tsx
COPY packages/admin/src/RecordsPage.tsx ./packages/admin/src/RecordsPage.tsx
COPY packages/admin/src/projectScope.ts ./packages/admin/src/projectScope.ts
COPY packages/admin/src/projectSpace.ts ./packages/admin/src/projectSpace.ts
COPY packages/admin/src/recordBrowser.ts ./packages/admin/src/recordBrowser.ts
COPY packages/admin/src/recordReads.ts ./packages/admin/src/recordReads.ts
COPY packages/admin/src/recordSettings.tsx ./packages/admin/src/recordSettings.tsx
COPY packages/admin/src/reviewHost.ts ./packages/admin/src/reviewHost.ts
COPY packages/admin/src/RunEvidenceReview.tsx ./packages/admin/src/RunEvidenceReview.tsx
COPY packages/admin/src/service.tsx ./packages/admin/src/service.tsx
COPY packages/admin/src/serviceHelp.tsx ./packages/admin/src/serviceHelp.tsx
COPY packages/admin/src/settings.tsx ./packages/admin/src/settings.tsx
COPY packages/admin/src/settingsWorkspace.ts ./packages/admin/src/settingsWorkspace.ts
COPY packages/admin/src/TurnActivity.tsx ./packages/admin/src/TurnActivity.tsx
COPY packages/admin/src/verificationPlan.tsx ./packages/admin/src/verificationPlan.tsx
COPY packages/admin/src/WorkbenchEvidenceScreen.tsx ./packages/admin/src/WorkbenchEvidenceScreen.tsx
COPY packages/admin/src/WorkbenchExportControls.tsx ./packages/admin/src/WorkbenchExportControls.tsx
COPY packages/admin/src/WorkbenchGuideOutcome.tsx ./packages/admin/src/WorkbenchGuideOutcome.tsx
COPY packages/admin/src/WorkbenchPresentation.ts ./packages/admin/src/WorkbenchPresentation.ts
COPY packages/admin/src/WorkbenchRecipes.tsx ./packages/admin/src/WorkbenchRecipes.tsx
COPY packages/admin/src/WorkbenchRecordTransfer.tsx ./packages/admin/src/WorkbenchRecordTransfer.tsx
COPY packages/admin/src/workbenchSearch.ts ./packages/admin/src/workbenchSearch.ts
COPY packages/admin/src/workspaceDefaults.tsx ./packages/admin/src/workspaceDefaults.tsx
COPY packages/admin/test/catalogExports.mjs ./packages/admin/test/catalogExports.mjs
COPY packages/admin/test/catalogJourney.mjs ./packages/admin/test/catalogJourney.mjs
COPY packages/admin/test/catalogSetup.mjs ./packages/admin/test/catalogSetup.mjs
COPY packages/admin/test/catalogSourceJourney.mjs ./packages/admin/test/catalogSourceJourney.mjs
COPY packages/admin/test/nativeBookmark.mjs ./packages/admin/test/nativeBookmark.mjs
COPY packages/contracts-gen/workbench_packet.schema.json ./packages/contracts-gen/workbench_packet.schema.json
COPY packages/contracts-gen/workbench_packet.ts ./packages/contracts-gen/workbench_packet.ts
COPY packages/contracts-gen/workbench_reads.schema.json ./packages/contracts-gen/workbench_reads.schema.json
COPY packages/contracts-gen/workbench_reads.ts ./packages/contracts-gen/workbench_reads.ts
COPY packages/ui/src/additionalErrorMessages.ts ./packages/ui/src/additionalErrorMessages.ts
COPY packages/ui/src/appearance.ts ./packages/ui/src/appearance.ts
COPY packages/ui/src/density.css ./packages/ui/src/density.css
COPY packages/ui/src/errorCatalog.ts ./packages/ui/src/errorCatalog.ts
COPY packages/ui/src/indexProgress.ts ./packages/ui/src/indexProgress.ts
COPY packages/ui/src/errorMessages.ts ./packages/ui/src/errorMessages.ts
COPY packages/ui/src/nameResolver.ts ./packages/ui/src/nameResolver.ts
COPY packages/ui/src/nativeHelp.ts ./packages/ui/src/nativeHelp.ts
COPY packages/ui/src/presentation.ts ./packages/ui/src/presentation.ts
COPY packages/ui/src/resultPresenter.ts ./packages/ui/src/resultPresenter.ts
COPY packages/ui/src/searchCounts.ts ./packages/ui/src/searchCounts.ts
COPY packages/ui/src/setupReadiness.ts ./packages/ui/src/setupReadiness.ts
COPY packages/ui/src/workbench/caseReview.ts ./packages/ui/src/workbench/caseReview.ts
COPY packages/ui/src/workbench/caseScreen.ts ./packages/ui/src/workbench/caseScreen.ts
COPY packages/ui/src/workbench/composeDraft.ts ./packages/ui/src/workbench/composeDraft.ts
COPY packages/ui/src/workbench/contextList.ts ./packages/ui/src/workbench/contextList.ts
COPY packages/ui/src/workbench/contextPage.ts ./packages/ui/src/workbench/contextPage.ts
COPY packages/ui/src/workbench/conversation.ts ./packages/ui/src/workbench/conversation.ts
COPY packages/ui/src/workbench/digestText.ts ./packages/ui/src/workbench/digestText.ts
COPY packages/ui/src/workbench/disposition.ts ./packages/ui/src/workbench/disposition.ts
COPY packages/ui/src/workbench/dispositionScreen.ts ./packages/ui/src/workbench/dispositionScreen.ts
COPY packages/ui/src/workbench/editorialReview.ts ./packages/ui/src/workbench/editorialReview.ts
COPY packages/ui/src/workbench/editorialScreen.ts ./packages/ui/src/workbench/editorialScreen.ts
COPY packages/ui/src/workbench/instructions.ts ./packages/ui/src/workbench/instructions.ts
COPY packages/ui/src/workbench/projectTree.ts ./packages/ui/src/workbench/projectTree.ts
COPY packages/ui/src/workbench/impactResult.ts ./packages/ui/src/workbench/impactResult.ts
COPY packages/ui/src/workbench/impactTypes.d.ts ./packages/ui/src/workbench/impactTypes.d.ts
COPY packages/ui/src/workbench/projectTreeTypes.d.ts ./packages/ui/src/workbench/projectTreeTypes.d.ts
COPY packages/ui/src/workbench/recipes.ts ./packages/ui/src/workbench/recipes.ts
COPY packages/ui/src/workbench/reviewHost.ts ./packages/ui/src/workbench/reviewHost.ts
COPY packages/ui/src/workbench/roleReview.ts ./packages/ui/src/workbench/roleReview.ts
COPY packages/ui/src/workbench/roleSurface.ts ./packages/ui/src/workbench/roleSurface.ts
COPY packages/ui/src/workbench/runActivity.ts ./packages/ui/src/workbench/runActivity.ts
COPY packages/ui/src/workbench/runEvidenceScreen.ts ./packages/ui/src/workbench/runEvidenceScreen.ts
COPY packages/ui/src/workbench/runReview.ts ./packages/ui/src/workbench/runReview.ts
COPY packages/ui/src/workbench/search.ts ./packages/ui/src/workbench/search.ts
COPY packages/ui/src/workbench/searchPage.css ./packages/ui/src/workbench/searchPage.css
COPY packages/ui/src/workbench/records.css ./packages/ui/src/workbench/records.css
COPY packages/ui/src/workbench/searchPage.ts ./packages/ui/src/workbench/searchPage.ts
COPY packages/ui/src/workbench/shell.ts ./packages/ui/src/workbench/shell.ts
COPY packages/ui/src/workbench/turnActivity.ts ./packages/ui/src/workbench/turnActivity.ts
COPY packages/ui/src/workbench/turnTranscript.ts ./packages/ui/src/workbench/turnTranscript.ts
COPY packages/ui/test/browserCdp.mjs ./packages/ui/test/browserCdp.mjs
COPY packages/ui/test/browserExecutable.cjs ./packages/ui/test/browserExecutable.cjs
COPY packages/ui/test/browserHarness.mjs ./packages/ui/test/browserHarness.mjs
COPY packages/ui/test/browserProfiles.mjs ./packages/ui/test/browserProfiles.mjs
COPY packages/ui/test/browserWorkerDiagnostics.mjs ./packages/ui/test/browserWorkerDiagnostics.mjs
COPY packages/ui/test/windowsBrowserJob.mjs ./packages/ui/test/windowsBrowserJob.mjs
COPY packages/ui/test/windowsBrowserJob.ps1 ./packages/ui/test/windowsBrowserJob.ps1
COPY packages/vscode/scripts/catalog-export-check.mjs ./packages/vscode/scripts/catalog-export-check.mjs
COPY packages/vscode/scripts/catalog-management-journey.mjs ./packages/vscode/scripts/catalog-management-journey.mjs
COPY packages/vscode/src/agentFacts.ts ./packages/vscode/src/agentFacts.ts
COPY packages/vscode/src/editorWebview/evidenceDesk.ts ./packages/vscode/src/editorWebview/evidenceDesk.ts
COPY packages/vscode/src/errorCatalog.d.ts ./packages/vscode/src/errorCatalog.d.ts
COPY packages/vscode/src/editorWebview/evidencePage.ts ./packages/vscode/src/editorWebview/evidencePage.ts
COPY packages/vscode/src/generated/i3.d.ts ./packages/vscode/src/generated/i3.d.ts
COPY packages/vscode/src/management/pageState.ts ./packages/vscode/src/management/pageState.ts
COPY packages/vscode/src/management/serviceRequestPage.ts ./packages/vscode/src/management/serviceRequestPage.ts
COPY packages/vscode/src/savedSourceObservation.ts ./packages/vscode/src/savedSourceObservation.ts
COPY packages/vscode/src/scoringPresentation.ts ./packages/vscode/src/scoringPresentation.ts
COPY packages/vscode/src/workbench/contracts.ts ./packages/vscode/src/workbench/contracts.ts
COPY packages/vscode/src/workbenchRecordIntents.ts ./packages/vscode/src/workbenchRecordIntents.ts
COPY packages/vscode/src/workbench/reviewIntents.ts ./packages/vscode/src/workbench/reviewIntents.ts
COPY packages/vscode/src/workbench/evidenceReads.ts ./packages/vscode/src/workbench/evidenceReads.ts
COPY packages/vscode/src/workbenchRecipeScope.ts ./packages/vscode/src/workbenchRecipeScope.ts
COPY scripts/arbiter-answer-eval/tool_names.py ./scripts/arbiter-answer-eval/tool_names.py
COPY scripts/dev/workbench-probes/fake_client.py ./scripts/dev/workbench-probes/fake_client.py
RUN python3 scripts/build-admin-assets.py --output /build/artifacts/admin/admin-assets.json

FROM source AS test
ARG AIRK_QUALIFICATION=false
ARG AIRK_TEST_TIME_SCALE=1
RUN rustup show active-toolchain \
    && useradd --create-home --uid 10001 airkbuild \
    && chown -R airkbuild:airkbuild /build /usr/local/cargo /usr/local/rustup
RUN --mount=type=cache,id=airk-cargo-registry,target=/usr/local/cargo/registry,uid=10001,gid=10001,sharing=locked \
    --mount=type=cache,id=airk-cargo-git,target=/usr/local/cargo/git,uid=10001,gid=10001,sharing=locked \
    --mount=type=cache,id=airk-linux-target,target=/build/target,uid=10001,gid=10001,sharing=locked \
    sh scripts/container-build-user.sh sh -ec '\
    cargo fetch --locked \
    && mkdir -p /build/ci-report \
    && case "$AIRK_QUALIFICATION" in \
      true) export AIRK_TEST_GTE_PAYLOAD="$AIRK_BUNDLED_MODEL_DIR/gte-reranker-modernbert-base" \
        && cpu_features=bundled-model,gte-model-tests,local-inference,parser-training,stage-timing,test-i4-fixture,test-support \
        && python3 scripts/ci-metrics.py run --name test-compile -- cargo nextest run --profile ci --workspace --features "$cpu_features" --locked --offline --no-run \
        && python3 scripts/ci-metrics.py run --name test-execution -- cargo nextest run --profile ci --workspace --features "$cpu_features" --locked --offline --ignore-default-filter \
        && python3 scripts/ci-metrics.py run --name doctests -- cargo test --doc --workspace --locked --offline \
        && python3 scripts/ci-metrics.py summary \
        && cp target/nextest/ci/junit.xml artifacts/ci/timings.jsonl /build/ci-report/ ;; \
      false) printf "%s\n" "Container workspace qualification not requested; image smoke runs separately." > /build/ci-report/scope.txt ;; \
      *) exit 1 ;; \
    esac'
USER 10001:10001

FROM test AS build
USER 0:0
RUN --mount=type=cache,id=airk-cargo-registry,target=/usr/local/cargo/registry,uid=10001,gid=10001,sharing=locked \
    --mount=type=cache,id=airk-cargo-git,target=/usr/local/cargo/git,uid=10001,gid=10001,sharing=locked \
    --mount=type=cache,id=airk-linux-target,target=/build/target,uid=10001,gid=10001,sharing=locked \
    sh scripts/container-build-user.sh sh -ec '\
    python3 scripts/ci-metrics.py run --name release-runtime -- python3 scripts/build-service-container.py --destination /build/out \
    && cp artifacts/ci/timings.jsonl /build/ci-report/ \
    && python3 scripts/ci-prune-target.py'
USER 10001:10001

FROM scratch AS report
COPY --from=build /build/ci-report/ /

FROM debian:bookworm-slim AS runtime
RUN groupadd --gid 10001 airk && useradd --uid 10001 --gid airk --home-dir /data --no-create-home airk \
    && mkdir -p /data /workspaces /usr/share/licenses/airk \
    && chown airk:airk /data
COPY --from=build /build/out/runtime /usr/lib/airk
COPY --from=build /build/out/airk-container /usr/local/bin/airk-container
RUN ln -s /usr/lib/airk/airk /usr/local/bin/airk
COPY LICENSE NOTICE THIRD_PARTY_NOTICES.md /usr/share/licenses/airk/
USER 10001:10001
ENV XDG_DATA_HOME=/data/share XDG_STATE_HOME=/data/state XDG_CONFIG_HOME=/data/config XDG_CACHE_HOME=/data/cache
WORKDIR /workspaces
ENTRYPOINT ["airk-container"]
CMD []

# An actual HTTP test client runs inside the loopback namespace. Python belongs
# only to this explicitly selected test image, never the distributed runtime.
FROM runtime AS smoke
USER 0:0
RUN apt-get update && apt-get install -y --no-install-recommends python3 \
    && rm -rf /var/lib/apt/lists/*
USER 10001:10001

FROM runtime AS final
