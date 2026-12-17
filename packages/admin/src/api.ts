// SPDX-License-Identifier: Apache-2.0
// Local browser transport and the existing private native Admin adapter.
import { endsSession, parseEnvelope, type ParsedResponse } from './envelope';
import type { ApiResult } from '../../ui/src/apiPort';
import { isNativeUiSession, nativeLifetimeOf } from '../../ui/src/nativeSessionLifetime';
import { projectId, type Operation } from './operations';
import { currentSession, dropSession, type BrowserSession, type Session } from './session';
import type { ComposerOperation } from './composerApi';
import { createPreparedMutations, preparationAdmissionRefused, preparationOf, preparationScope, preparedUnresolved, preparesMutation } from './preparedMutations';
export { bindPreparationScope, preparationAdmissionRefused, preparationOf, recoverPreparedResult } from './preparedMutations';

const CALL_PREFIX = '/admin/api/v1/call/';

export const NOT_RUNNING =
  'The service did not answer. If it is stopped, start it with airk service start, then reload this bookmark.';

export type CallResult = ApiResult;

/**
 * The body of a review-mode or destructive row (contracts §4.3b, U98): the
 * method without the rule's fields, the session-held review token and the
 * typed confirmation text where the row needs one.
 */
export type ReviewedCall = { method: unknown; review?: string; confirm_text?: string };

export function reviewedCall(method: unknown, review: string | null, confirmText?: string | null): ReviewedCall {
  const reviewed: ReviewedCall = { method };
  if (review !== null) reviewed.review = review;
  if (confirmText !== undefined && confirmText !== null) reviewed.confirm_text = confirmText;
  return reviewed;
}

const REVIEW_TOKEN = /^[0-9a-f]{32}$/;

/**
 * The success envelope's `review` token, issued by a generate-mode row (a
 * draft, preview or keyed mutation). Read defensively: the generated
 * SuccessEnvelope type may predate the field.
 */
export function reviewOf(result: CallResult): string | null {
  if (result.kind !== 'ok') return null;
  const review = (result.envelope as { review?: unknown }).review;
  return typeof review === 'string' && REVIEW_TOKEN.test(review) ? review : null;
}

/** Exact native unknowns and transport loss, which cannot establish no effects. */
export function isUnknownOutcome(result: CallResult): boolean {
  if (preparationOf(result)) return preparedUnresolved(result);
  if (preparationAdmissionRefused(result)) return false;
  if (result.kind === 'transport') return true;
  if (result.kind !== 'failed' || result.status !== 503
      || result.envelope.error.class !== 'unavailable' || result.envelope.error.retryable) return false;
  switch (result.envelope.error.code) {
    case 'service_request_outcome_unknown':
    case 'admin_prepared_reply_unavailable':
    case 'catalog_apply_outcome_unknown':
    case 'catalog_index_setup_outcome_unknown':
    case 'catalog_metadata_saved_outcome_unknown':
    case 'source_change_resolution_outcome_unknown': return true;
    default: return false;
  }
}

/**
 * A reviewed change whose effect is not known. The service answers a late
 * registry reply as a refusal, although the change may have been saved. The
 * page still holds the review, so it can check the original request.
 */
export function isUnconfirmedChange(result: CallResult): boolean {
  return isUnknownOutcome(result)
    || result.kind === 'failed' && result.envelope.error.code === 'registry_response_unknown_retry_with_key';
}

/** Failure handles authorize only the matching receipt read, never a generic apply. */
export function recoveryOf(result: CallResult): string | null {
  if (preparationOf(result)) return null;
  if (!isUnknownOutcome(result) || result.kind !== 'failed') return null;
  const review = result.envelope.review;
  return typeof review === 'string' && REVIEW_TOKEN.test(review) ? review : null;
}

const record = (value: unknown): Record<string, unknown> | null =>
  value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : null;
const digest = (value: unknown): boolean => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);

/** A matching immutable receipt acknowledges a submitted action, not job completion. */
export function receiptAcknowledges(result: CallResult, operation: Operation, method: unknown): boolean {
  if (result.kind !== 'ok') return false;
  const native = record(result.envelope.result);
  const receipt = record(native?.receipt);
  if (!native || !receipt || native.expired !== false) return false;
  if (operation === 'catalog.policy_resume') {
    const submitted = record(record(method)?.catalog_policy_resume);
    const job = record(receipt.job);
    const configuration = record(record(record(receipt.configuration)?.request)?.configuration);
    const policy = record(configuration?.policy);
    if (!submitted || !job || !configuration || !policy) return false;
    return native.status === 'catalog_policy_resume_receipt'
      && native.index_id === submitted.index_id && native.operation_id === submitted.operation_id
      && digest(receipt.source_job) && digest(job.id) && job.kind === 'configure'
      && configuration.operation === 'apply_source_policy' && configuration.operation_id === submitted.operation_id
      && policy.index_id === submitted.index_id && job.project === policy.owner_binding;
  }
  return false;
}

