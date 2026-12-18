// SPDX-License-Identifier: Apache-2.0
// The AIRK Workbench of one VS Code window, without VS Code. The compiled extension code runs here against the real
// page in Chromium, with the messages of VS Code between them. A test passes `answer` for the AIRK replies that it
// changes or holds back, and `owner` for the agent helper.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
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
  const { structuredContent } = respond('search.call', request, true).result;
  if (tool === 'airk_search' || tool === 'airk_read_file') {
    structuredContent.ranking = asked.map((id, position) => {
      const index = indexes.find(row => row.id === id), member = structuredContent.members[position].result.structuredContent;
      member.scope_observation.members[0].source_root_ids = [index.rootId];
      member.scope_observation.members[0].memberships = [{ project_id: project }];
      return { index_id: id, result_pointer: '/members/' + position + '/result/structuredContent/hits/0',
        origin: { index_id: id, source_root_id: index.rootId, project_ids: [project],
          source_relative_path: member.hits[0].citation.path, publication_ref: { member: position } } };
    });
  }
  if (tool === 'airk_document_facts') for (const [position, { result }] of structuredContent.members.entries()) {
    const bound = result?.structuredContent.scope_observation?.members[0];
    if (bound) Object.assign(bound, { source_root_ids: [indexes.find(index => index.id === asked[position]).rootId], memberships: [{ project_id: project }] });
  }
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
function vscodeStub({ folders, trusted, appearance, choose, git }) {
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
    // The built-in Git extension. `git` gives its repositories, and without it VS Code has none.
    extensions: { getExtension: id => id === 'vscode.git' && git ? { isActive: true, exports: { getAPI: () => ({ repositories: git().map(row => ({
      rootUri: uri(local(row.root)), state: { indexChanges: [], mergeChanges: [], workingTreeChanges: row.changed.map(file => ({ status: 5, uri: uri(path.join(local(row.root), file)) })) } })) }) } } : undefined },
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
  // The folders of the fixture are only names, so each is its own real path.
  const files = { ...original.call(Module, 'node:fs/promises'), realpath: async folder => folder };
  Module._load = function (name, ...rest) { return name === 'vscode' ? vscode : name === 'node:fs/promises' ? files : original.call(this, name, ...rest); };
  try {
    return { ...require('../../out/workbench/index.js'), ...require('../../out/airkctl/features/windowScope.js') };
  } finally { Module._load = original; }
}

/** The catalog names a revision for each part of a row. */
const REVISIONS = { revision: 1, definition_revision: 1, source_revision: 1, scope_revision: 1, defaults_revision: 1, default_indexes: [] };
const ready = { kind: 'ready', version: '1.9.1', capabilities: [], disabled: [], signature: 'signed' };

/**
 * Opens the Workbench in a window that searches the project, and runs `exercise` with a person on its page.
 * `answer(tool, arguments, argv)` and `control(method)` see each AIRK read first, and `owner(request)` each request to the
 * agent helper. They can wait before they answer. `live` connects the window to a private service instead: its
 * `connect(load)` gives the session, made with the extension's own modules, and `scope` what the window searches.
 */
