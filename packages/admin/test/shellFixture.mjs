// SPDX-License-Identifier: Apache-2.0
// The whole browser app over loopback, under the shipped headers, with replies
// written by hand as the service would send them. No reply is built from the
// code under test. Evidence reads answer with the Payments investigation.
import { createServer } from 'node:http';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { adminBundle } from './adminBundle.mjs';
import { answer as investigation, at as place, ids } from './evidenceFixture.mjs';
import { skillsAnswer } from './skillsFixture.mjs';

const hex = (digits, length) => digits.repeat(length / digits.length);
const HOME = 'C:\\Users\\Public\\airk';
const minutesAgo = minutes => Date.now() - minutes * 60_000;

/** One approved folder. `health` is ready, indexing, first, partial, stale, paused, missing, replaced, damaged, oversized, never or unread. `also` holds further source folders. `generated` is what the status says about generated files, and `choice` what the person chose. */
export function folder(number, name, path, more = {}) {
  const pair = String(number).padStart(2, '0');
  return { id: 'idx_' + hex(pair, 32), root: 'src_' + hex(pair, 32), binding: hex(pair, 64), name, path, storage: `${HOME}\\${name.toLowerCase()}`,
    health: 'ready', files: 128, leftOut: 0, commit: `${pair}ab71e2`, watching: true, sharing: null, denies: [], also: [], removed: null, generated: null, choice: null, ...more };
}
export const group = (number, name, rules, more = {}) => ({ id: 'prj_' + hex(String(number).padStart(2, '0'), 32), name, rules, ...more });
export const rule = (owner, path = '', mode = 'subtree') => ({ id: 'rule_' + hex('9c', 32), at: { index_id: owner.id, source_root_id: owner.root, path }, mode, reviewed_root: hex('9e', 64) });

/** The folders and the group of the Admin studies. */
export function payments() {
  const exporter = folder(11, 'Exporter', 'D:\\work\\exporter', { files: 214, sharing: { revision: 3, enabled: true, exclusions: ['private-notes'] } });
  const specs = folder(22, 'Specs', 'D:\\work\\payments', { files: 46, leftOut: 2 });
  const importer = folder(33, 'Importer', 'D:\\work\\importer', { files: 1204, health: 'indexing' });
  return { folders: [exporter, specs, importer], groups: [group(55, 'Payments', [rule(exporter), rule(specs), rule(importer)])], defaults: [] };
}

const row = (kind, value) => ({ kind, value });
const count = (own, mode) => own.rules.filter(entry => entry.mode === mode).length;
function catalogRows(state, { kind, index_id: index, project_id: project }) {
  switch (kind) {
    case 'indexes': return state.folders.map(item => row('index', { id: item.id, name: item.name, tombstone: item.removed !== null, definition_revision: item.definitionRevision ?? 5, source_revision: 6, policy: item.denies.length ? { epoch: 2, digest: policyDigest } : null, source_import: 'complete',
      backing: { binding: item.binding, root: `\\\\?\\${item.path}`, data_root: item.storage, collection: item.name.toLowerCase() }, ...(item.removed ? { index_data: item.removed } : {}) }));
    case 'projects': return state.groups.map(own => row('project', { id: own.id, name: own.name, definition_revision: own.definitionRevision ?? 9, scope_revision: own.scopeRevision ?? 10, defaults_revision: 9, default_indexes: [],
      group: { rules: own.rules.length, repositories: count(own, 'repository'), exclusions: count(own, 'exclude'), ...(own.review ? { review: own.review } : {}) } }));
    case 'memberships': return state.groups.filter(own => !project || own.id === project).flatMap(own => [...new Set(own.rules.map(entry => entry.at.index_id))].map(id =>
      row('membership', { project_id: own.id, index_id: id, revision: own.scopeRevision ?? 10, rules: own.rules.filter(entry => entry.at.index_id === id) })));
    case 'availability': return state.folders.filter(item => item.sharing).map(item => row('availability', { index_id: item.id, revision: item.sharing.revision, enabled: item.sharing.enabled,
      roots: [], exclusions: item.sharing.exclusions.map(path => ({ id: 'rule_' + hex('8b', 32), at: { index_id: item.id, source_root_id: item.root, path }, witness: null })), ...(item.sharing.review ? { review: item.sharing.review } : {}) }));
    case 'sources': return state.folders.filter(item => item.id === index).flatMap(item => [{ id: item.root, path: item.path }, ...item.also].map(({ id, path, alias }) =>
      row('source', { id, index_id: item.id, canonical_path: `\\\\?\\${path}`, owner: alias === undefined, enabled: true, aliases: alias === undefined ? [] : [alias] })));
    default: return [];
  }
}

