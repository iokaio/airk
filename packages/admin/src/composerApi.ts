// SPDX-License-Identifier: Apache-2.0
import type {
  BrowserConfirmTurn, BrowserPermissionDecision, BrowserPrepareTurn, BrowserPreview, BrowserTurnAddress, BrowserTurnConfirmation, EditMode,
  AgentCli, PermissionLevel, PermissionChange, PermissionQuery, PermissionReview, PermissionUpdate,
  EvidenceDraft, TurnDraft, VisibleSkill, WindowScopeSelection, WorkbenchOwnerEvent, WorkbenchStopStatus, WorkbenchTurnPhase,
  WorkbenchTurnSnapshot,
} from '../../contracts-gen/i3';
import { absoluteRoot, array, fields, rootKey, string } from '../../ui/src/workbench/search';
import { nativeContextSelection } from '../../vscode/src/scoringPresentation';
import { browserResult } from './projectSpace';
import type { CallResult } from './api';
import { ownerEvent, snapshotOf } from './composeEvents';
import { textBytes } from '../../ui/src/workbench/composeDraft';

export type ComposerOperation = 'workbench.capabilities' | 'workbench.scope' | 'workbench.prepare_turn'
  | 'workbench.admission.claim' | 'workbench.turn.read' | 'workbench.turn.stop' | 'workbench.permission.decide'
  | 'workbench.permission.review' | 'workbench.permission.update';
type Request = Record<string, never> | WindowScopeSelection | BrowserPrepareTurn | BrowserConfirmTurn | BrowserTurnAddress | BrowserPermissionDecision | PermissionQuery | PermissionUpdate;
export type ComposerCall = (project: string, operation: ComposerOperation, request: Request) => Promise<CallResult>;
export type ComposerClient = {
  id: string; version: string; destination: string; executable: string | null; modes: EditMode[];
  writeRootEnforced: boolean; statusLabel: string; vendorVersion?: string; permission?: PermissionReview;
};
export type TurnObservation = { turn: WorkbenchTurnSnapshot; events: WorkbenchOwnerEvent[]; gap: boolean };
const modes = ['ask_before_editing', 'read_only', 'automatic', 'full_access'] as const;
const phases: readonly WorkbenchTurnPhase[] = ['admitted', 'acknowledged', 'streaming', 'waiting_for_approval', 'terminal', 'uncertain'];
const stops: readonly WorkbenchStopStatus[] = ['not_started', 'running', 'stopping', 'stopped', 'stop_unconfirmed'];
const reasons = ['stale_preview', 'invalid_draft', 'oversized_pins', 'request_too_large'];
const id = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{32}$/.test(value) && /[1-9a-f]/.test(value);
const digest = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
const count = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
const label = (value: unknown) => typeof value === 'string' && value.length <= 4096 && !/[\u0000-\u001f\u007f]/.test(value) ? value : '';
const matches = (actual: unknown, expected: string[]) => Array.isArray(actual) && actual.length === expected.length
  && actual.every((entry, index) => entry === expected[index]);
const invalid = () => Error('The service returned a different or invalid composer observation.');

function permissionReview(value: unknown, agent: string): PermissionReview {
  const row = fields(value), policy = fields(row.policy), request = fields(row.requested);
  const level = (v: unknown) => v === 'full_access' || v === 'automatic' || v === 'ask_before_editing';
  if (policy.agent !== agent || !label(policy.settings_revision) || typeof policy.full_access_acknowledged !== 'boolean'
      || (policy.saved_level != null && !level(policy.saved_level)) || !level(request.level)
      || !['factory', 'saved', 'draft'].includes(string(request.source)) || (row.effective != null && !level(row.effective))
      || typeof row.acknowledgement_required !== 'boolean' || !label(row.warning)) throw invalid();
  return value as PermissionReview;
}