export async function withEditor(exercise, { answer = () => undefined, control = () => undefined, owner, choose, folders = [workspace], trusted = true,
  git, searched = true, scopeIndexes, select, live, state = ready, project: opened, size = { width: 1280, height: 800 }, setup } = {}) {
  const appearance = { mode: 'dark' }, stub = vscodeStub({ folders: folders.map(local), trusted, appearance, choose, git });
  const { registerWorkbenchVscode, WindowScope, libraryCommands } = loadExtension(stub.vscode);
  // The session measures each request before it goes out, so a test meets the same limit as a window does.
  const { encodeBody } = require(out + 'airkctl/session.js');
  const reads = [], requests = [], output = [], events = new stub.vscode.EventEmitter();
  const session = live ? live.connect(name => require(out + name)) : {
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
    async scopeSelect(selection) { return select?.(selection) ?? { status: 'scope', scope_identity: scopeIdentity, catalog_revision: selection.expected_catalog_revision, expires_at_ms: Date.now() + 3_600_000 }; },
    async scopeRelease() { return { status: 'scope_released' }; },
    async invoke(argv, { signal } = {}) {
      assert.deepEqual(argv.slice(0, 2), ['tools', 'call'], 'the Workbench makes only tool calls');
      const tool = argv[2], args = JSON.parse(argv[argv.indexOf('--args') + 1]);
      reads.push({ tool, args });
      const reply = await answer(tool, args, argv) ?? readReply(tool, args);
      if (signal?.aborted) throw Error('The read was cancelled.');
      return reply.class ? reply : { class: 'success', exitCode: 0, stdout: JSON.stringify(local(reply)), stderr: '' };
    },
    async connectWorkbench() {
      if (!owner) throw Error('This window has no agent helper.');
      return { hello: { status: 'hello', owner_id: owner.id, lease_ms: 0 }, current: () => !session.closed,
        async request(request) { encodeBody('00'.repeat(16), request); requests.push(request); return owner.answer(request); } };
    },
  };
  const scope = live ? new WindowScope(session, () => session.hello?.capabilities, { get: () => undefined, update: async () => {} },
    () => live.installation, () => {}, libraryCommands(session))
    : new WindowScope(session, () => ['session/2', 'tools/1', 'window-scope/1'], { get: () => undefined, update: async () => {} },
      () => ({ command: 'airk', installDir: 'install', root: local(workspace) }));
  if (live) {
    // The first reply says what this service can do.
    await session.control('health');
    await scope.readSearchScope();
    await scope.applySearchScope(live.scope);
  } else if (searched) {
    await scope.readSearchScope();
    await scope.applyManagementSelection({ project_ids: [project], index_ids: scopeIndexes }, { namespace, revision });
  }
  const host = { windowScope: scope, trusted: () => trusted, ensureWorkspaceScope: async () => {} };
  const airkctl = { session, state, checkForCommand: async () => airkctl.state };
  const store = new Map(), context = { extensionUri: stub.vscode.Uri.file(local(workspace)), subscriptions: [],
    globalState: { get: key => store.get(key), update: async (key, value) => { store.set(key, value); } } };
  // `setup` stands for the Setup view's reads: `step()` names what the window still needs, and `changed` says when it changes.
  const workbench = registerWorkbenchVscode(context, host, airkctl, { appendLine: line => output.push(line) }, undefined, setup);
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
    await exercise({ browser, user: person(browser), panel, scope, host, airkctl, session, reads, requests, output, events, store, workbench, ...stub,
      open: value => stub.commands.get('airk.workbench2.open')(value) });
    await delivered;
    assert.deepEqual(violations, [], 'the page stays within its Content Security Policy');
    assert.deepEqual(failures, [], 'the page takes every message of the extension');
  } finally {
    if (!live) session.closed = true;
    workbench.dispose();
    for (const panel of stub.panels) panel.deliver = undefined;
    try { await browser?.close(); } finally { if (server) await closeFixtureServer(server); }
  }
}

/**
 * A catalog that changes while the window is open, as Management changes it. Each change gives the whole catalog a new
 * revision, and the session of the window then reads under a new scope identity without saying so. `left` holds the
 * indexes that are no longer in the project, and `hold` one read that waits.
 */