/** Sends a ReviewedCall for a review-mode or destructive row. */
export function callReviewed(
  operation: Operation,
  method: unknown,
  review: string | null,
  confirmText?: string | null,
): Promise<CallResult> {
  return call(operation, reviewedCall(method, review, confirmText));
}

export async function call(operation: Operation, body: unknown): Promise<CallResult> {
  const session = currentSession();
  if (session === null) return { kind: 'no_session' };
  if (session.kind === 'browser' && operation === 'agents.settings_apply') return ownerSettingsOnly();
  if (preparesMutation(operation)) {
    let instance = serviceInstanceOf(session);
    if (!instance && session.kind === 'browser') {
      const health = await postBrowserForSession(session, CALL_PREFIX + 'service.health', 'health');
      if (currentSession() !== session) return { kind: 'no_session' };
      instance = observedInstance(health) ?? undefined;
      if (instance) observedInstances.set(session, instance);
    }
    if (!instance) return { kind: 'transport', status: null, message: 'Service identity is unavailable. Reload before submitting an action.' };
    return preparations(session, instance).run(operation, body, preparationScope(body));
  }
  return send(session, operation, body);
}

const observedInstances = new WeakMap<Session, string>();
export const serviceInstanceOf = (session: Session) => session.serviceInstance ?? observedInstances.get(session);
const preparedSessions = new WeakMap<object, ReturnType<typeof createPreparedMutations>>();
function preparations(session: Session, serviceInstance: string) {
  let owner = preparedSessions.get(session);
  if (!owner) {
    let storage: Pick<Storage, 'getItem' | 'setItem' | 'removeItem'> | undefined;
    if (!isNativeUiSession(session)) {
      // Failure to access storage is an admission refusal, never a silent
      // downgrade to an unretained browser mutation.
      try { storage = window.sessionStorage; }
      catch { storage = { getItem() { throw Error('storage_unavailable'); }, setItem() { throw Error('storage_unavailable'); }, removeItem() { throw Error('storage_unavailable'); } }; }
    }
    owner = createPreparedMutations({ serviceInstance, storage,
      ...(isNativeUiSession(session) ? { initial: nativeLifetimeOf(session)?.preparations } : {}),
      current: () => currentSession() === session,
      send: (operation, body, acknowledgment) => send(session, operation, body, acknowledgment),
    });
    preparedSessions.set(session, owner);
  }
  return owner;
}
function currentPreparations() {
  const session = currentSession(), instance = session && serviceInstanceOf(session);
  return session && instance ? preparations(session, instance) : undefined;
}
export function pendingPreparations() { return currentPreparations()?.list() ?? []; }
export function onPreparationChange(listener: () => void): () => void {
  return currentPreparations()?.subscribe(listener) ?? (() => {});
}
export function recoverPreparation(handle: string): Promise<CallResult> {
  return currentPreparations()?.recover(handle) ?? Promise.resolve({ kind: 'no_session' });
}
export function acknowledgePreparation(handle: string): Promise<CallResult> {
  return currentPreparations()?.acknowledge(handle) ?? Promise.resolve({ kind: 'no_session' });
}

async function send(session: Session, operation: Operation, body: unknown, acknowledgment = false): Promise<CallResult> {
  if (currentSession() !== session) return { kind: 'no_session' };
  if (isNativeUiSession(session)) {
    const owner = nativeLifetimeOf(session);
    if (!owner) return { kind: 'no_session' };
    const result = await owner.call(operation, body);
    if (result.kind !== 'no_session' && endsSession(result) && currentSession() === session) dropSession('expired');
    return result;
  }
  const lifecycle = operation === 'service.stop' || operation === 'service.restart';
  return postBrowserForSession(session, CALL_PREFIX + operation, body, acknowledgment,
    lifecycle ? AbortSignal.timeout(15_000) : undefined);
}

function ownerSettingsOnly(): CallResult {
  return { kind: 'failed', status: 409, envelope: { ok: false, schema: 'airk-admin/1',
    error: { class: 'refused', code: 'settings_owner_required', retryable: false } } };
}

export function observedInstance(reply: CallResult): string | null {
  const instance = reply.kind === 'ok' ? record(record(reply.envelope.result)?.observation)?.instance : undefined;
  return typeof instance === 'string' && /^[0-9a-f]{32}$/.test(instance) ? instance : null;
}

export function browserServiceUnreachable(result: CallResult): boolean {
  return result.kind === 'transport' && (result.status === null || result.status >= 500);
}

export function observeBrowserHealth(signal?: AbortSignal): Promise<CallResult> {
  return postBrowser(CALL_PREFIX + 'service.health', 'health', false, signal);
}

export const CLIENT_INVENTORY_OPERATION = 'workbench.client_inventory';
export async function observeBrowserClientInventory(): Promise<CallResult> {
  const session = currentSession();
  if (session?.kind !== 'browser') return { kind: 'no_session' };
  const result = await postBrowserForSession(session, CALL_PREFIX + CLIENT_INVENTORY_OPERATION, {});
  return currentSession() === session ? result : { kind: 'no_session' };
}