function capability(value: unknown): ComposerClient | undefined {
  const row = fields(value);
  const id = label(row.adapter_id), version = label(row.adapter_version), destination = label(row.destination);
  const allowed = row.available === true ? modes.filter(mode => array(row.edit_modes).includes(mode)) : [];
  if (typeof row.available !== 'boolean' || !id || !version || !destination || (row.available && !allowed.length)) return undefined;
  return { id, version, destination, executable: label(row.executable) || null, modes: allowed,
    writeRootEnforced: row.write_root_enforced === true, statusLabel: label(row.status_label),
    vendorVersion: label(row.vendor_version) || undefined, permission: row.permission == null ? undefined : permissionReview(row.permission, id) };
}

async function preview(value: unknown, input: BrowserPrepareTurn, client: ComposerClient, owner: string): Promise<BrowserPreview> {
  const response = fields(value), binding = fields(response.binding), outcome = fields(response.outcome);
  const folder = absoluteRoot(binding.working_directory);
  const intended = absoluteRoot(binding.intended_write_folder);
  if (response.owner_generation !== owner || binding.adapter_id !== client.id || binding.adapter_version !== client.version
      || binding.destination !== client.destination || binding.turn_kind !== input.turn_kind || binding.effective_edit_mode !== input.edit_mode
      || (input.edit_mode !== 'read_only' && input.permission_revision && binding.permission_revision !== input.permission_revision)
      || !folder || rootKey(folder) !== rootKey(input.working_directory)
      || (binding.intended_write_folder !== null && (!intended || rootKey(intended) !== rootKey(folder)))) throw invalid();
  const evidenceIds = new Set(input.draft.evidence.map(item => item.id));
  nativeContextSelection(response.screen_context_scoring, evidenceIds);
  const validIds = (value: unknown) => Array.isArray(value) && new Set(value).size === value.length &&
    value.every(item => typeof item === 'string' && evidenceIds.has(item));
  const validOmissions = (value: unknown) => Array.isArray(value) && value.every(item => {
    const omission = fields(item);
    return typeof omission.item_id === 'string' && evidenceIds.has(omission.item_id)
      && ((omission.reason === 'user_removed' || omission.reason === 'budget') && omission.secret_rule === null
        || omission.reason === 'secret_redaction' && typeof omission.secret_rule === 'string');
  });
  if (outcome.status === 'ready') {
    const receipt = fields(outcome.receipt);
    if (typeof outcome.attachment_utf8 !== 'string') throw invalid();
    const bytes = new TextEncoder().encode(outcome.attachment_utf8);
    if (!id(response.click_id) || !id(receipt.packet_id) || !digest(receipt.packet_sha256)
        || receipt.draft_revision !== input.viewed_revision || receipt.destination !== client.destination
        || receipt.context_enabled !== input.draft.context_enabled || !count(receipt.attachment_bytes)
        || bytes.length !== receipt.attachment_bytes || (!input.draft.context_enabled && bytes.length !== 0)
        || !count(receipt.attachment_budget_bytes) || receipt.attachment_bytes > receipt.attachment_budget_bytes
        || !validIds(receipt.included_item_ids) || !validOmissions(receipt.omissions)) throw invalid();
    const warnings = response.evidence_warnings;
    if (warnings !== undefined) {
      if (!Array.isArray(warnings)) throw invalid();
      const included = new Set(array(receipt.included_item_ids));
      for (const warning of warnings) {
        const {item_id, status} = fields(warning);
        if (!included.delete(item_id) || (status !== 'changed' && status !== 'could_not_verify')) throw invalid();
      }
    }
    const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
    if (Array.from(hash, byte => byte.toString(16).padStart(2, '0')).join('') !== receipt.packet_sha256) throw invalid();
  } else if (response.evidence_warnings !== undefined || Object.hasOwn(outcome, 'attachment_utf8') || outcome.status !== 'blocked' || response.click_id !== null || !reasons.includes(string(outcome.reason))
      || !validIds(outcome.pin_ids) || !validOmissions(outcome.omissions)
      || !(outcome.required_bytes === null || count(outcome.required_bytes))
      || !(outcome.attachment_budget_bytes === null || count(outcome.attachment_budget_bytes))) throw invalid();
  return value as BrowserPreview;
}

