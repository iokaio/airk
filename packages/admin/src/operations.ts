// SPDX-License-Identifier: Apache-2.0
// The admin operations this shell calls and their request bodies.
//
// Every id below must be a row of fixtures/split/i3/admin_operations.json whose
// `surfaces` include `admin`; build.mjs refuses the build otherwise.
//
// Bodies are the externally tagged ControlMethod JSON of the row's `method`
// (crates/airk-core/src/service.rs, snake_case variants, deny_unknown_fields;
// fixtures/split/i1/control_methods.json). Journal fields (`caller`, `key`) are
// omitted: contracts §4.1 and RequestProgress say the admin handler generates the
// request key and it never reaches the browser. Rows with a `request_key` rule
// (contracts §4.3b, U98) omit exactly the fields at the rule's paths: a
// "generate" row is sent as the bare method and answers a `review` token; a
// "review" row is sent as a ReviewedCall (api.ts `reviewedCall`) naming it.

import type { MissingExclusionsRequest } from '../../contracts-gen/i3';

/** Every operation that the pages call, in the browser and in VS Code. */
export const CALLS = {
  evidenceRead: 'evidence.read',
  evidenceLocations: 'evidence.locations',
  searchExpression: 'airk.search-expression/1',
  health: 'service.health',
  serviceStop: 'service.stop',
  serviceRestart: 'service.restart',
  loginStatus: 'service.login_startup_status',
  loginInstall: 'service.login_startup_install',
  loginUninstall: 'service.login_startup_uninstall',
  indexStatus: 'indexes.status',
  indexProgress: 'indexes.progress',
  indexPause: 'indexes.pause',
  indexWatch: 'indexes.watch',
  indexWatchState: 'indexes.watch_state',
  jobsEnqueue: 'jobs.enqueue',
  jobsGet: 'jobs.get',
  jobsCancel: 'jobs.cancel',
  catalogPage: 'catalog.page',
  catalogPreview: 'catalog.preview',
  catalogApply: 'catalog.apply',
  catalogReceipt: 'catalog.receipt',
  setupDraft: 'catalog.index_setup_draft',
  setupMeasure: 'catalog.index_setup_measure',
  moveDraft: 'catalog.index_move_draft',
  setupApply: 'catalog.index_setup_apply',
  setupReceipt: 'catalog.index_setup_receipt',
  sourceDraft: 'catalog.source_draft',
  policyStatus: 'catalog.policy_status',
  missingExclusions: 'catalog.missing_exclusions',
  policyMeasure: 'catalog.policy_measure',
  recoveryPlan: 'recovery.plan',
  recoveryPlanCreate: 'recovery.plan_create',
  recoveryPlanExecute: 'recovery.plan_execute',
  storageInventory: 'storage.inventory',
  storagePurgePlan: 'storage.purge_plan',
  storagePurge: 'storage.purge',
  filesBrowse: 'files.browse',
  logsRecent: 'logs.recent',
  logsExport: 'logs.export',
  scopeDefaults: 'scope.defaults',
  scopeDefault: 'scope.default',
  usageRead: 'usage.read',
  skillsList: 'skills.list',
  skillsPreview: 'skills.preview',
  skillsApply: 'skills.apply',
  skillsCompare: 'skills.compare',
  agentsStatus: 'agents.status',
  agentsConfig: 'agents.config',
  agentsTest: 'agents.test',
  agentsPreview: 'agents.preview',
  agentsApply: 'agents.apply',
  startup: 'service.startup',
  startupSet: 'service.startup_set',
} as const;
export type Operation = (typeof CALLS)[keyof typeof CALLS];
export type BrowserOperation = Operation;

/** A fresh `prj_` id; the CLI allocates CreateGroup ids on the client too. */
export function newProjectId(): string {
  const bytes = new Uint8Array(16);
  crypto.getRandomValues(bytes);
  return `prj_${[...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('')}`;
}