export function livingWindow({ answer: reply = () => undefined, control: own = () => undefined } = {}) {
  const state = { revision, left: new Set(), roots: new Map(), names: new Map(), hold: undefined, deaf: false, checks: 0, selects: [] };
  const identity = at => at === revision ? scopeIdentity : digestOf('window scope at ' + at);
  const current = value => {
    if (Array.isArray(value)) return value.map(current);
    if (!value || typeof value !== 'object') return value;
    const row = Object.fromEntries(Object.entries(value).map(([key, item]) => [key, current(item)]));
    if (row.scope_identity === scopeIdentity) row.scope_identity = identity(state.revision);
    if (row.catalog_revision === revision) row.catalog_revision = state.revision;
    return row;
  };
  return Object.assign(state, {
    identity,
    /** A change to a project that this window does not search. */
    otherProjectChanges() { state.revision++; },
    options: {
      select(selection) {
        state.selects.push(selection);
        return selection.expected_catalog_revision === state.revision
          ? { status: 'scope', scope_identity: identity(state.revision), catalog_revision: state.revision, expires_at_ms: Date.now() + 3_600_000 }
          : { status: 'refused', code: 'scoped_read_unavailable' };
      },
      async control(method) {
        if (state.deaf) return { status: 'failure', code: 'service_unavailable' };
        const special = await own(method);
        if (special !== undefined) return special;
        const { catalog_detail: detail, catalog_page: page } = method, expected = (detail ?? page?.request)?.expected_catalog_revision;
        if (!detail && !page) return undefined;
        if (page?.request.kind === 'projects' && expected === null) state.checks++;
        if (expected !== null && expected !== undefined && expected !== state.revision) return { status: 'failure', code: 'catalog_revision_changed' };
        if (detail?.entity.kind === 'project') return { status: 'catalog_detail', detail: { namespace, revision: state.revision, item: { kind: 'project', value: { id: project, name: 'Developer fixtures' } } } };
        const answered = respond(detail ? 'catalog.detail' : 'catalog.page', method, true), body = detail ? answered.detail : answered.page;
        for (const item of body.items ?? [body.item]) {
          Object.assign(item.value, REVISIONS);
          if (item.kind === 'source' && state.roots.has(item.value.id)) item.value.canonical_path = state.roots.get(item.value.id);
          if (item.kind === 'index' && state.names.has(item.value.id)) item.value.name = state.names.get(item.value.id);
        }
        if (page?.request.kind === 'memberships') body.items = body.items.filter(item => !state.left.has(item.value.index_id));
        body.revision = state.revision;
        return local(detail ? { status: 'catalog_detail', ...answered } : answered);
      },
      async answer(tool, args) {
        const said = await reply(tool, args) ?? readReply(tool, args), held = state.hold;
        if (held && held.tool === tool) { state.hold = undefined; held.reached?.(); await held.until; }
        const { structuredContent } = said;
        return structuredContent && !said.isError ? toolResult(current(structuredContent)) : said;
      },
    },
  });
}

export const ownerId = '90'.repeat(16);
export const permissionId = '10'.repeat(16);
export const budget = 8192;

export function permissionReview(agent, revision = 'rev-1', {
  saved = null, level = saved ?? 'automatic', source = saved ? 'saved' : 'factory',
  effective = level, acknowledged = true,
} = {}) {
  return {
    policy: { agent, saved_level: saved, full_access_acknowledged: acknowledged, settings_revision: revision },
    requested: { level, source },
    effective,
    acknowledgement_required: level === 'full_access' && !acknowledged,
    warning: 'Full access lets the agent edit files and run commands without asking.',
    action_token: revision + '-token',
  };
}

export const codex = {
  adapter_id: 'codex', adapter_version: '1.1', available: true, executable: 'C:\\Tools\\codex.exe',
  destination: 'Codex · OpenAI', billing: 'unknown', children_available: false,
  edit_modes: ['ask_before_editing', 'automatic', 'read_only'], write_root_enforced: false,
  status_label: 'ChatGPT account',
  permission: permissionReview('codex', 'rev-1'),
};

export const claude = {
  adapter_id: 'claude', adapter_version: '1.0', available: true, executable: 'C:\\Tools\\claude.exe',
  destination: 'Claude Code · Anthropic', billing: 'unknown', children_available: false,
  edit_modes: ['ask_before_editing', 'automatic', 'read_only'], write_root_enforced: false,
  status_label: 'Claude subscription',
  permission: permissionReview('claude', 'rev-1'),
};

export const codexSignedOut = {
  ...codex, available: false, edit_modes: [],
  status_label: 'Not signed in. Run `codex login` to sign in.',
};

const edited = ({ original_text, edit }) => edit === 'original' ? original_text
  : edit.replace ?? Buffer.from(original_text).subarray(edit.trim.start, edit.trim.end).toString();

export const attachmentOf = draft => {
  const items = draft.evidence.filter(row => !row.removed);
  return !draft.context_enabled || !items.length ? '' : JSON.stringify({
    schema: 'airk.workbench.attachment/1',
    items: items.map(row => ({ origin: row.origin, lines: row.lines, state: 'original', text: edited(row) })),
  });
};

export const digestOf = text => createHash('sha256').update(text).digest('hex');

export function trailEvent({ id, indexId = indexes[0].id, sessionId = 'ses_' + '11'.repeat(16), turnId, event,
  witness = 'workbench_host', publication = indexes[0].publication.token }) {
  return { disclosed_capture: 'outline', row: { id, index_id: indexId, session_id: sessionId, turn_id: turnId,
    witness: { kind: witness }, gaps: [], publication, event } };
}