function turnObservation(value: unknown, address: BrowserTurnAddress): TurnObservation {
  const row = fields(value), turn = snapshotOf(row.turn, address);
  if ((row.status !== 'turn' && row.status !== 'turn_read') || !turn) throw invalid();
  const events = array(row.events).map(event => ownerEvent(event, address, turn.receipt.owner_id));
  if (events.some(event => event === undefined)) throw invalid();
  return { turn, events: events.filter(event => event !== undefined), gap: row.gap === true };
}

/** What one request of the browser can hold, as the service admits it. */
export const MAX_REQUEST_BYTES = 64 * 1024;
/** A turn whose preview cannot be asked for in one request. The size is missing when only the service measured it. */
export class RequestTooLarge extends Error {
  constructor(readonly required?: number) { super('This turn is too large to prepare in one request.'); }
}

// The helper has room for three requests of a project and refuses a fourth. Several parts of the page read
// the same turn at once, so their reads wait for one another and leave room for what the person does.
// A read that is no longer wanted when its turn comes does not go out. Its `check` says so by throwing.
const turnReads = new WeakMap<ComposerCall, Map<string, Promise<unknown>>>();

/** The catalog revision and the read scope that each preview was prepared in. A turn that was sent from it names the same scope. */
const previewScopes = new WeakMap<BrowserPreview, { revision: number; readScope: string }>();
export const previewScope = (preview: BrowserPreview) => previewScopes.get(preview);