/**
 * The status of one catalog index: the service runs the `airk_status` tool
 * read that `airk index status --index` runs, over that index alone. The
 * request is the Rust-owned `IndexStatusRequest`.
 */
export const INDEX_STATUS_OPERATION = 'indexes.status';
export async function observeBrowserIndexStatus(indexId: string): Promise<CallResult> {
  const session = currentSession();
  if (session?.kind !== 'browser') return { kind: 'no_session' };
  const request: import('../../contracts-gen/i3').IndexStatusRequest = { index_id: indexId };
  const result = await postBrowserForSession(session, CALL_PREFIX + INDEX_STATUS_OPERATION, request);
  return currentSession() === session ? result : { kind: 'no_session' };
}

export const BROWSER_SCORING_STATUS = 'workbench.scoring_status';
export async function observeBrowserScoring(): Promise<CallResult> {
  const session = currentSession();
  if (session?.kind !== 'browser') return { kind: 'no_session' };
  const result = await postBrowserForSession(session, CALL_PREFIX + BROWSER_SCORING_STATUS, {});
  return currentSession() === session ? result : { kind: 'no_session' };
}

type ProjectOperation = 'project.describe' | 'search.call' | 'logs.project_recent' | 'workbench.record.details' | 'workbench.record.recipe' | 'workbench.record.disposition' | 'workbench.result.export' | 'workbench.feedback' | 'workbench.skills.list' | 'workbench.skills.change' | ComposerOperation;
export async function callProject(project: string, operation: ProjectOperation, request: unknown): Promise<CallResult> {
  const session = currentSession();
  if (session?.kind !== 'browser' || !projectId(project)) return { kind: 'no_session' };
  // Agent profiles can check whether a project's Workbench is running from Management.
  const checkingWorkbench = session.space === 'service' && operation === 'workbench.capabilities';
  if (session.space !== project && !checkingWorkbench) return { kind: 'no_session' };
  const result = await postBrowserForSession(session, '/admin/api/v1/spaces/' + project + '/call/' + operation, request);
  return currentSession() === session ? result : { kind: 'no_session' };
}

/** Retain authority only for this address, and only for read/Stop during the same login. */
export function capturedBrowserTurn(project: string, address: import('../../contracts-gen/i3').BrowserTurnAddress): import('./composerApi').ComposerCall {
  const original = currentSession();
  const lifetime = original?.kind === 'browser' && original.space === project ? original.lifetime : undefined;
  return async (requestedProject, operation, request) => {
    const session = currentSession();
    if (requestedProject !== project || !lifetime || session?.kind !== 'browser' || session.lifetime !== lifetime
      || (operation !== 'workbench.turn.read' && operation !== 'workbench.turn.stop') || request !== address) {
      return { kind: 'no_session' };
    }
    const result = await postBrowserForSession(session, '/admin/api/v1/spaces/' + project + '/call/' + operation, address);
    const current = currentSession();
    return current?.kind === 'browser' && current.lifetime === lifetime ? result : { kind: 'no_session' };
  };
}

export async function exportRetainedResult(project: string | undefined, request: unknown): Promise<CallResult> {
  if (project) return callProject(project, 'workbench.result.export', request);
  const session = currentSession();
  if (session?.kind !== 'browser') return { kind: 'no_session' };
  const result = await postBrowserForSession(session, CALL_PREFIX + 'workbench.result.export', request);
  return currentSession() === session ? result : { kind: 'no_session' };
}

export function sendBrowserPost(path: string, body: unknown, signal?: AbortSignal): Promise<Response> {
  return fetch(path, {
    method: 'POST',
    credentials: 'same-origin',
    cache: 'no-store',
    redirect: 'error',
    referrerPolicy: 'no-referrer',
    headers: { 'Content-Type': 'application/json', 'X-AIRK-Request': '1' },
    body: JSON.stringify(body),
    ...(signal ? { signal } : {}),
  });
}

async function postBrowserForSession(
  session: BrowserSession, path: string, body: unknown, acknowledgment = false, signal?: AbortSignal,
): Promise<ParsedResponse> {
  const result = await postBrowser(path, body, acknowledgment, signal);
  // Keep an unreadable reply available to the caller as an unconfirmed transport outcome.
  if (result.kind === 'failed' && endsSession(result) && currentSession() === session) dropSession('expired');
  return result;
}

async function postBrowser(path: string, body: unknown, acknowledgment = false, signal?: AbortSignal): Promise<ParsedResponse> {
  let response: Response;
  const controller = acknowledgment ? new AbortController() : null;
  const timer = controller ? setTimeout(() => controller.abort(), 15_000) : null;
  try {
    response = await sendBrowserPost(path, body, controller?.signal ?? signal);
  } catch {
    if (timer !== null) clearTimeout(timer);
    return { kind: 'transport', status: null, message: NOT_RUNNING };
  }
  let text: string;
  try {
    text = await response.text();
  } catch {
    return { kind: 'transport', status: response.status,
      message: `HTTP ${response.status}: the response body could not be read. The request outcome is unconfirmed.` };
  } finally { if (timer !== null) clearTimeout(timer); }
  return parseEnvelope(response.status, text);
}