export function trailPage({ indexId = indexes[0].id, sessionId = 'ses_' + '11'.repeat(16), events = [], nextCursor = null } = {}) {
  return toolResult({
    schema: 'airk.workbench.trail-query/1',
    result: { index_id: indexId, session_id: sessionId, disclosed_capture: 'outline',
      status: events.length ? 'found' : 'empty', recording: 'on', events, gaps: [], unavailable: [], next_cursor: nextCursor },
  });
}

/**
 * Stateful I2 owner channel matching editorFixture's `{ id, answer(request) }` contract.
 * `override(method, body, defaultReply)` can hold, refuse (`{ status: 'refused', code, retryable }`),
 * throw (to test lost replies / WorkbenchSendUnconfirmedError), or replace any reply.
 */
export function ownerChannel({
  id = ownerId,
  clients = [codex],
  override = () => undefined,
} = {}) {
  const calls = [];
  let sequence = 0, clickSeq = 0, revisionSeq = 1;
  const events = [];
  const state = {
    clients: structuredClone(clients),
    phase: 'streaming', terminal: null, stop: 'running', failure: undefined, gap: false,
    recordingAddress: undefined, prepared: undefined, conversationId: '', clickId: '', packet: undefined,
    adapterId: clients[0]?.adapter_id ?? 'codex', editMode: 'automatic',
  };

  const of = method => calls.filter(call => call.method === method).map(call => call.body);
  const turn = () => {
    const client = state.clients.find(row => row.adapter_id === state.adapterId) ?? codex;
    const readOnly = state.editMode === 'read_only';
    return {
      phase: state.phase, terminal_kind: state.terminal, stop_status: state.stop,
      uncertain_reason: null, vendor_session_id: null, vendor_turn_id: null,
      ...(state.failure ? { agent_failure: state.failure } : {}),
      ...(state.recordingAddress ? { recording_address: state.recordingAddress } : {}),
      receipt: {
        owner_id: id, adapter_id: state.adapterId, adapter_version: client.adapter_version, allow_subagents: false, child_limit: 0,
        conversation_id: state.conversationId, click_id: state.clickId,
        destination: client.destination, effective_edit_mode: state.editMode, executable: client.executable,
        history: { kind: 'fresh' }, intended_write_folder: readOnly ? null : (state.prepared?.working_directory ?? local(workspace)),
        packet_id: state.packet?.packet_id ?? '9a'.repeat(16), packet_sha256: state.packet?.packet_sha256 ?? digestOf(''),
        process_owner_id: 'a'.repeat(32), read_scope_id: state.prepared?.captured_scope?.selection?.scope_identity ?? scopeIdentity,
        turn_kind: readOnly ? 'read_only' : 'work',
      },
    };
  };

  function pushEvent(event) {
    const cursor = { owner_id: id, conversation_id: state.conversationId, click_id: state.clickId, sequence: ++sequence };
    if (event.kind === 'permission_request' && state.phase === 'streaming') state.phase = 'waiting_for_approval';
    if (event.kind === 'permission_resolved' && state.phase === 'waiting_for_approval') state.phase = 'streaming';
    if (event.kind === 'turn') Object.assign(state, { phase: event.turn.phase, terminal: event.turn.terminal_kind, stop: event.turn.stop_status });
    const full = { ...event, cursor };
    events.push(full);
    return full;
  }

  function defaultReply(method, body) {
    switch (method) {
      case 'capabilities':
        return { status: 'capabilities', clients: structuredClone(state.clients) };
      case 'review_permission': {
        const client = state.clients.find(row => row.adapter_id === body.agent);
        const current = client?.permission ?? permissionReview(body.agent, 'rev-' + revisionSeq);
        const review = body.draft
          ? { ...current, requested: { level: body.draft, source: 'draft' }, effective: body.draft,
              acknowledgement_required: body.draft === 'full_access' && !current.policy.full_access_acknowledged }
          : current;
        return { status: 'permission_reviewed', review: structuredClone(review) };
      }
      case 'update_permission': {
        const client = state.clients.find(row => row.adapter_id === body.agent);
        const prior = client?.permission ?? permissionReview(body.agent, 'rev-' + revisionSeq);
        const rev = 'rev-' + (++revisionSeq);
        let saved = prior.policy.saved_level, ack = prior.policy.full_access_acknowledged;
        if (body.change.action === 'save') saved = body.change.level;
        if (body.change.action === 'clear') saved = null;
        if (body.change.action === 'acknowledge_full_access') ack = true;
        if (body.change.action === 'revoke_full_access') ack = false;
        const next = permissionReview(body.agent, rev, { saved, acknowledged: ack });
        if (client) client.permission = next;
        return { status: 'permission_reviewed', review: structuredClone(next) };
      }
      case 'prepare_turn': {
        state.prepared = body;
        const { draft } = body, attachment = attachmentOf(draft), bytes = Buffer.byteLength(attachment);
        const packetId = '9a'.repeat(15) + String(++clickSeq).padStart(2, '0');
        const client = state.clients.find(row => row.adapter_id === body.adapter_id) ?? state.clients[0];
        const request = {
          schema: 'airk.workbench.turn-request/1', packet_id: packetId, read_scope_id: draft.read_scope_id,
          destination: client.destination, prompt: draft.prompt,
          history: draft.history.filter(row => row.choice === 'keep').map(row => row.entry),
          skill: draft.skill, context_enabled: draft.context_enabled,
          attachment_budget_bytes: draft.attachment_budget_bytes, attachment_utf8: attachment,
          packet_sha256: digestOf(attachment),
        };
        const omissions = draft.evidence.filter(row => row.removed).map(row => ({ item_id: row.id, reason: 'user_removed', secret_rule: null }));
        const receipt = {
          packet_id: packetId, draft_revision: body.viewed_revision, destination: client.destination,
          packet_sha256: request.packet_sha256, attachment_bytes: bytes, attachment_budget_bytes: draft.attachment_budget_bytes,
          context_enabled: draft.context_enabled, omissions,
          included_item_ids: attachment ? draft.evidence.filter(row => !row.removed).map(row => row.id) : [],
        };
        const preview_binding = {
          scope: body.captured_scope,
          publication_vector: {
            authority: 'ef'.repeat(32), observed_from_unix_ms: 100, observed_to_unix_ms: 110,
            members: body.captured_scope.index_ids.map(index_id => ({ index_id, state: 'unpublished' })),
          },
        };
        return {
          status: 'turn_prepared', billing: 'unknown', preview_binding,
          binding: {
            adapter_id: client.adapter_id, adapter_version: client.adapter_version, destination: client.destination,
            executable: client.executable, working_directory: body.working_directory,
            intended_write_folder: body.turn_kind === 'read_only' ? null : body.working_directory,
            history: body.history, turn_kind: body.turn_kind, effective_edit_mode: body.edit_mode,
            ...(body.permission_revision ? { permission_revision: body.permission_revision } : {}),
          },
          result: { schema: 'airk.workbench.turn-result/1', outcome: { status: 'ready', request, receipt } },
        };
      }
      case 'workbench_admission_claim':
        return { status: body.scope_changed ? 'workbench_admission_revoked' : 'workbench_admission_held' };
      case 'send':
        events.length = 0; sequence = 0;
        Object.assign(state, {
          conversationId: body.conversation_id, clickId: body.click_id, packet: body.packet,
          adapterId: body.adapter_id, editMode: body.edit_mode,
          phase: 'streaming', terminal: null, stop: 'running', failure: undefined, gap: false,
        });
        return { status: 'turn', turn: turn() };
      case 'read': {
        const after = body.cursor?.sequence ?? 0;
        const slice = events.filter(item => item.cursor.sequence > after);
        const next_cursor = slice.at(-1)?.cursor ?? body.cursor ?? null;
        return { status: 'turn_read', turn: turn(), events: slice, next_cursor, gap: state.gap };
      }
      case 'decide_permission':
        return { status: 'permission_relayed', permission_id: body.permission_id };
      case 'stop':
        Object.assign(state, { phase: 'terminal', terminal: 'cancelled', stop: 'stopped' });
        return { status: 'turn', turn: turn() };
      case 'renew_owner':
        return { status: 'owner_renewed', lease_ms: 0 };
      case 'close_owner':
        return { status: 'owner_closed' };
      default:
        return { status: 'refused', code: 'unexpected_request', retryable: false };
    }
  }

  async function answer(request) {
    const [method] = Object.keys(request);
    const body = request[method];
    calls.push({ method, body });
    const custom = await override(method, body, () => defaultReply(method, body));
    return custom !== undefined ? custom : defaultReply(method, body);
  }

  return { id, answer, state, calls, of, pushEvent, turn, prepared: () => state.prepared };
}

export const withEditorTurns = (owner, exercise, options = {}) =>
  withEditor(exercise, { ...options, owner });
