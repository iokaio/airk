// SPDX-License-Identifier: Apache-2.0
// A Workbench helper with one agent: it prepares the message it is given, takes it once, and reports the turn.
import { createHash } from 'node:crypto';
import { describe, exporterText, indexes, namespace, passages, project, query, respond, scopeIdentity } from '../../ui/test/fixtures/workbenchSearch.mjs';
import { projectBase } from './projectShellFixture.mjs';
import { MAIN_BUTTON, MENU_ENTRY, SEARCH_BOX, withWorkbench } from './workbenchFixture.mjs';

export const searchPage = projectBase + '/workbench/search';
export const destination = 'Codex · OpenAI';
export const owner = '90'.repeat(16), permissionId = '10'.repeat(16);
/** The evidence limit that the helper reports. */
export const budget = 8192;

export const codex = { adapter_id: 'codex', adapter_version: '1.1', available: true, executable: 'C:\\Tools\\codex.exe', destination,
  edit_modes: ['ask_before_editing', 'automatic', 'read_only'], write_root_enforced: false, status_label: 'ChatGPT account' };

const edited = ({ original_text, edit }) => edit === 'original' ? original_text
  : edit.replace ?? Buffer.from(original_text).subarray(edit.trim.start, edit.trim.end).toString();

/** The evidence as the helper freezes it for the agent. */
export const attachmentOf = draft => {
  const items = draft.evidence.filter(row => !row.removed);
  return !draft.context_enabled || !items.length ? '' : JSON.stringify({ schema: 'airk.workbench.attachment/1',
    items: items.map(row => ({ origin: row.origin, lines: row.lines, state: 'original', text: edited(row) })) });
};
export const digestOf = text => createHash('sha256').update(text).digest('hex');

/**
 * `alter` changes the prepared reply. `refuse` names the operations that are refused, with their codes.
 * `stream` is the live view, and gets the function that writes one owner event.
 */
export function turnService({ clients = [codex], alter = reply => reply, refuse = {}, stream = async () => {} } = {}) {
  const calls = [], state = { clients, generation: 'a5'.repeat(16), phase: 'streaming', terminal: null, stop: 'running', failure: undefined };
  let prepared, streams = 0;
  const of = operation => calls.filter(call => call.operation === operation).map(call => call.body);
  const address = () => ({ conversation_id: prepared.conversation_id, click_id: state.click });
  const turn = () => ({ phase: state.phase, terminal_kind: state.terminal, stop_status: state.stop, agent_failure: state.failure,
    receipt: { owner_id: owner, adapter_id: prepared.adapter_id, read_scope_id: prepared.draft.read_scope_id ?? scopeIdentity, ...address() } });

  function answer(operation, body) {
    switch (operation) {
      case 'workbench.capabilities': return { status: 'capabilities', owner_generation: state.generation, clients: state.clients };
      case 'workbench.prepare_turn': {
        prepared = body;
        state.click = 'a6'.repeat(15) + String(of(operation).length).padStart(2, '0');
        const { draft } = body, attachment = attachmentOf(draft), bytes = Buffer.byteLength(attachment);
        const client = state.clients.find(row => row.adapter_id === body.adapter_id);
        const omissions = draft.evidence.filter(row => row.removed).map(row => ({ item_id: row.id, reason: 'user_removed', secret_rule: null }));
        return alter({ owner_generation: state.generation, click_id: state.click,
          binding: { adapter_id: client.adapter_id, adapter_version: client.adapter_version, destination: client.destination,
            // The service answers with the long form of a Windows path.
            working_directory: '\\\\?\\' + body.working_directory, intended_write_folder: body.working_directory,
            turn_kind: body.turn_kind, effective_edit_mode: body.edit_mode, permission_revision: body.permission_revision },
          outcome: { status: 'ready', attachment_utf8: attachment, receipt: { packet_id: '9a'.repeat(16), packet_sha256: digestOf(attachment),
            omissions, draft_revision: body.viewed_revision, context_enabled: draft.context_enabled, destination: client.destination,
            attachment_bytes: bytes, attachment_budget_bytes: budget,
            included_item_ids: attachment ? draft.evidence.filter(row => !row.removed).map(row => row.id) : [] } },
        }, body);
      }
      case 'workbench.admission.claim': return { status: 'turn', phase: 'acknowledged', stop_status: 'running' };
      case 'workbench.turn.read': return { status: 'turn_read', turn: turn(), events: [], next_cursor: null, gap: false };
      case 'workbench.turn.stop':
        Object.assign(state, { phase: 'terminal', terminal: 'cancelled', stop: 'stopped' });
        return { status: 'turn', turn: turn() };
      case 'workbench.permission.decide': return { status: 'permission_relayed', permission_id: body.permission_id };
      default: return undefined;
    }
  }
  async function exchange({ operation, body, path }) {
    // Search reads the scoring status of the installation, which is no part of a turn.
    if (operation.startsWith('workbench.') && operation !== 'workbench.scoring_status' || operation === 'events') calls.push({ operation, body, path });
    const code = typeof refuse[operation] === 'function' ? await refuse[operation]() : refuse[operation];
    if (code) return { status: 409, envelope: { ok: false, error: { class: 'conflict', code, retryable: false } } };
    if (operation !== 'events') return undefined;
    let sequence = 0;
    const nth = ++streams;
    return { stream: write => stream({ nth, write,
      event: value => {
        // The turn waits for as long as its request is open.
        if (value.kind === 'permission_request' && state.phase === 'streaming') state.phase = 'waiting_for_approval';
        return write({ kind: 'event', cursor: 'stub', event: { kind: 'owner',
        event: { cursor: { owner_id: owner, ...address(), sequence: ++sequence }, ...value } } });
      } }) };
  }
  return { state, calls, of, answer, exchange, prepared: () => prepared };
}

