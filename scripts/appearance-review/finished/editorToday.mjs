// SPDX-License-Identifier: Apache-2.0
// Today's VS Code Workbench, from the compiled extension and the fictional
// search that the browser drawings use. No editor, service or agent runs.
import { createRequire } from 'node:module';
import { api } from './projectsToday.mjs';
import { codeSearch, passages, project, query } from './searchToday.mjs';
import { parts } from './search.mjs';

const extension = createRequire(new URL('../../../packages/vscode/package.json', import.meta.url));
const { workbenchHtml } = extension('./out/workbench/webview.js');
const { initialState, projectSearch } = extension('./out/workbench/model.js');

const tree = { binding: project.id, label: project.name, nodes: [{ id: project.id, kind: 'project', label: project.name,
  children: project.members.map(row => ({ id: row.id.slice(4), kind: 'index', label: row.name, status: '1 folder', coverage: 'Complete',
    children: [{ id: row.source.slice(4), kind: 'root', label: row.name, path: row.path }] })) }] };
const codex = { id: 'codex', label: 'Codex', version: '1', executable: 'codex', workingDirectory: api.path, destination: 'OpenAI', billingMode: 'unknown',
  editModes: ['ask_before_editing', 'automatic'], supportsResume: true, capabilitiesVerified: true, permissionRelay: true, writeRootEnforced: false };
const start = { ...initialState(), tree };
const roots = project.members.map(row => ({ id: row.id, name: row.name, root: row.path }));
const searched = { ...projectSearch(codeSearch(), roots, [], { ...start, query }), tree };

const item = (at, removed) => {
  const text = at ? passages[at].excerpt : parts.PASSAGE;
  const hit = searched.results.find(row => row.name === passages[at].name);
  return { id: 'item-' + at, nativeId: 'item-' + at, label: hit.name, origin: hit.origin, lines: { first: passages[at].start, last: passages[at].end },
    originalText: text, text, edit: 'original', removed, pinned: false, truncated: false, revision: hit.origin.publication.token };
};
export const MESSAGE = 'Which setting controls the retry limit, and where is it used?';
const composer = { ...start.composer, prompt: MESSAGE, clients: [codex], selectedClient: 'codex', askBeforeEditing: true, items: [item(0, false), item(1, true)] };
const origin = composer.items[0].origin;
const attachment = JSON.stringify({ schema: 'airk.workbench.attachment/1', items: [{ id: 'item-0', origin, lines: composer.items[0].lines, text: composer.items[0].text }] });
const preview = { clientId: 'codex', draftRevision: composer.revision, binding: { working_directory: api.path, adapter_id: 'codex', adapter_version: '1', destination: codex.destination, effective_edit_mode: 'ask_before_editing' }, request: { schema: 'airk.workbench.turn-request/1', packet_id: '55'.repeat(16), read_scope_id: project.id,
  destination: codex.destination, prompt: MESSAGE, history: [], skill: null, context_enabled: true, attachment_budget_bytes: 8192, attachment_utf8: attachment, packet_sha256: '66'.repeat(32) },
receipt: { included_item_ids: ['item-0'], omissions: [{ item_id: 'item-1', reason: 'user_removed' }] } };

export const today = {
  before: { ready: 'Search the indexed project', state: start },
  results: { ready: 'RETRY_LIMIT', state: { ...searched, composer: { ...composer, items: composer.items.slice(0, 1) } } },
  review: { ready: 'Review the evidence going to the agent', state: { ...searched, composer: { ...composer, preview } } },
  connecting: { ready: 'Connecting to the Workbench' },
};

/** The extension's own page, with one state delivered as the editor would. */
export function todayPage(name) {
  const nonce = 'finished-screens', tag = `<script nonce="${nonce}">`, { state } = today[name];
  const html = workbenchHtml(nonce).replace(tag, tag + 'window.acquireVsCodeApi=()=>({postMessage(){}});');
  const deliver = value => `dispatchEvent(new MessageEvent('message',{data:${JSON.stringify({ type: 'state', state: value }).replaceAll('<', '\\u003c')}}));`;
  // The project arrives first, as it does in the editor; the page closes a preview when its project changes.
  return state ? html.replace('</body>', () => `${tag}${deliver(start)}setTimeout(()=>{${deliver(state)}},200)</script></body>`) : html;
}
export const showMode = (view, mode) => { view.dispatchEvent(new view.MessageEvent('message', { data: { type: 'appearance.state', mode } })); };