export function composerApi(project: string, invoke: ComposerCall) {
  const operation = async (op: ComposerOperation, request: Request) => browserResult(await invoke(project, op, request));
  function readTurn(address: BrowserTurnAddress, check: () => void): Promise<unknown> {
    const projects = turnReads.get(invoke) ?? new Map<string, Promise<unknown>>();
    turnReads.set(invoke, projects);
    const read = (projects.get(project) ?? Promise.resolve()).then(() => {
      check();
      return operation('workbench.turn.read', address);
    });
    projects.set(project, read.catch(() => undefined));
    return read;
  }
  async function scopeIdentity(selection: WindowScopeSelection): Promise<string> {
    const scope = fields(await operation('workbench.scope', selection));
    const observed = fields(scope.selection);
    if (!digest(scope.identity) || observed.owner !== 'admin' || !digest(observed.scope_identity)
        || !matches(scope.project_ids, selection.project_ids) || !matches(scope.index_ids, selection.index_ids)
        || observed.catalog_revision !== selection.expected_catalog_revision) throw invalid();
    return observed.scope_identity;
  }
  return {
    scopeIdentity,
    async reviewPermission(agent: AgentCli, draft?: PermissionLevel) {
      return permissionReview(await operation('workbench.permission.review', { agent, ...(draft ? { draft } : {}) }), agent);
    },
    async updatePermission(review: PermissionReview, change: PermissionChange) {
      const agent = review.policy.agent;
      return permissionReview(await operation('workbench.permission.update', { agent, change,
        expected_revision: review.policy.settings_revision, action_token: review.action_token }), agent);
    },
    async capabilities() {
      const result = await invoke(project, 'workbench.capabilities', {});
      if (result.kind === 'failed' && result.envelope.error.code === 'workbench_helper_unavailable') return null;
      const row = fields(browserResult(result));
      if (row.status !== 'capabilities' || !id(row.owner_generation) || !Array.isArray(row.clients)) throw invalid();
      const clients = row.clients.flatMap(item => {
        const client = capability(item);
        return client ? [client] : [];
      });
      if (new Set(clients.map(client => client.id)).size !== clients.length) throw invalid();
      return { generation: row.owner_generation, clients };
    },
    async prepare(selection: WindowScopeSelection, conversation: string, revision: string, client: ComposerClient,
        folder: string, edit: EditMode, owner: string,
        input: { permissionRevision?: string; prompt: string; context: boolean; evidence: EvidenceDraft[]; skill?: VisibleSkill | null; history?: TurnDraft['history'] }, check: () => void) {
      const readScope = await scopeIdentity(selection);
      check();
      const draft: TurnDraft = {
        revision, read_scope_id: readScope, destination: client.destination, prompt: input.prompt,
        history: input.history ?? [], skill: input.skill ?? null, attachment_budget_bytes: null,
        context_enabled: input.context, evidence: input.context ? input.evidence.map(item => 'screen_context' in item.origin
          // A change of folders removes screen items. So this one was read in the same folders, perhaps at an earlier revision.
          ? { ...item, origin: { screen_context: { ...item.origin.screen_context, read_scope_id: readScope } } } : item) : [],
      };
      const request: BrowserPrepareTurn = {
        selection, conversation_id: conversation, draft, viewed_revision: revision, adapter_id: client.id,
        ...(input.permissionRevision ? {permission_revision: input.permissionRevision} : {}),
        working_directory: folder, history: { kind: 'fresh' }, turn_kind: edit === 'read_only' ? 'read_only' : 'work', edit_mode: edit,
      };
      // The service refuses a larger body, so it is measured as it would be sent and stays here.
      const required = textBytes(JSON.stringify(request));
      if (required > MAX_REQUEST_BYTES) throw new RequestTooLarge(required);
      const reply = await invoke(project, 'workbench.prepare_turn', request);
      if (reply.kind === 'failed' && reply.envelope.error.code === 'admin_request_too_large') throw new RequestTooLarge();
      const value = browserResult(reply);
      check();
      const observed = await preview(value, request, client, owner);
      check();
      previewScopes.set(observed, { revision: selection.expected_catalog_revision, readScope });
      return observed;
    },
    async send(address: BrowserTurnAddress, sendAnyway = false): Promise<BrowserTurnConfirmation> {
      const request: BrowserConfirmTurn = { conversation_id: address.conversation_id, click_id: address.click_id,
        ...(sendAnyway ? {send_anyway: true} : {}) };
      const reply = await invoke(project, 'workbench.admission.claim', request);
      if (reply.kind === 'transport' || reply.kind === 'no_session') return { status: 'unknown' };
      if (reply.kind === 'failed') return reply.envelope.error.class === 'unavailable' ? { status: 'unknown' }
        : { status: 'refused', code: reply.envelope.error.code };
      const result = browserResult(reply);
      const row = fields(result);
      if (row.status === 'unknown' || (row.status === 'refused' && typeof row.code === 'string')
          || (row.status === 'snapshot_warning' && Array.isArray(row.sources) && row.sources.length > 0
              && row.sources.every(source => {
                const warning = fields(source);
                return /^idx_[0-9a-f]{32}$/.test(string(warning.index_id))
                  && (warning.status === 'changed' || warning.status === 'could_not_verify');
              }))
          || (row.status === 'turn' && phases.some(phase => phase === row.phase) && stops.some(stop => stop === row.stop_status))) {
        return result as BrowserTurnConfirmation;
      }
      throw invalid();
    },
    async decide(request: BrowserPermissionDecision) {
      const reply = await invoke(project, 'workbench.permission.decide', request);
      if (reply.kind === 'failed') {
        const code = reply.envelope.error.code;
        const explanation = code === 'workbench_permission_stale' ? 'This permission is no longer pending.'
          : code === 'workbench_permission_choice_refused' ? 'The helper refused this choice.'
          : code === 'workbench_permission_relay_unavailable' ? 'The helper could not confirm delivery.'
          : 'The permission answer was refused.';
        throw Error(explanation + ' (' + code + ')');
      }
      const result = fields(browserResult(reply));
      if (result.status !== 'permission_relayed' || result.permission_id !== request.permission_id) throw invalid();
    },
    async read(address: BrowserTurnAddress, check = () => {}) { return turnObservation(await readTurn(address, check), address); },
    async stop(address: BrowserTurnAddress) { return turnObservation(await operation('workbench.turn.stop', address), address); },
  };
}