/** CatalogKind (catalog_management.rs). */
export type CatalogKind = 'projects' | 'indexes' | 'memberships' | 'contexts' | 'sources' | 'availability';

/** CatalogPageRequest budgets: limit ≤ MAX_SELECTION (32), max_bytes ≤ MAX_PAGE_BYTES. */
export const CATALOG_PAGE_LIMIT = 32;
export const CATALOG_PAGE_BYTES = 48 * 1024;

/** CatalogRequest without `caller`/`key` (the catalog.preview/apply rule paths). */
export type CatalogRequestBody = {
  expected_catalog_revision: number;
  operation: Record<string, unknown> & { operation: string };
};

/** IndexSetupSelection without `key` (catalog.index_setup_draft rule `selection.key`). */
export type IndexSetupSelectionBody = {
  expected_catalog_revision: number;
  name: string;
  primary_root: string;
  data_root: string;
  collection: string;
  additional_roots: { alias: string; path: string }[];
  setup_watch: boolean;
  /** Left out when empty. */
  exclusions?: SetupExclusion[];
  /** Left out when AIRK leaves all generated files out, which it does by itself. */
  generated_files?: { on: boolean; kept?: { root: string | null; place: FolderPlace }[] };
};
/** One folder, or every folder `name` in a subfolder of `parent`. An empty `parent` is the source folder. */
export type FolderPlace = { path: string } | { parent: string; name: string };
/** The same with the ID of its source folder. */
export type KeptFolders = { root: string } & FolderPlace;
/** One folder or file that is never indexed. `root` null is the main folder, otherwise the alias of an added one. */
export type SetupExclusion = { root: string | null; kind: 'subtree' | 'exact'; path: string };

/** SourceMutationSelection (tag `operation`). */
export type SourceMutationSelection =
  | { operation: 'add_root'; alias: string; path: string }
  | { operation: 'remove_root'; alias: string }
  | { operation: 'trim_path'; source_root_id: string; kind: 'exact' | 'subtree'; path: string }
  | { operation: 'unblock_path'; rule_id: string }
  /** Takes back what AIRK left out for size and leaves these out instead. The refresh is part of it. */
  | { operation: 'replace_size_exclusions'; removed: string[]; added: { source_root_id: string; kind: 'exact' | 'subtree'; path: string }[] }
  /** Replaces the earlier choice about generated files as a whole. The refresh is part of it. */
  | { operation: 'choose_generated_files'; on: boolean; kept: KeptFolders[] }
  | { operation: 'retire_index' };

/**
 * CatalogPageRequest. `sources` needs exactly `index_id`; `memberships` takes
 * either filter; other kinds take none. A continuation repeats its revision.
 */
function catalogPage(
  kind: CatalogKind,
  filter: { indexId?: string | null; projectId?: string | null },
  after: unknown,
  expectedRevision: number | null,
) {
  return {
    catalog_page: {
      request: {
        kind,
        index_id: filter.indexId ?? null,
        project_id: filter.projectId ?? null,
        after: after ?? null,
        expected_catalog_revision: expectedRevision,
        limit: CATALOG_PAGE_LIMIT,
        max_bytes: CATALOG_PAGE_BYTES,
      },
    },
  };
}

