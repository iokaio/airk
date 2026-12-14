// SPDX-License-Identifier: Apache-2.0
// The AIRK Workbench of one VS Code window, without VS Code. The compiled extension code runs here against the real
// page in Chromium, with the messages of VS Code between them. A test passes `answer` for the AIRK replies that it
// changes or holds back, and `owner` for the agent helper.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { createServer } from 'node:http';
import Module, { createRequire } from 'node:module';
import { pageEvents } from '../../../ui/test/browserCdp.mjs';
import { browserHarness, closeFixtureServer } from '../../../ui/test/browserHarness.mjs';
import { indexes, namespace, passages, project, respond, revision, scopeIdentity, workspace } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { person } from '../../../admin/test/person.mjs';

const require = createRequire(import.meta.url);
const out = require.resolve('../../out/workbench/index.js').replace(/workbench[\\/]index\.js$/, '');
const windows = process.platform === 'win32';

/** Fixture folders are Windows paths. On another system the same folders get its own form. */
export const local = value => {
  if (typeof value === 'string') return !windows && value.startsWith(workspace) ? value.slice(2).replaceAll('\\', '/') : value;
  if (Array.isArray(value)) return value.map(local);
  return value && typeof value === 'object' ? Object.fromEntries(Object.entries(value).map(([key, item]) => [key, local(item)])) : value;
};
export const refused = (code, message = 'Refused.') => ({ isError: true, structuredContent: { error: { code, message } },
  content: [{ type: 'text', text: JSON.stringify({ error: { code, message } }) }] });
export const toolResult = body => ({ isError: false, structuredContent: body, content: [{ type: 'text', text: JSON.stringify(body) }] });

/** The selection as the window's grant has it. */
const windowSelection = (index_ids, project_ids = [project]) => ({ identity: '78'.repeat(32), index_ids, project_ids, member_availability: 'report',
  selection: { owner: 'window', scope_identity: scopeIdentity, catalog_revision: revision } });

/** One read of the window, as AIRK answers it. */
export function readReply(tool, args) {
  const asked = args.index_ids ?? indexes.map(index => index.id);
  if (tool === 'airk_parse') {
    const step = args.plan.steps[0];
    return toolResult({ schema: 'airk.workbench.result/1', executed: true, status: 'complete', truncated: false,
      plan: { query_scope: { project_ids: args.project_ids, index_ids: args.index_ids, member_availability: 'report' }, scope_identity: 'snapshot' },
      steps: [{ id: step.id, tool: step.tool, status: 'complete', result: { ...readReply('airk_query_scope', step.args).structuredContent, scope_identity: 'snapshot' } }] });
  }
  if (tool === 'airk_query_scope') {
    const rows = args.view === 'sources' ? indexes.filter(index => index.id === args.index_id).map(index => ({ index_id: index.id, project_id: project,
      source_root_id: index.rootId, original_root: index.root, aliases: [], scope: [{ source_root_id: index.rootId, kind: 'subtree', path: '' }] }))
      : indexes.filter(index => asked.includes(index.id)).map(index => ({ index_id: index.id, name: index.name, watch_state: 'watching',
        membership: { membership: { project_id: project, index_id: index.id } } }));
    return toolResult({ schema: 'airk.query-scope/1', view: args.view, selection: windowSelection(indexes.map(index => index.id)),
      items: rows, truncated: false, cursor: null });
  }
  if (!['airk_search', 'airk_find_code', 'airk_read_file', 'airk_document_facts'].includes(tool)) return refused('not_available', 'No ' + tool + ' in this fixture.');
  const request = { method: { tools_call: { tool, arguments: { ...args, index_ids: asked } } }, selection: { index_ids: asked, expected_catalog_revision: revision } };
  const { structuredContent } = (tool === 'airk_search' || tool === 'airk_read_file' ? passages : respond)('search.call', request, true).result;
  const body = JSON.parse(JSON.stringify(structuredContent).replaceAll('"owner":"admin"', '"owner":"window"'));
  body.selection = windowSelection(asked);
  body.publication_vector.members = body.publication_vector.members.map(member => ({ ...member, state: 'published' }));
  if (tool === 'airk_read_file') for (const member of body.members) {
    const index = indexes.find(row => row.id === member.index_id), read = member.result.structuredContent;
    const { content_hash } = read.hits[0].citation;
    read.read.original_root = index.root;
    read.source_verification = { schema: 'airk.saved-source-verification/1', method: 'sha256-full-saved-source/1', status: 'verified',
      requirements_satisfied: true, inventory_complete: true, all_references_accounted: true, source_rows_omitted: 0, publication_fence: 'current',
      observed_from_unix_ms: 100, observed_to_unix_ms: 105,
      counts: { references: 1, requested_sources: 1, checked_sources: 1, matched_sources: 1, mismatched_sources: 0, unchecked_sources: 0 },
      origins: [{ id: 'origin-0', publication: index.publication.token }],
      sources: [{ id: 'source-0', origin_id: 'origin-0', state: 'matched', original_root: index.root, source_relative_path: read.read.resolved_path,
        expected_hash: content_hash, observed_hash: content_hash, reference_ids: ['ref-0'], observed_from_unix_ms: 101, observed_to_unix_ms: 104 }],
      references: [{ id: 'ref-0', source_id: 'source-0' }] };
  }
  return toolResult(body);
}