/** The Payments group over the folders that hold the evidence of the fixture. */
export function evidenceFolders() {
  const folders = payments().folders.map((item, index) => { const key = ['exporter', 'specs', 'importer'][index]; return { ...item, id: ids[key], root: place(key, '').source_root_id }; });
  return { folders, groups: [group(55, 'Payments', folders.map(item => rule(item)))], defaults: [] };
}

const policyDigest = hex('68', 64);
const FRESH = {
  ready: { state: 'current' }, indexing: { state: 'refreshing' }, first: { state: 'refreshing' }, partial: { state: 'changes_detected' },
  stale: { state: 'unknown', reason: 'watch_gap' }, paused: { state: 'unknown', reason: 'paused' }, missing: { state: 'unknown', reason: 'reconciliation_failed', failure: 'source_unavailable' }, replaced: { state: 'unknown', reason: 'reconciliation_failed', failure: 'source_changed' },
  damaged: { state: 'unknown', failure: 'index_damaged' }, oversized: { state: 'unknown', reason: 'reconciliation_failed', failure: 'source_limit_exceeded' }, never: { state: 'unknown', reason: 'never_indexed' }, unread: { state: 'unknown', reason: 'evidence_unavailable' },
};
/** An exclusion that AIRK made because the folder is over the limit of 4 GB. */
let made = 0;
export const auto = (owner, path, source_bytes, files, more = {}) => ({ rule_id: `deny_${String(++made).padStart(32, '0')}`, source_root_id: owner.root, kind: 'subtree', path, reason: 'size', created_epoch: 2,
  size: { limit: 'source_bytes', allowed: 4_294_967_296, measured: 9_663_676_416, source_bytes, files }, ...more });
/** The status names the 16 largest of them. */
function leftOut(item) {
  const rules = item.denies.filter(rule => rule.reason === 'size').sort((a, b) => b.size.source_bytes - a.size.source_bytes), alias = rule => item.also.find(root => root.id === rule.source_root_id)?.alias;
  return rules.length === 0 ? {} : { left_out_for_size: { total: rules.length, truncated: rules.length > 16, folders: rules.slice(0, 16).map(rule => ({ path: `${alias(rule) ? `@${alias(rule)}/` : ''}${rule.path}`, ...rule.size })) } };
}
/** A folder with generated files, as the status names it. */
export const written = (owner, place, folders, files, source_bytes, more = {}) => ({ root: owner.root, place, folders, reason: 'generated_files', files, source_bytes, ...more });
export const generated = (state, places, more = {}) => {
  const sum = key => places.reduce((all, own) => all + own[key], 0);
  return { rule: 1, state, ...(places.length ? { [state === 'on' ? 'left_out' : 'suggested']: { files: sum('files'), source_bytes: sum('source_bytes'), total_folders: sum('folders'), places } } : {}), ...more };
};
/** Whether a kept place holds this folder, or lies in it. */
const meets = (kept, path) => {
  const inside = (inner, outer) => outer === '' || `${inner}/`.startsWith(`${outer}/`);
  if (kept.path !== undefined) return inside(path, kept.path) || inside(kept.path, path);
  if (!inside(path, kept.parent)) return inside(kept.parent, path);
  const below = path.slice(kept.parent ? kept.parent.length + 1 : 0).split('/').filter(Boolean);
  return below.length < 2 || below[1] === kept.name;
};
const without = (own, change) => own.denies.filter(rule => rule.reason !== 'size' || !change.kept.some(kept => kept.root === rule.source_root_id && meets(kept, rule.path)));
const at = item => `airk-r1:${hex('0e', 32)}:7:${item.commit.padEnd(64, '0')}`;
function status(item) {
  const published = !['first', 'never', 'damaged', 'unread'].includes(item.health);
  return { schema: 'airk.status/2', freshness: { checked_unix_ms: minutesAgo(1), ...FRESH[item.health] },
    ...(published ? { index_state: 'available', files: item.files, publication: { token: at(item) }, ...(item.leftOut ? { omissions: { files: item.leftOut } } : {}), ...leftOut(item), ...(item.generated ? { generated_files: item.generated } : {}) }
      : { index_state: 'unavailable', index_error: { code: { damaged: 'index_damaged', unread: 'index_status_unavailable' }[item.health] ?? 'index_not_published' } }) };
}
const job = (item, state) => ({ id: item.binding, project: item.binding, kind: 'index', state, fencing_generation: 3, attempts: 1, outcome: null });
function progress(item) {
  const working = item.health === 'indexing' || item.health === 'first';
  return { status: 'progress', schema: 'airk.service.progress/2', project: item.binding, project_paused: item.health === 'paused',
    observation: working ? { observed_unix_ms: Date.now(), job: job(item, 'running'), progress: { phase: 'extracting', paused: false, stalled: false, captured_files: item.files, extracted_files: Math.floor(item.files * 0.3), total_files: item.files, publication: null } } : null };
}