export const body = {
  health: () => 'health',
  indexesPause: (project: string, paused: boolean) => ({ pause: { project, paused } }),
  /** U103: live progress of one registered index (ControlMethod Progress). */
  indexesProgress: (project: string) => ({ progress: { project } }),
  indexesWatch: (project: string, enabled: boolean) => ({ configure_watch: { project, enabled } }),
  indexesWatchState: (project: string) => ({ watch: { project } }),
  catalogPage,
  /** Generate row: the service fills `request.caller`/`request.key`. */
  catalogPreview: (request: CatalogRequestBody) => ({ catalog_preview: { request } }),
  /** Review row method; send inside `reviewedCall` with the preview's or draft's token. */
  catalogApply: (request: unknown, previewDigest: string) => ({
    catalog_apply: { request, preview_digest: previewDigest },
  }),
  catalogReceipt: () => ({ catalog_receipt: {} }),
  indexSetupDraft: (selection: IndexSetupSelectionBody) => ({ catalog_index_setup_draft: { selection } }),
  /** The size of the folder in that draft. Send inside `reviewedCall` with the draft's token. It changes nothing. */
  indexSetupMeasure: (draft: unknown) => ({ catalog_index_setup_measure: { draft } }),
  /** The storage folder of an index. The service answers with a setup draft. */
  indexMoveDraft: (revision: number, index: string, storage: string) => ({
    catalog_index_move_draft: { selection: { expected_catalog_revision: revision, index_id: index, data_root: storage } },
  }),
  /** `draft` exactly as catalog.index_setup_draft returned it (identity removed). */
  indexSetupApply: (draft: unknown) => ({ catalog_index_setup_apply: { draft } }),
  indexSetupReceipt: () => ({ catalog_index_setup_receipt: {} }),
  sourceDraft: (expectedRevision: number, indexId: string, change: SourceMutationSelection) => ({
    catalog_source_mutation_draft: {
      selection: { expected_catalog_revision: expectedRevision, index_id: indexId, change },
    },
  }),
  /** The size of an index with the exclusions of that draft. Send inside `reviewedCall` with the draft's token. It changes nothing. */
  policyMeasure: (request: unknown, previewDigest: string) => ({ catalog_policy_measure: { request, preview_digest: previewDigest } }),
  policyStatus: (indexId: string) => ({ catalog_policy_status: { index_id: indexId } }),
  missingExclusions: (request: MissingExclusionsRequest) => ({ catalog_missing_exclusions: { request } }),
  /** Generate row: the service fills `caller`/`key`. */
  jobsEnqueue: (project: string) => ({ enqueue: { project, kind: 'index' } }),
  /** Generate row: the service fills `caller`/`key`. */
  rebuildPlan: (project: string) => ({ plan_create: { request: { selection: { selected: [project] }, operation: 'rebuild' } } }),
  /** Destructive row: send inside `reviewedCall` with the start of the plan's id. */
  rebuildRun: (id: string, preview: string) => ({ plan_execute: { id, preview, allow_fallback: false } }),
  jobsGet: (id: string) => ({ job: { id } }),
  jobsCancel: (id: string) => ({ cancel: { id } }),
  recoveryPlan: (id: string) => ({ plan: { id } }),
  storageInventory: () => ({ storage_inventory: {} }),
  /** M24: the folders in `path` (the starting list without one). */
  folderBrowse: (path: string | null, showHidden: boolean, after: string | null) => {
    const request: { path?: string; show_hidden?: boolean; after?: string } = {};
    if (path !== null) request.path = path;
    if (showHidden) request.show_hidden = true;
    if (after !== null) request.after = after;
    return { folder_browse: request };
  },
  /** U100: only the cache and closed logs are purgeable. */
  storagePurgePlan: (kind: 'cache' | 'logs') => ({ storage_purge_plan: { kind } }),
  storagePurge: (kind: 'cache' | 'logs', planDigest: string) => ({
    storage_purge: { kind, plan_digest: planDigest },
  }),
  /** U101: Windows login startup. */
  loginStartup: (action: 'status' | 'install' | 'uninstall') => ({ login_startup: { action } }),
  logsRecent: (limit: number) => ({ logs: { limit } }),
  scopeDefaults: () => ({ workspace_scope_defaults: {} }),
  scopeDefault: (request: import('../../contracts-gen/i3').WorkspaceScopeDefaultRequest) => ({ workspace_scope_default: request }),
  serviceStop: () => ({ lifecycle: { action: 'stop' } }),
  serviceRestart: () => ({ lifecycle: { action: 'restart' } }),
};