const nothing = { dispose() {} };

/** The parts of VS Code that the Workbench uses. `asked` holds each dialog, and `choose` answers it. */
function vscodeStub({ folders, trusted, appearance, choose }) {
  const commands = new Map(), executed = [], asked = [], opened = [], panels = [];
  const uri = (fsPath, scheme = 'file') => ({ fsPath, scheme, toString: () => scheme + ':' + fsPath.replaceAll('\\', '/'), with: change => uri(fsPath, change.scheme) });
  const path = require('node:path');
  const ask = kind => async (message, ...rest) => {
    const options = typeof rest[0] === 'object' ? rest.shift() : {};
    const dialog = { kind, message, ...(options.detail && { detail: options.detail }), actions: rest };
    asked.push(dialog);
    return choose?.(dialog);
  };
  class EventEmitter {
    listeners = new Set();
    event = listener => { this.listeners.add(listener); return { dispose: () => this.listeners.delete(listener) }; };
    fire(value) { for (const listener of [...this.listeners]) listener(value); }
    dispose() { this.listeners.clear(); }
  }
  const settings = new EventEmitter();
  const vscode = {
    EventEmitter, FileType: { File: 1, Directory: 2, SymbolicLink: 64 }, ViewColumn: { Active: 1 }, ConfigurationTarget: { Global: 1 },
    Disposable: class { static from(...items) { return { dispose: () => items.forEach(item => item.dispose?.()) }; } },
    Range: class { constructor(startLine, startCharacter, endLine, endCharacter) { Object.assign(this, { startLine, startCharacter, endLine, endCharacter }); } },
    Uri: { file: fsPath => uri(fsPath), joinPath: (base, ...parts) => uri(path.join(base.fsPath, ...parts)) },
    commands: {
      registerCommand: (name, action) => { commands.set(name, action); return { dispose: () => commands.delete(name) }; },
      executeCommand: async (name, ...args) => { executed.push({ command: name, args }); },
    },
    workspace: {
      isTrusted: trusted, textDocuments: [], onDidChangeConfiguration: settings.event,
      workspaceFolders: folders.map(fsPath => ({ uri: uri(fsPath), name: path.basename(fsPath) })),
      fs: { readDirectory: async () => indexes.map(index => [index.collection, 2]) },
      getConfiguration: () => ({ get: key => key === 'appearance' ? appearance.mode : undefined,
        update: async (_key, mode) => { appearance.mode = mode; settings.fire({ affectsConfiguration: () => true }); } }),
    },
    window: {
      activeTextEditor: undefined, showWarningMessage: ask('warning'), showErrorMessage: ask('error'), showInformationMessage: ask('information'),
      showTextDocument: async (target, options) => { opened.push({ path: target.fsPath, line: options.selection.startLine + 1 }); return { document: { uri: target } }; },
      createWebviewPanel() {
        const received = new EventEmitter(), closed = new EventEmitter(), shown = new EventEmitter();
        const panel = { visible: true, posted: [], deliver: undefined, received, closed, shown, reveal() {}, dispose() { closed.fire(); },
          onDidDispose: closed.event, onDidChangeViewState: shown.event,
          webview: { html: '', onDidReceiveMessage: received.event, postMessage: async message => {
            const copy = JSON.parse(JSON.stringify(message));
            panel.posted.push(copy);
            await panel.deliver?.(copy);
            return true;
          } } };
        panels.push(panel);
        return panel;
      },
    },
  };
  return { vscode, commands, executed, asked, opened, panels };
}

/** Loads the extension's compiled Workbench against this window's own `vscode`. */
function loadExtension(vscode) {
  const original = Module._load;
  for (const name of Object.keys(require.cache)) if (name.startsWith(out)) delete require.cache[name];
  Module._load = function (name, ...rest) { return name === 'vscode' ? vscode : original.call(this, name, ...rest); };
  try {
    return { ...require('../../out/workbench/index.js'), ...require('../../out/airkctl/features/windowScope.js') };
  } finally { Module._load = original; }
}

/** The catalog names a revision for each part of a row. */
const REVISIONS = { revision: 1, definition_revision: 1, source_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [] };
const ready = { kind: 'ready', version: '1.9.1', capabilities: [], disabled: [], signature: 'signed' };

/**
 * Opens the Workbench in a window that searches the project, and runs `exercise` with a person on its page.
 * `answer(tool, arguments)` and `control(method)` see each AIRK read first, and `owner(request)` each request to the
 * agent helper. They can wait before they answer.
 */