/** The effect of a reviewed change on the state, as the next page read shows it. */
function applyChange(state, change) {
  const own = id => state.folders.find(item => item.id === id), set = state.groups.find(item => item.id === change.id);
  switch (change.operation) {
    case 'set_agent_availability': own(change.id).sharing = { revision: (change.expected_revision ?? 0) + 1, enabled: change.enabled, exclusions: change.exclusions.map(entry => entry.path) }; break;
    case 'rename_index': own(change.id).name = change.name; break;
    case 'purge_index': own(change.id).removed = 'purging'; break;
    case 'begin_index_source_change': if (change.change === 'retire_index') own(change.id).removed = 'retained'; break;
    case 'create_group': state.groups.push({ id: change.id, name: change.name, rules: change.rules.map(entry => ({ ...entry, id: 'rule_' + hex('9d', 32), reviewed_root: hex('9e', 64) })) }); break;
    case 'set_group_rules': set.rules = change.rules.map(entry => ({ ...entry, id: 'rule_' + hex('9d', 32), reviewed_root: hex('9e', 64) })); break;
    case 'rename_project': set.name = change.name; break;
    case 'delete_project': state.groups = state.groups.filter(item => item !== set); break;
  }
  state.revision++;
}
function preview(state, change) {
  const own = state.folders.find(item => item.id === change.id);
  return { request_digest: hex('0c', 64), catalog_revision: state.revision, next_revision: state.revision + 1, operation: change, before: [], after: [], authority_fence_required: false, file_data_changes: change.operation === 'purge_index',
    ...(change.operation === 'purge_index' ? { retained_index: [{ data_root: own.storage, collection: own.name.toLowerCase(), files: 312, bytes: 224_395_264, complete: true }, ...(own.left ?? [])] } : {}),
    ...(change.operation === 'set_agent_availability' ? { availability_impact: { visible_before: own.sharing?.enabled === true, visible_after: change.enabled,
      denied: change.exclusions.map(entry => ({ at: entry, cause: 'excluded', folder: own.id })), folders: [], defaults: [], effect: hex('0e', 64) } } : {}) };
}
const review = hex('0c', 32), applied = state => ({ status: 'catalog_applied', receipt: { schema: 1, operation_id: hex('0f', 32), caller: hex('0b', 32), key: { namespace: hex('07', 32), epoch: 3, nonce: hex('0a', 32) }, request_digest: hex('0c', 64), catalog_revision: state.revision, authority_fence_required: false } });

