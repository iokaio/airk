// SPDX-License-Identifier: Apache-2.0
// One page of the extension in Chromium, as VS Code shows it: the compiled
// document, the message host, the Admin host and the evidence relay of the
// extension. Only the native session answers from hand-written replies. The
// tests and scripts/ui-review/editor-captures.mjs share it.
import { createServer } from 'node:http';
import { once } from 'node:events';
import { createRequire } from 'node:module';
import { answer as investigate, ids, paymentsGroup, revisions } from '../../../admin/test/evidenceFixture.mjs';
import { PATIENCE_MS, person } from '../../../admin/test/person.mjs';
import { answer as administer, payments } from '../../../admin/test/shellFixture.mjs';
import { closeFixtureServer } from '../../../ui/test/browserHarness.mjs';

const require = createRequire(import.meta.url), out = '../../out/';
const { Page, document: pageDocument } = require(out + 'views/page.js'), { AdminUiHost } = require(out + 'adminUiHost.js'), { relayRead } = require(out + 'evidence.js');
const { SessionError } = require(out + 'airkctl/session.js'), { fakeVscode, withVscode } = require(out + 'test/fakeVscode.js');

const INSTANCE = '1c'.repeat(16), REVIEWED = new Set(['catalog.preview', 'catalog.source_draft', 'catalog.index_setup_draft']);
export const RUNNING = { kind: 'ready', sentence: 'AIRK 1.9.201 is running.', starting: false, instance: INSTANCE };
export const SET_UP = { offer: 'connected', bundle: 'present', platform: 'Windows', sentence: 'AIRK 1.9.201 is running.', update: false, installed: { version: '1.9.201', program: 'C:\\Users\\Public\\airk\\program' }, step: { kind: 'idle' } };
const kindOf = theme => ({ dark: 'vscode-dark', light: 'vscode-light', contrast: 'vscode-high-contrast', 'contrast-light': 'vscode-high-contrast vscode-high-contrast-light' })[theme];
// VS Code inserts these webview defaults before the page's own styles.
const FORMATTED_TEXT_DEFAULTS = `
  a code { color: var(--vscode-textPreformat-foreground); text-decoration: underline; }
  code { color: var(--vscode-textPreformat-foreground); background-color: var(--vscode-textPreformat-background); padding: 1px 3px; border-radius: 4px; }
  pre code { background-color: transparent; padding: 0; }
  kbd { box-shadow: inset 0 -1px 0 #888; vertical-align: middle; }
`;
/** The colours that VS Code gives to a page, for its four kinds of theme. */
const COLOURS = {
  dark: ['#1f1f1f', '#cccccc', '#4daafc', 'transparent', '#0078d4'], light: ['#ffffff', '#3b3b3b', '#005fb8', 'transparent', '#005fb8'],
  contrast: ['#000000', '#ffffff', '#21a6ff', '#6fc3df', '#f38518'], 'contrast-light': ['#ffffff', '#292929', '#0f4a85', '#0f4a85', '#006bbd'],
};
const variables = theme => { const [background, ink, link, border, focus] = COLOURS[theme];
  return Object.entries({ 'editor-background': background, foreground: ink, 'textLink-foreground': link, contrastBorder: border, contrastActiveBorder: focus, focusBorder: focus, errorForeground: theme === 'contrast' ? '#f48771' : '#b5200d', 'font-family': 'Segoe UI, sans-serif' })
    .map(([name, value]) => `--vscode-${name}: ${value}`).join('; '); };

/** The Payments investigation, for the Workbench. */
const published = id => ({ schema: 'airk.status/2', index_state: 'available', files: 214, freshness: { state: 'current', checked_unix_ms: Date.now() - 40_000 }, publication: { token: revisions[Object.keys(revisions).find(name => ids[name] === id)] } });
export const investigation = (more = {}) => ({
  answer: (operation, body, state) => operation === 'indexes.status' ? { status: 'index_status', result: { isError: false, structuredContent: published(body.index_id) } } : investigate(operation, body, state),
  folders: ['exporter', 'specs', 'importer', 'work'], groups: [paymentsGroup], ...more });