export async function withEditor(exercise, { answer = () => undefined, control = () => undefined, owner, choose, folders = [workspace], trusted = true,
  searched = true, state = ready, project: opened, size = { width: 1280, height: 800 } } = {}) {
  const appearance = { mode: 'dark' }, stub = vscodeStub({ folders: folders.map(local), trusted, appearance, choose });
  const { registerWorkbenchVscode, WindowScope } = loadExtension(stub.vscode);
  const reads = [], requests = [], output = [], events = new stub.vscode.EventEmitter();
  const session = {
    closed: false, onEvent: events.event,
    async control(method) {
      const own = await control(method);
      if (own !== undefined) return own;
      const { catalog_detail: detail } = method;
      if (detail?.entity.kind === 'project') {
        return { status: 'catalog_detail', detail: { namespace, revision, item: detail.entity.id === project
          ? { kind: 'project', value: { id: project, name: 'Developer fixtures' } } : null } };
      }
      const reply = respond(detail ? 'catalog.detail' : 'catalog.page', method, true);
      for (const { value } of reply.page?.items ?? []) Object.assign(value, REVISIONS);
      return local(detail ? { status: 'catalog_detail', ...reply } : reply);
    },
    async scopeSelect(selection) { return { status: 'scope', scope_identity: scopeIdentity, catalog_revision: selection.expected_catalog_revision, expires_at_ms: Date.now() + 3_600_000 }; },
    async scopeRelease() { return { status: 'scope_released' }; },
    async invoke(argv, { signal } = {}) {
      assert.deepEqual(argv.slice(0, 2), ['tools', 'call'], 'the Workbench makes only tool calls');
      const tool = argv[2], args = JSON.parse(argv[argv.indexOf('--args') + 1]);
      reads.push({ tool, args });
      const reply = await answer(tool, args) ?? readReply(tool, args);
      if (signal?.aborted) throw Error('The read was cancelled.');
      return reply.class ? reply : { class: 'success', exitCode: 0, stdout: JSON.stringify(local(reply)), stderr: '' };
    },
    async connectWorkbench() {
      if (!owner) throw Error('This window has no agent helper.');
      return { hello: { status: 'hello', owner_id: owner.id, lease_ms: 0 }, current: () => !session.closed,
        async request(request) { requests.push(request); return owner.answer(request); } };
    },
  };
  const scope = new WindowScope(session, () => ['session/2', 'tools/1', 'window-scope/1'], { get: () => undefined, update: async () => {} },
    () => ({ command: 'airk', installDir: 'install', root: local(workspace) }));
  if (searched) {
    await scope.readSearchScope();
    await scope.applyManagementSelection({ project_ids: [project] }, { namespace, revision });
  }
  const host = { windowScope: scope, trusted: () => trusted, ensureWorkspaceScope: async () => {} };
  const airkctl = { session, state, checkForCommand: async () => airkctl.state };
  const store = new Map(), context = { extensionUri: stub.vscode.Uri.file(local(workspace)), subscriptions: [],
    globalState: { get: key => store.get(key), update: async (key, value) => { store.set(key, value); } } };
  const workbench = registerWorkbenchVscode(context, host, airkctl, { appendLine: line => output.push(line) });
  let browser, server;
  const violations = [], failures = [];
  try {
    await stub.commands.get('airk.workbench2.open')(opened);
    const [panel] = stub.panels;
    const html = panel.webview.html, nonce = /<script nonce="([^"]+)">/.exec(html)[1], tag = '<script nonce="' + nonce + '">';
    const api = 'window.acquireVsCodeApi=()=>({postMessage:message=>hostMessage(JSON.stringify(message))});'
      + "addEventListener('securitypolicyviolation',event=>hostMessage(JSON.stringify({violation:event.violatedDirective+' '+event.blockedURI})));";
    server = createServer((request, response) => response.writeHead(request.url === '/' ? 200 : 404, { 'Content-Type': 'text/html' }).end(request.url === '/' ? html.replace(tag, () => tag + api) : ''));
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    browser = await browserHarness((method, params) => {
      if (method !== 'Runtime.bindingCalled' || params.name !== 'hostMessage') return;
      const message = JSON.parse(params.payload);
      if (message.violation) violations.push(message.violation);
      else panel.received.fire(message);
    });
    await browser.call('Runtime.enable');
    await browser.call('Runtime.addBinding', { name: 'hostMessage' });
    await browser.call('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: 1, mobile: false });
    const { errorText } = await browser.call('Page.navigate', { url: 'http://127.0.0.1:' + server.address().port + '/' });
    assert.equal(errorText, undefined, `The page did not open: ${errorText}\n${pageEvents(browser)}`);
    // VS Code delivers messages in the order in which the extension posted them.
    let delivered = Promise.resolve();
    panel.deliver = message => delivered = delivered.then(() => browser.evaluate(
      `window.dispatchEvent(new MessageEvent('message', { data: ${JSON.stringify(message)} })); true`)).catch(error => { failures.push(error.message); });
    await exercise({ browser, user: person(browser), panel, scope, host, airkctl, session, reads, requests, output, events, store, ...stub,
      open: value => stub.commands.get('airk.workbench2.open')(value) });
    await delivered;
    assert.deepEqual(violations, [], 'the page stays within its Content Security Policy');
    assert.deepEqual(failures, [], 'the page takes every message of the extension');
  } finally {
    session.closed = true;
    workbench.dispose();
    for (const panel of stub.panels) panel.deliver = undefined;
    try { await browser?.close(); } finally { if (server) await closeFixtureServer(server); }
  }
}