const LISTING = { schema: 1, breadcrumb: [], truncated: false, marks_complete: true, entries: [
  { name: 'Local disk (D:)', path: 'D:\\', kind: 'folder' }, { name: 'AIRK data', path: HOME, kind: 'folder', airk_location: 'data' },
] };
const inside = path => ({ schema: 1, path, breadcrumb: [], truncated: false, marks_complete: true,
  entries: ['checks', 'docs', 'private-notes', 'src'].map(name => ({ name, path: `${path.replace(/\\$/, '')}\\${name}`, kind: 'folder' })) });

/** What a healthy service answers. */
export function answer(operation, body, state) {
  const known = binding => state.folders.find(item => item.binding === binding);
  switch (operation) {
    case 'service.health': return { status: 'health', observation: { instance: state.instance, version: '1.10.0', uptime_ms: 7_500_000 } };
    case 'catalog.page': {
      const request = body.catalog_page.request;
      const group = request.kind === 'memberships' && state.groups.find(item => item.id === request.project_id);
      const missing = !request.after && group ? group.missingExclusions : undefined;
      return { status: 'catalog_page', page: { namespace: hex('07', 32), revision: state.revision,
        items: catalogRows(state, request), continuation: null,
        ...(missing ? { missing_exclusions: missing } : {}) }, capabilities: {} };
    }
    case 'catalog.missing_exclusions': {
      const { request } = body.catalog_missing_exclusions;
      const own = state.folders.find(item => item.id === request.index_id);
      return { status: 'catalog_missing_exclusions', policy_digest: policyDigest,
        ...(own?.missingExclusions ? { missing_exclusions: own.missingExclusions } : {}), ...(own?.renamed ? { renamed: own.renamed } : {}) };
    }
    case 'catalog.preview': { const change = body.catalog_preview.request.operation; return { status: 'catalog_preview', preview_digest: hex('0d', 64), preview: preview(state, change) }; }
    case 'catalog.source_draft': {
      const { index_id: id, change } = body.catalog_source_mutation_draft.selection, request = { expected_catalog_revision: state.revision, operation: { operation: 'begin_index_source_change', id, change: change.operation, ...change, ...{ operation: 'begin_index_source_change' } } };
      // The real request holds the whole new policy.
      if (change.operation === 'choose_generated_files') request.operation.configuration = { configuration: { operation: 'apply_source_policy', policy: { denies: without(state.folders.find(item => item.id === id), change) } } };
      // A replacement comes back with the paths as the folder on the disk spells them.
      const reviewed = change.operation === 'replace_size_exclusions' ? { operation: 'change_index_policy', id, change: { ...change, added: change.added.map((selector, at) => ({ rule_id: `deny_${String(at).padStart(32, '0')}`, selector: { ...selector, path: state.spelled?.[selector.path] ?? selector.path } })) } } : request.operation;
      return { status: 'catalog_source_mutation_draft', draft: { request, preview_digest: hex('0d', 64), preview: preview(state, reviewed) }, ...(state.tracking ? { folder_tracking: state.tracking } : {}),
        ...(state.untracked ? { untracked_folders: state.untracked } : {}) };
    }
    case 'catalog.apply': {
      const change = body.method.catalog_apply.request.operation, own = state.folders.find(item => item.id === change.id);
      const exclude = ({ source_root_id, kind, path }) => {
        // An exclusion takes the place of what AIRK left out below it.
        own.denies = own.denies.filter(entry => !(entry.reason === 'size' && kind === 'subtree' && entry.source_root_id === source_root_id && `${entry.path}/`.startsWith(`${path}/`)));
        own.denies.push({ rule_id: 'rule_' + hex(String(own.denies.length + 41), 32), source_root_id, kind, path, reason: 'trim' });
      };
      if (change.change === 'trim_path') exclude(change);
      if (change.change === 'replace_size_exclusions') { own.denies = own.denies.filter(entry => !change.removed.includes(entry.rule_id)); change.added.forEach(exclude); }
      if (change.change === 'unblock_path') own.denies = own.denies.filter(entry => entry.rule_id !== change.rule_id);
      // The next complete check brings the numbers.
      if (change.change === 'choose_generated_files') { own.denies = without(own, change); own.choice = { rule: 1, on: change.on, kept: change.kept }; own.generated = { rule: 1, state: change.on ? 'on' : 'off', kept: change.kept.map(({ root, ...place }) => ({ root, place })), pending: true }; }
      applyChange(state, change);
      return applied(state);
    }
    case 'catalog.policy_status': {
      const own = state.folders.find(item => item.id === body.catalog_policy_status.index_id);
      const roots = [{ id: own.root, owner: true, aliases: [] }, ...own.also.map(root => ({ id: root.id, owner: false, aliases: [root.alias] }))];
      return { status: 'catalog_policy_status', snapshot: { policy: { roots, denies: own.denies, ...(own.choice ? { generated_files: own.choice } : {}) } }, job: null };
    }
    case 'catalog.policy_measure': return { status: 'catalog_policy_measured', request_digest: hex('0c', 64), size_check: { state: 'fits', limits: { source_bytes: 4_294_967_296, files: 100_000 }, measured: { source_bytes: 2_147_483_648, files: 40_000 } } };
    case 'catalog.index_setup_draft': {
      const { selection } = body.catalog_index_setup_draft;
      // The service names the source folder of each exclusion by its path.
      const exclusions = selection.exclusions?.map(({ kind, path }) => ({ source: selection.primary_root, kind, path }));
      return { status: 'catalog_index_setup_draft', likely_omitted: [], ...(state.untracked ? { untracked_folders: state.untracked } : {}), draft: { preview_digest: hex('0d', 64), request: { name: selection.name, registration: { root: selection.primary_root, data_root: selection.data_root, collection: selection.collection }, setup_watch: selection.setup_watch, ...(exclusions ? { exclusions } : {}),
        ...(selection.generated_files ? { generated_files: { rule: 1, on: selection.generated_files.on, ...(selection.generated_files.kept ? { kept: selection.generated_files.kept.map(({ place }) => ({ source: selection.primary_root, place })) } : {}) } } : {}) } } };
    }
    case 'catalog.index_setup_measure': return { generated_files: { rule: 1, state: body.method.catalog_index_setup_measure.draft.request.generated_files?.on === false ? 'off' : 'on' }, status: 'catalog_index_setup_measured', request_digest: hex('0c', 64), size_check: { state: 'fits', limits: { source_bytes: 4_294_967_296, files: 100_000 }, measured: { source_bytes: 3_145_728, files: 214 } } };
    case 'catalog.index_move_draft': {
      const { index_id: id, data_root } = body.catalog_index_move_draft.selection, own = state.folders.find(item => item.id === id);
      return { status: 'catalog_index_setup_draft', draft: { preview_digest: hex('0d', 64), request: { name: own.name, registration: { root: `\\\\?\\${own.path}`, data_root, collection: own.name.toLowerCase() }, setup_watch: own.watching,
        ...(own.denies.length ? { exclusions: own.denies.map(entry => ({ root: null, kind: entry.kind, path: entry.path })) } : {}), moves: { index_id: id, from: own.binding, definition_revision: 5, source_revision: 6 } } } };
    }
    case 'catalog.index_setup_apply': {
      const { request } = body.method.catalog_index_setup_apply.draft;
      if (request.moves) {
        Object.assign(state.folders.find(item => item.id === request.moves.index_id), { storage: request.registration.data_root, binding: hex('5e', 64), health: 'first' }); state.revision++;
        return { status: 'catalog_index_setup_applied', index_id: request.moves.index_id, receipt: { stage: 'ready', index_id: request.moves.index_id } };
      }
      const added = folder(44 + state.folders.length, request.name, request.registration.root, { storage: request.registration.data_root, health: 'first', watching: request.setup_watch });
      state.folders.push(added); state.revision++;
      return { status: 'catalog_index_setup_applied', index_id: added.id, receipt: { stage: 'ready', index_id: added.id } };
    }
    case 'indexes.status': return { status: 'index_status', result: { isError: false, structuredContent: status(state.folders.find(item => item.id === body.index_id)) } };
    case 'indexes.progress': return progress(known(body.progress.project)) ;
    case 'indexes.watch_state': return { status: 'watch', observation: { enabled: known(body.watch.project).watching, backend: 'native', failure: null } };
    case 'indexes.watch': known(body.configure_watch.project).watching = body.configure_watch.enabled; return { status: 'watch', observation: null };
    case 'indexes.pause': known(body.pause.project).health = body.pause.paused ? 'paused' : 'ready'; return { status: 'paused' };
    case 'jobs.enqueue': known(body.enqueue.project).health = 'indexing'; return { status: 'job', job: job(known(body.enqueue.project), 'running') };
    case 'jobs.cancel': known(body.cancel.id).health = 'partial'; return { status: 'job', job: { ...job(known(body.cancel.id), 'canceled'), outcome: { state: 'canceled' } } };
    case 'recovery.plan_create': return { status: 'plan', plan: { id: body.plan_create.request.selection.selected[0], phase: 'ready', preview_digest: hex('0d', 64) } };
    case 'recovery.plan_execute': known(body.method.plan_execute.id).health = 'indexing'; return { status: 'plan', plan: { id: body.method.plan_execute.id, phase: 'running', preview_digest: hex('0d', 64) } };
    case 'service.stop': case 'service.restart': return { status: 'lifecycle' };
    case 'service.login_startup_status': return { status: 'login_startup', login: { supported: true, registered: state.signIn } };
    case 'service.login_startup_install': case 'service.login_startup_uninstall': state.signIn = operation.endsWith('_install'); return { status: 'login_startup', login: { supported: true, registered: state.signIn } };
    case 'logs.recent': case 'logs.export': return { status: 'logs', page: { records: [{ observed_unix_ms: minutesAgo(3), kind: 'job_completed', project: state.folders[0]?.binding, count: 1 }, { observed_unix_ms: minutesAgo(125), kind: 'service_started', count: 1 }] } };
    case 'storage.inventory': return { status: 'storage_inventory', inventory: { locations: [
      { kind: 'program', path: 'C:\\Program Files\\AIRK', bytes: 412_876_800, files: 38, complete: true }, { kind: 'data', path: HOME, bytes: 1_932_735_283, files: 2210, complete: true }, { kind: 'cache', path: `${HOME}\\cache`, bytes: 41_943_040, files: 12, complete: true }, { kind: 'logs', path: `${HOME}\\logs`, bytes: 1_258_291, files: 9, complete: true }] } };
    case 'storage.purge_plan': return { status: 'storage_purge_plan', plan_digest: hex('0d', 64), plan: { files: [{ relative: 'old.log', bytes: 1_048_576 }] } };
    case 'storage.purge': return { status: 'storage_purged' };
    case 'files.browse': { const { path } = body.folder_browse; return { status: 'folder_listing', listing: path === undefined ? LISTING : inside(path) }; }
    case 'scope.defaults': return { status: 'workspace_scope_defaults', entries: state.defaults };
    case 'scope.default': {
      const { folders, index_ids, index_set_ids } = body.workspace_scope_default;
      state.defaults = state.defaults.filter(entry => !folders.includes(entry.folder));
      if (index_ids.length || index_set_ids.length) state.defaults.push(...folders.map(entry => ({ folder: entry, index_ids, index_set_ids, applied_unix_ms: Date.now() })));
      return { status: 'workspace_scope_defaults', entries: state.defaults };
    }
    case 'evidence.read': case 'evidence.locations': return investigation(operation, body, state);
    default: return skillsAnswer(operation, body, state);
  }
}
/** The words that the service wants typed, or taken from its own reply, before it deletes or removes something. */
function confirmation(operation, body, state) {
  const change = operation === 'catalog.apply' ? body.method.catalog_apply.request.operation : null, named = [...state.folders, ...state.groups].find(item => item.id === change?.id);
  if (['delete_project', 'purge_index', 'begin_index_source_change'].includes(change?.operation)) return named.name;
  if (operation === 'recovery.plan_execute') return body.method.plan_execute.id.slice(0, 12);
  return operation === 'storage.purge' ? answer('storage.inventory').inventory.locations.find(item => item.kind === body.method.storage_purge.kind).path : null;
}
const REVIEWED = new Set(['catalog.preview', 'catalog.source_draft', 'catalog.index_setup_draft', 'catalog.index_move_draft']);