/** The folders and the group of the Admin studies. */
export const administration = (state = payments()) => Object.assign(state, { answer: administer, revision: 41, instance: INSTANCE, signIn: false, ...state });

/**
 * Opens one page. `exchange(operation, body, call)` can answer a call itself with a result, a `refusal(…)`,
 * `{cut:true}` when the session ends after the request, `{drop:true}` when the service is away, or a promise of one of them.
 * `onAsk(question, signal, admin, read)` can answer a question of the page itself, such as Open original. `admin(request)`
 * is a call in the Admin session that the page has opened, and `read(request)` a read through the evidence relay.
 * `early` are messages that wait for the page while it loads. The page then draws its frames late, as in a busy window.
 * `session` is a real window session instead, for scripts/ui-review/editor-journey.mjs.
 */
export async function editorPage(browser, name, { state, view = {}, theme = 'dark', size = { width: 340, height: 720 }, scale = 1, path = '', preferences = null, kept = null, active = null, exchange, onAction, onAsk, early = [], session: live } = {}) {
  const service = state ?? (name === 'workbench' ? investigation() : administration()), calls = [], actions = [], asks = [], log = [], copied = [], outgoing = [];
  const window = { appearance: 'editor', service: RUNNING, setup: SET_UP, ...view };
  let receive = () => {}, prefer = preferences, closed = false;

  async function reply(operation, body, signal) {
    const call = { operation, body, signal };
    calls.push(call);
    return await exchange?.(operation, body, call) ?? service.answer(operation, body, service);
  }
  /** One Admin session for each process of the service. */
  let identity = { serviceInstance: INSTANCE };
  const same = () => { const now = window.service.instance; if (now && now !== identity.serviceInstance) identity = { serviceInstance: now }; return identity; };
  /** The Admin session ends, and the same process opens the next one. */
  const endSession = () => { identity = { serviceInstance: identity.serviceInstance }; };
  const session = live ?? {
    get hello() { return same(); }, captureAdmin: same, adminCurrent: held => held === same(), alignAdminService() {}, async adminClose() {},
    async adminCall(_held, operation, body, { onStatus }) {
      const result = await reply(operation, body);
      const send = (httpStatus, value) => { onStatus?.(httpStatus); return { httpStatus, body: JSON.stringify({ schema: 'airk-admin/1', ...value }) }; };
      if (result === undefined) return send(404, { ok: false, error: { code: 'admin_operation_unknown', class: 'refused', retryable: false } });
      if (result.drop || result.cut) throw new SessionError('session_closed', result.cut === true);
      if (result.error) return send(result.httpStatus ?? 409, { ok: false, error: result.error });
      return send(200, { ok: true, operation, result, ...(REVIEWED.has(operation) ? { review: '0c'.repeat(16) } : {}) });
    },
    async control(method, _deadline, signal) {
      if (method === 'health') return {};
      const [kind] = Object.keys(method);
      const operation = kind === 'evidence_read' ? 'evidence.read' : kind === 'location_tree' ? 'evidence.locations' : kind;
      const result = await reply(operation, method[kind].request, signal);
      if (result === undefined) return { status: 'failure', code: 'control_method_refused' };
      if (result.cut) throw new SessionError('session_closed', true);
      if (result.drop) return { status: 'failure', code: 'service_unavailable' };
      return result.error ? result.error.native ?? { status: 'failure', code: result.error.code } : result;
    },
  };
  const admins = new AdminUiHost(session);
  const context = () => ({ epoch: 1, ready: window.service.kind === 'ready', trusted: true, nativeEnabled: true, serviceInstance: window.service.instance });
  const host = {
    state: () => window, preferences: () => prefer, activeFile: () => active, log: line => { log.push(line); }, admin: request => admins.request(request, context),
    async ask(question, signal) {
      asks.push(question);
      const own = await onAsk?.(question, signal, request => admins.request(request, context), request => relayRead(session, 'evidence', request, signal, code => log.push(code)));
      if (own !== undefined) return own;
      switch (question.kind) {
        case 'evidence': case 'tree': case 'expression': {
          const answer = await relayRead(session, question.kind, question.request, signal, question.kind === 'expression' ? undefined : code => log.push(code));
          // As the window does, before discovery finds the new process.
          if (answer.kind === 'restarted') page.post({ type: 'restarted' });
          return answer;
        }
        case 'agent-setup': return { kind: 'no_session' };
        case 'copy': copied.push(question.text); return true;
        case 'open-original': return { opened: true };
        default: return true;
      }
    },
    async act(action) {
      actions.push(action);
      if (action.kind === 'appearance') change({ appearance: action.value });
      if (action.kind === 'preferences') prefer = action.value;
      await onAction?.(action, change);
    },
  };
  const surface = { html: '', options: null, onDidReceiveMessage: listener => { receive = listener; return { dispose() {} }; }, postMessage: async message => { outgoing.push(message); return true; } };
  const page = new Page(name, surface, host, path);
  /** The window changes its state, as the extension does. */
  const change = next => { Object.assign(window, next); page.post({ type: 'state', state: { ...window } }); };

  const server = createServer((_request, response) => {
    // VS Code puts its theme on the document before the page's script runs.
    const html = surface.html.replace('<html lang="en">', `<html lang="en" style="${variables(theme)}; --vscode-textPreformat-foreground: #ff82ad; --vscode-textPreformat-background: #383838">`)
      .replace(/(<style nonce="[^"]+">)/, `$1${FORMATTED_TEXT_DEFAULTS}`)
      .replace('<body class="', `<body class="${kindOf(theme)} `);
    response.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(html);
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  await browser.call('Emulation.setDeviceMetricsOverride', { ...size, deviceScaleFactor: scale, mobile: false });
  await browser.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
  const { identifier } = await browser.call('Page.addScriptToEvaluateOnNewDocument', { source: `
    window.editorSent = []; window.editorState = ${JSON.stringify(kept)}; window.editorErrors = [];
    ${early.length ? 'window.requestAnimationFrame = callback => setTimeout(() => callback(performance.now()), 500);' : ''}
    addEventListener('error', event => editorErrors.push(event.message)); addEventListener('unhandledrejection', event => editorErrors.push(String(event.reason)));
    addEventListener('securitypolicyviolation', event => editorErrors.push(event.violatedDirective + ' ' + event.blockedURI));
    window.acquireVsCodeApi = () => { window.acquireVsCodeApi = undefined; return { postMessage: message => editorSent.push(structuredClone(message)), getState: () => editorState, setState: value => { editorState = structuredClone(value); } }; };` });
  /** Carries the messages in both directions. */
  async function exchangeMessages() {
    for (const message of await browser.evaluate('window.editorSent?.splice(0) ?? []')) receive(message);
    await new Promise(resolve => setImmediate(resolve));
    if (outgoing.length) await browser.evaluate(`for (const data of ${JSON.stringify(outgoing.splice(0))}) dispatchEvent(new MessageEvent('message', { data })); true`);
  }
  for (const message of early) page.post(message);
  const { errorText } = await browser.call('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/` });
  if (errorText) throw new Error(`The browser did not load the page: ${errorText}`);
  const user = person(browser, { between: exchangeMessages });
  await user.see(`document.querySelector('#app')?.childElementCount > 0`);
  return {
    user, page, calls, actions, asks, log, copied, service, window, change, endSession, exchangeMessages,
    /** Waits until the window has got what the page sent. */
    async until(done) { for (const end = Date.now() + PATIENCE_MS; !done();) { if (Date.now() > end) throw new Error(`The page did not send it: ${done}`); await user.see('true'); } },
    says: words => user.see(`document.body.innerText.replace(/\\s+/g, ' ').includes(${JSON.stringify(words)})`),
    text: () => browser.evaluate(`document.body.innerText.replace(/\\s+/g, ' ').trim()`),
    focused: () => browser.evaluate(`(document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.innerText ?? '').replace(/\\s+/g, ' ').trim()`),
    sent: operation => calls.filter(call => call.operation === operation).map(call => call.body),
    kept: () => browser.evaluate('window.editorState'),
    errors: () => browser.evaluate('window.editorErrors'),
    /** The editor changes its theme while the page is open. */
    theme: next => browser.evaluate(`document.documentElement.style.cssText = ${JSON.stringify(variables(next))}; document.body.className = ${JSON.stringify(`${kindOf(next)} view-${name}`)}; true`),
    async close() { if (closed) return; closed = true; page.dispose(); await browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier }); await closeFixtureServer(server); },
  };
}
/** Open original of the extension, for `onAsk`. Only the editor is a stand-in: it notes in `opened` and `messages` what it was asked to show. */
export function originals() {
  const editor = fakeVscode(), { openOriginal } = withVscode(editor, () => require(out + 'original.js'));
  return { editor, onAsk: (question, signal, admin, read) => question.kind !== 'open-original' ? undefined : openOriginal(question, signal, { read,
    async catalog(request) {
      const { reply } = await admin({ v: 1, type: 'admin.call', requestId: 'original', epoch: 1, operation: 'catalog.page', payload: { body: { catalog_page: { request } } } }), envelope = JSON.parse(reply.body);
      return envelope.ok ? envelope.result.page : null;
    } }) };
}
/** The visible control with this exact name. */
export const control = (name, within = 'document') => `[...${within}.querySelectorAll('button, a[href], input, select, summary, [role=menuitem], [role=menuitemradio]')].filter(node => node.checkVisibility()).find(node => (node.getAttribute('aria-label') ?? node.innerText).trim().replace(/\\s+/g, ' ') === ${JSON.stringify(name)} || node.labels?.[0]?.innerText.trim() === ${JSON.stringify(name)})`;
/** A reply that the test gives when it wants to. */
export function held() {
  const gate = {};
  gate.reply = new Promise(resolve => { gate.release = resolve; });
  return gate;
}
/** Internal names that no user should meet: identifiers, tokens, operation and error codes, raw JSON. */
export const INTERNAL = /\b(?:idx|prj|src|rule|job)_[0-9a-f]|airk-r1:|[0-9a-f]{32}|\b(?:evidence|catalog|jobs|indexes)\.(?:read|locations|page|preview|apply|enqueue|get|status)\b|\b[a-z_]+_(?:unavailable|required|unknown|malformed|continuation|expired|budget|indexed|request)\b|[{[]"|\b(?:undefined|null|NaN)\b|\[object /;
/** The visible controls and headings that reach past the side of the page, and a page that scrolls sideways. */
export const overflow = browser => browser.evaluate(`(() => {
  const root = document.documentElement, past = root.scrollWidth > innerWidth ? ['the page is ' + root.scrollWidth + ' wide'] : [];
  const scrolls = node => { for (let at = node.parentElement; at; at = at.parentElement) if (/auto|scroll/.test(getComputedStyle(at).overflowX) && at.scrollWidth > at.clientWidth && at.matches('pre, table, .ev-code, .ev-sheet, [class*=code], [class*=sheet]')) return true; return false; };
  for (const node of (document.querySelector('dialog[open]') ?? document).querySelectorAll('button, a[href], input, select, h1, h2, h3, p')) {
    const { left, right, width } = node.getBoundingClientRect();
    if (node.checkVisibility() && width > 1 && (right > innerWidth + 1 || left < -1) && !scrolls(node)) past.push((node.getAttribute('aria-label') ?? node.innerText ?? node.tagName).slice(0, 60) + ' ' + Math.round(left) + '-' + Math.round(right));
  }
  return past;
})()`);