export const withTurns = (service, exercise, path = searchPage) => withWorkbench(path, exercise, service.answer, service.exchange);

const RESULT_ADD = path => `([...document.querySelectorAll('main ul[aria-label="Search results"] > li')]
  .find(node => node.checkVisibility() && node.innerText.includes(${JSON.stringify(path)}))?.querySelector('.wk-result-add'))`;

/** Searches and adds the first passage of each named index, as a person does. */
export async function addPassages(user, names = ['Exporter']) {
  await user.type(SEARCH_BOX, query);
  await user.key('Enter');
  for (const [at, name] of names.entries()) {
    await user.press(RESULT_ADD(name));
    await user.see(`/\\b${at + 1}$/.test(${MENU_ENTRY('Context')}?.innerText.trim() ?? '')`);
  }
}
export { exporterText, indexes, MAIN_BUTTON, project, scopeIdentity };

/**
 * A catalog that other people change. Each request names the revision that the page knows, and AIRK refuses an old one
 * with the codes of the service, as `observe` and `tools_call` do. A scope identity holds for one revision only.
 * `state.revision` is the present one; `state.folders` and `state.scope` are what the project admits.
 */
export function livingCatalog(service = turnService(), { refuseRead = 'scoped_read_unavailable' } = {}) {
  const state = { revision: 7, name: 'Developer fixtures', folders: indexes.slice(0, 2), scope: undefined, gone: false, deaf: false, hold: undefined,
    describes: 0, refused: [], sent: [] };
  const identityAt = revision => revision === 7 ? scopeIdentity : revision.toString(16).padStart(2, '0').repeat(32);
  const stamped = value => JSON.parse(JSON.stringify(value).replaceAll('"catalog_revision":7', '"catalog_revision":' + state.revision)
    .replaceAll(scopeIdentity, identityAt(state.revision)));
  const failed = (code, status = 409) => ({ status, envelope: { ok: false, error: { class: status === 503 ? 'unavailable' : 'conflict', code, retryable: status === 503 } } });
  const named = body => body?.selection?.expected_catalog_revision ?? body?.expected_catalog_revision
    ?? body?.catalog_detail?.expected_catalog_revision ?? body?.catalog_page?.request?.expected_catalog_revision;
  let preparedAt;
  const answer = (operation, body) => {
    const own = service.answer(operation, body);
    if (own !== undefined) {
      if (operation === 'workbench.prepare_turn') preparedAt = state.revision;
      return own;
    }
    if (operation === 'project.describe') {
      return state.gone ? { state: 'not_found', project_id: project } : describe(state.folders, { catalog_revision: state.revision, name: state.name });
    }
    if (operation === 'workbench.scope') {
      return { ...body, identity: '78'.repeat(32), selection: { owner: 'admin', scope_identity: identityAt(state.revision), catalog_revision: state.revision } };
    }
    const tool = operation === 'search.call' && body.method.tools_call.tool;
    if (tool === 'airk_search') return stamped(passages(operation, body));
    if (['airk_find_code', 'airk_document_facts', 'airk_read_file', 'airk_query_scope'].includes(tool)) return stamped(respond(operation, body));
    const at = part => ({ ...part, revision: state.revision });
    if (operation === 'catalog.detail') return { detail: at(respond(operation, body, true).detail) };
    if (operation === 'catalog.page' && body.catalog_page.request.kind === 'sources') return { status: 'catalog_page', page: at(respond(operation, body, true).page) };
    if (operation === 'catalog.page' && body.catalog_page.request.kind === 'memberships' && state.scope) {
      return { status: 'catalog_page', page: { namespace, revision: state.revision, continuation: null, items: state.folders.map(index => ({ kind: 'membership',
        value: { project_id: project, index_id: index.id, rules: [{ at: { index_id: index.id, source_root_id: index.rootId, path: state.scope[index.id] ?? '' }, mode: 'subtree' }] } })) } };
    }
    return undefined;
  };
  const exchange = async request => {
    const { operation, body } = request, revision = named(body);
    if (operation === 'project.describe') {
      state.describes++;
      await state.hold?.promise;
      if (state.deaf) return failed('admin_service_unavailable', 503);
    }
    const old = operation === 'workbench.admission.claim' ? preparedAt !== state.revision : revision != null && revision !== state.revision;
    if (old) {
      const code = operation.startsWith('catalog.') ? 'catalog_revision_changed' : operation === 'workbench.admission.claim' ? 'workbench_scope_changed'
        : operation === 'search.call' ? refuseRead : operation.startsWith('workbench.record.') ? 'scoped_read_unavailable' : 'workbench_packet_binding_mismatch';
      state.refused.push({ operation, code, revision });
      return failed(code);
    }
    if (operation === 'workbench.prepare_turn' && body.draft.read_scope_id !== identityAt(state.revision)) {
      state.refused.push({ operation, code: 'workbench_packet_binding_mismatch', revision });
      return failed('workbench_packet_binding_mismatch');
    }
    state.sent.push({ operation, tool: body?.method?.tools_call?.tool, body });
    return service.exchange(request);
  };
  return { state, service: { ...service, answer, exchange }, sent: name => state.sent.filter(row => row.operation === name || row.tool === name),
    /** Someone adds or renames another project in Management. */
    otherProjectChanges() { state.revision++; } };
}