let assets;
/** Bundles the app with another Help manifest for every later fixture. */
export const installManual = manual => { assets = adminBundle(manual); };
/**
 * Serves the app. `exchange(operation, body, state)` can answer a call itself: a result, `{error, httpStatus}`,
 * `{drop:true}` for a reply that breaks off, or a promise of one of them. Undefined keeps the usual answer. `stopped` answers nothing.
 */
export async function shellFixture({ state = payments(), exchange, stopped = false, opening = null, bundle } = {}) {
  const files = bundle ?? await (assets ??= adminBundle()), { kinds } = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/headers.json', import.meta.url), 'utf8'));
  Object.assign(state, { revision: 41, instance: hex('1c', 32), signIn: false, stopped, ...state });
  const requests = [], page = Object.fromEntries(kinds.shell);
  const server = createServer(async (request, reply) => {
    const { pathname } = new URL(request.url, 'http://127.0.0.1');
    if (request.method === 'GET') {
      const asset = files[pathname.replace('/admin/assets/', '')];
      if (pathname.startsWith('/admin/assets/') && asset) return reply.writeHead(200, { 'Content-Type': asset.type }).end(asset.bytes);
      return pathname.startsWith('/admin') ? reply.writeHead(200, page).end(files['index.html'].bytes) : reply.writeHead(404).end();
    }
    if (state.stopped) return void reply.destroy();
    const chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const send = (code, value) => reply.writeHead(code, { 'Content-Type': 'application/json' }).end(JSON.stringify({ schema: 'airk-admin/1', ...value }));
    // `state.signOuts` names what the next sign-outs meet, in order. The usual one is saved and answered.
    if (pathname === '/admin/api/v1/session/logout') {
      requests.push({ operation: 'session.logout', body: null });
      // The test holds the sign-out before it takes effect.
      await state.signOutGate;
      const how = state.signOuts?.shift() ?? 'saved', lost = () => { reply.writeHead(200, { 'Content-Type': 'application/json' }); reply.write('{', () => reply.destroy()); };
      if (how === 'not received') return void lost();
      if (state.signedOut && !state.unsaved) return send(401, { ok: false, error: { code: 'admin_session_required', class: 'refused', retryable: false } });
      state.signedOut = true; state.unsaved = how.startsWith('unsaved');
      if (how.endsWith('answer lost')) return void lost();
      return state.unsaved ? send(200, { ok: true, operation: 'session.logout', result: { saved: false } }) : reply.writeHead(204).end();
    }
    const text = Buffer.concat(chunks).toString(), body = text === '' ? null : JSON.parse(text);
    const operation = pathname === '/admin/api/v1/session/opening' ? 'session.opening' : pathname.replace('/admin/api/v1/call/', '');
    requests.push({ operation, body });
    if (state.signedOut) return send(401, { ok: false, error: { code: 'admin_session_required', class: 'refused', retryable: false } });
    if (operation === 'session.opening') return send(200, { ok: true, operation, result: { opening } });
    const wanted = confirmation(operation, body, state);
    if (wanted !== null && body.confirm_text !== wanted) return send(409, { ok: false, error: { code: 'admin_confirmation_mismatch', class: 'refused', retryable: false } });
    const own = await exchange?.(operation, body, state), result = own ?? answer(operation, body, state);
    if (reply.destroyed) return undefined;
    if (result === undefined) return send(404, { ok: false, error: { code: 'admin_operation_unknown', class: 'refused', retryable: false } });
    // The browser itself sends a request again when a kept connection closes without any answer. An answer that breaks off is lost for good.
    if (result.drop) { reply.writeHead(200, { 'Content-Type': 'application/json' }); return void reply.write('{', () => reply.destroy()); }
    if (result.error) return send(result.httpStatus ?? 409, { ok: false, error: result.error });
    return send(200, { ok: true, operation, result, ...(REVIEWED.has(operation) ? { review } : {}) });
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = `http://127.0.0.1:${server.address().port}`;
  return { origin, state, requests, server, sent: operation => requests.filter(call => call.operation === operation).map(call => call.body),
    async close() { server.close(); server.closeAllConnections(); } };
}
