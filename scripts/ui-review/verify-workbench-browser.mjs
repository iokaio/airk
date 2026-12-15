// SPDX-License-Identifier: Apache-2.0
// Verify ordinary Workbench DOM actions while the Rust I4 fixture owns the real service.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { createReadStream, watch } from 'node:fs';
import { EventEmitter, once } from 'node:events';
import { spawn } from 'node:child_process';
import { createInterface } from 'node:readline';
import { mkdtemp, readFile, writeFile, realpath } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { JAVASCRIPT_SUPPORTED } from '../../packages/admin/build.mjs';
import { browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import { captureFixturePage } from './capture-fixture.mjs';
import { privateWorkbenchClientEnvironment } from './private-workbench-client.mjs';
import { seedSweepFiles, verifyBrowserControls } from './workbench-browser-control-sweep.mjs';
import { verifyConversationControls } from './workbench-conversation-controls.mjs';
import { isEntry, withoutEntry } from '../integrated-suite/browser-signin.mjs';

const expression = value => JSON.stringify(value);
const element = selector => 'document.querySelector(' + expression(selector) + ')';
const textButton = (label, selector = 'button') =>
  '[...document.querySelectorAll(' + expression(selector) + ')].find(node => node.getClientRects().length && ' +
  '(node.getAttribute("aria-label") ?? node.textContent.trim()) === ' + expression(label) + ')';
const enter = (selector, value) => `(() => {
  const control = ${selector};
  control.focus();
  control.value = ${expression(value)};
  control.dispatchEvent(new Event('input', {bubbles: true}));
})()`;

async function digest(path) {
  const hash = createHash('sha256');
  for await (const bytes of createReadStream(path)) hash.update(bytes);
  return hash.digest('hex');
}

const digestBytes = bytes => createHash('sha256').update(bytes).digest('hex');
const integrity = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');
const admin = new URL('../../packages/admin/', import.meta.url);

async function webAssets() {
  const { build } = createRequire(new URL('package.json', admin))('esbuild');
  const common = { absWorkingDir: fileURLToPath(admin), bundle: true, write: false, minify: true,
    banner: { js: '/* SPDX-License-Identifier: Apache-2.0 */', css: '/* SPDX-License-Identifier: Apache-2.0 */' },
    charset: 'utf8', logLevel: 'warning' };
  const result = await Promise.all([
    build({ ...common, entryPoints: ['src/main.tsx'], format: 'esm', platform: 'browser',
      target: ['es2022'], supported: JAVASCRIPT_SUPPORTED, sourcemap: false, legalComments: 'eof',
      jsx: 'automatic', jsxImportSource: 'preact', define: { 'process.env.NODE_ENV': '"production"' } }),
    build({ ...common, entryPoints: ['src/browser.css'] }),
  ]);
  const [js, css] = result.map(outputs => Buffer.from(outputs.outputFiles[0].contents));
  const paths = { js: '/admin/assets/app.' + digestBytes(js).slice(0, 8) + '.js',
    css: '/admin/assets/app.' + digestBytes(css).slice(0, 8) + '.css' };
  const html = Buffer.from((await readFile(new URL('src/index.html', admin), 'utf8')).replace(/\r\n/g, '\n')
    .replace('{{APP_JS}}', paths.js).replace('{{APP_JS_SRI}}', integrity(js))
    .replace('{{APP_CSS}}', paths.css).replace('{{APP_CSS_SRI}}', integrity(css)));
  const files = new Map([[paths.js, { bytes: js, mime: 'text/javascript; charset=utf-8' }],
    [paths.css, { bytes: css, mime: 'text/css; charset=utf-8' }]]);
  const manifest = { 'index.html': digestBytes(html), [paths.js]: digestBytes(js), [paths.css]: digestBytes(css) };
  return { files, html, manifest, digest: digestBytes(qManifest(manifest)) };
}

function qManifest(manifest) {
  return JSON.stringify(Object.fromEntries(Object.entries(manifest).sort(([left], [right]) => left.localeCompare(right))));
}

async function startFixtureOwner(peer, expectedHash, { control, project, folder }) {
  assert.ok(isAbsolute(peer), 'Use an absolute deterministic owner executable');
  assert.match(expectedHash ?? '', /^[a-f0-9]{64}$/);
  assert.equal(await digest(peer), expectedHash, 'The deterministic Workbench owner hash differs');
  const environment = await privateWorkbenchClientEnvironment(await realpath(tmpdir()));
  const child = spawn(peer, ['--exact', 'workbench::host::tests::scope_owner_subprocess', '--ignored', '--nocapture'], {
    cwd: folder, windowsHide: true, shell: false, stdio: ['ignore', 'ignore', 'pipe'],
    env: { ...environment, AIRK_TEST_SCOPE_BROWSER_CONTROL: control, AIRK_TEST_SCOPE_BROWSER_PROJECT: project,
      AIRK_TEST_SCOPE_BROWSER_FOLDER: folder, AIRK_TEST_UI_PARITY_PERMISSIONS: '1' },
  });
  const closed = new Promise(resolve => child.once('close', () => resolve()));
  const said = [];
  const lines = createInterface({ input: child.stderr });
  const close = async () => {
    lines.close();
    if (child.exitCode === null && child.signalCode === null) child.kill();
    await closed;
  };
  const until = AbortSignal.timeout(12000);
  try {
    for (;;) {
      const [line] = await Promise.race([once(lines, 'line', { signal: until }), closed.then(() => [])]);
      if (line === 'scope-browser-helper-ready') {
        // Drain diagnostic output for the lifetime of the helper without recording secrets.
        lines.on('line', () => {});
        return { close, pid: child.pid, sha256: expectedHash };
      }
      if (!line) throw Error('The deterministic owner exited before it registered: ' + said.slice(-6).join(' '));
      said.push(line.slice(0, 300));
    }
  } catch (error) {
    await close();
    throw error;
  }
}

export async function run({ entry, project, client, control, folder, catalogRoot, receiptPath, sweepModes, startAgent = true }) {
  assert.match(project, /^prj_[a-f0-9]{32}$/);
  const temporary = await realpath(tmpdir());
  for (const candidate of [client, control, folder, catalogRoot]) {
    const child = relative(temporary, await realpath(candidate));
    assert.ok(child && !isAbsolute(child) && !child.startsWith('..' + sep), 'I4 path escaped its private temporary directory');
  }
  assert.equal(await realpath(client), join(dirname(await realpath(control)), 'program', 'runtime', 'airk.exe'));
  const service = join(dirname(client), 'airksvc.exe');
  const hashes = { client: await digest(client), service: await digest(service) };
  assert.match(process.env.AIRK_VERIFY_CLIENT_SHA256 ?? '', /^[a-f0-9]{64}$/);
  assert.match(process.env.AIRK_VERIFY_SERVICE_SHA256 ?? '', /^[a-f0-9]{64}$/);
  assert.deepEqual(hashes, { client: process.env.AIRK_VERIFY_CLIENT_SHA256,
    service: process.env.AIRK_VERIFY_SERVICE_SHA256 }, 'The staged fixture pair must match the verified build');
  assert.match(entry.origin, /^http:\/\/127\.0\.0\.1:[1-9][0-9]*$/);
  assert.ok(isEntry(entry.href, entry.origin), 'Expected a private local browser entry');
  const output = receiptPath ?? process.env.AIRK_WORKBENCH_BROWSER_RECEIPT;
  assert.ok(output && resolve(output) === output, 'Provide an absolute checked receipt path');
  const assets = await webAssets();
  const revision = process.env.AIRK_VERIFY_ASSET_COMMIT;
  assert.match(revision ?? '', /^[a-f0-9]{40}$/);
  const matches = new Map();
  const requests = [];
  const network = new EventEmitter();
  const checks = [];
  const downloads = await mkdtemp(join(temporary, 'workbench-downloads-'));
  async function downloaded(name, action) {
    assert.match(name, /^airk-[a-z0-9-]+\.(?:json|md)$/);
    const path = join(downloads, name);
    const events = watch(downloads);
    const signal = AbortSignal.timeout(9000);
    try {
      const changed = once(events, 'change', { signal });
      void changed.catch(() => {});
      await action();
      for (let next = changed; ; next = once(events, 'change', { signal })) {
        void next.catch(() => {});
        const result = await readFile(path).catch(error => {
          if (error.code !== 'ENOENT' && error.code !== 'EBUSY') throw error;
        });
        if (result) return { path, bytes: result };
        await next;
      }
    } finally { events.close(); }
  }
  const finalControls = process.env.AIRK_VERIFY_FINAL_CONTROLS === '1';
  const start = performance.now();
  let browser;
  let owner;
  let fetchFailure;
  const served = [];
  const substitution = new Set();
  async function fulfill(data) {
    const url = new URL(data.request.url);
    assert.equal(url.origin, entry.origin);
    assert.equal(data.request.method, 'GET');
    assert.equal(url.search, '');
    const asset = assets.files.get(url.pathname);
    if (asset) {
      await browser.call('Fetch.fulfillRequest', { requestId: data.requestId, responseCode: 200,
        responseHeaders: [{ name: 'Content-Type', value: asset.mime },
          { name: 'X-Content-Type-Options', value: 'nosniff' },
          { name: 'Cache-Control', value: 'no-store' }],
        body: asset.bytes.toString('base64') });
    } else {
      assert.ok(url.pathname.startsWith('/admin/spaces/') && data.resourceType === 'Document',
        'Only an ordinary Admin shell document may be substituted');
      if (data.responseStatusCode !== 200) {
        await browser.call('Fetch.continueResponse', { requestId: data.requestId });
        return;
      }
      const contentType = data.responseHeaders.find(row => row.name.toLowerCase() === 'content-type');
      assert.match(contentType?.value ?? '', /^text\/html/);
      const excluded = new Set(['content-length', 'content-encoding', 'etag']);
      await browser.call('Fetch.fulfillRequest', { requestId: data.requestId, responseCode: 200,
        responseHeaders: data.responseHeaders.filter(row => !excluded.has(row.name.toLowerCase())),
        body: assets.html.toString('base64') });
    }
    served.push(url.pathname);
  }
  browser = await browserHarness((event, data) => {
    if (event === 'Fetch.requestPaused') {
      const pending = fulfill(data).catch(error => { fetchFailure ??= error; });
      substitution.add(pending);
      void pending.finally(() => substitution.delete(pending));
    }
    if (event === 'Network.requestWillBeSent' && data.request.url.startsWith(entry.origin + '/admin/api/v1/spaces/')) {
      const target = new URL(data.request.url);
      const operation = /^\/admin\/api\/v1\/spaces\/prj_[a-f0-9]{32}\/call\/(project\.describe|search\.call|workbench\.record\.recipe|workbench\.record\.details|workbench\.record\.disposition|workbench\.result\.export|workbench\.prepare_turn)$/.exec(target.pathname)?.[1];
      if (operation && typeof data.request.postData === 'string') {
        const row = { id: data.requestId, operation, payload: data.request.postData };
        requests.push(row);
        matches.set(row.id, row);
      }
    } else if (event === 'Network.responseReceived') {
      const row = matches.get(data.requestId);
      if (row) row.http_status = data.response.status;
    } else if (event === 'Network.loadingFinished') {
      const row = matches.get(data.requestId);
      if (row) { row.ready = true; network.emit('completed'); }
    }
  });
  let predicate;
  const wait = async condition => {
    predicate = condition;
    if (fetchFailure) throw fetchFailure;
    await browser.observed(condition);
    if (fetchFailure) throw fetchFailure;
  };
  const click = async selector => {
    await wait('!!(' + selector + ') && !(' + selector + ').matches(\":disabled\")');
    await browser.evaluate('(' + selector + ').click()');
  };
  const fill = async (selector, value) => {
    await wait('!!(' + selector + ') && !(' + selector + ').disabled');
    await browser.evaluate(enter(selector, value));
  };
  const shown = (selector, value) =>
    wait('(' + selector + ')?.innerText.includes(' + expression(value) + ')');
  const navLink = label =>
    '[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a\')].find(node => node.getClientRects().length && node.querySelector(".wk-nav-label")?.textContent.trim() === ' + expression(label) + ')';
  const nav = async label => {
    await click(navLink(label));
    await wait('(' + navLink(label) + ')?.getAttribute("aria-current") === "page"');
    checks.push({ action: 'Rail to ' + label });
  };
  const publicCase = (action, fields = {}) => checks.push({ action, ...fields });
  const searchField = element('form[role=search] input[type=search]');
  const source = 'api/probe.rs';
  const needle = 'wb_probe';
  const missing = 'no-such-airk-workbench-control-marker';
  async function search(query) {
    await fill(searchField, query);
    // The page draws the start of a search in the next frame. Until then it still shows the previous answer.
    await browser.evaluate(searchField + '.form.requestSubmit(); new Promise(done => requestAnimationFrame(() => requestAnimationFrame(() => done(true))))');
    await wait('!document.querySelector("[data-help-action=search]:disabled") && !!document.querySelector(\'ul[aria-label="Search results"], .wk-task .empty, .wk-work [role=alert]\')');
  }
  async function compareRead(action, requestMatch, sentinel, after = 0) {
    const signal = AbortSignal.timeout(5000);
    let last;
    for (;;) {
      last = requests.slice(after).findLast(row => row.ready
        && (typeof requestMatch === 'function' ? requestMatch(row) : row.payload.includes(requestMatch)));
      if (last) break;
      await once(network, 'completed', { signal });
    }
    assert.equal(last.http_status, 200, 'Native read HTTP status');
    const { body, base64Encoded } = await browser.call('Network.getResponseBody', { requestId: last.id });
    const replyText = base64Encoded ? Buffer.from(body, 'base64').toString('utf8') : body;
    const reply = JSON.parse(replyText);
    assert.equal(reply.ok, true, 'Native call refused');
    assert.ok(reply.result && reply.result.result?.isError !== true, 'Native call did not return a successful result');
    assert.ok(!sentinel || replyText.includes(sentinel), 'Native result omitted the independently known fixture value');
    publicCase(action, { status: last.http_status, native_body_sha256: digestBytes(replyText) });
    return reply.result.result?.structuredContent ?? reply.result;
  }

  const failures = [];
  const selectedCases = new Set((process.env.AIRK_WORKBENCH_FINAL_BROWSER_CASES ?? '').split(',').filter(Boolean));
  const seededSession = process.env.AIRK_HOST_CONTROL_TRAIL_SESSION;
  async function check(action, work) {
    if (finalControls && selectedCases.size && !selectedCases.has(action)) return;
    try { await work(); }
    catch (error) {
      const visible = await browser.evaluate('({ title: document.title, path: location.pathname, headings: ' +
        '[...document.querySelectorAll("h1")].map(node => node.textContent), alerts: ' +
        '[...document.querySelectorAll("[role=alert]")].map(node => node.textContent.slice(0, 400)), tree: ' +
        'document.querySelector(".wk-project-tree")?.innerText.slice(0, 1200), menu: document.querySelector("nav[aria-label=\\"Workbench pages\\"]")?.innerText })').catch(() => undefined);
      const native = await Promise.all(requests.filter(row => row.ready).slice(-3).map(async row => {
        const answer = await browser.call('Network.getResponseBody', { requestId: row.id }).catch(() => undefined);
        if (!answer || answer.base64Encoded) return undefined;
        const value = JSON.parse(answer.body);
        const tool = JSON.parse(row.payload).method?.tools_call;
        const failure = value.error ?? value.result?.result?.structuredContent?.error;
        return { tool: tool?.tool, arguments: tool?.arguments, status: row.http_status,
          is_error: value.result?.result?.isError, code: failure?.code, message: failure?.message };
      })).catch(() => undefined);
      // A person's failed wait ends with what the page shows, so a long message keeps both ends.
      const message = withoutEntry(error.message);
      failures.push({ action, name: error.name, message: message.length > 2400 ? message.slice(0, 400) + ' … ' + message.slice(-2000) : message,
        predicate, visible, native });
    }
  }
  try {
    const sweep = sweepModes ?? new Set((process.env.AIRK_WORKBENCH_SWEEP ?? '').split(',').filter(Boolean));
    const peer = process.env.AIRK_VERIFY_OWNER_PEER;
    const startOwner = async () => { owner = await startFixtureOwner(peer, process.env.AIRK_VERIFY_OWNER_SHA256, { control, project, folder }); };
    // The conversation journey first sees the page without a helper, and starts the owner itself.
    if (sweep.has('conversation')) assert.ok(peer, 'The conversation journey needs the deterministic owner');
    else if (peer && startAgent) await startOwner();
    await browser.call('Network.enable');
    await browser.call('Page.setDownloadBehavior', { behavior: 'allow', downloadPath: downloads });
    await browser.call('Fetch.enable', { patterns: [
      { urlPattern: entry.origin + '/admin/spaces/*', resourceType: 'Document', requestStage: 'Response' },
      ...[...assets.files.keys()].map(path => ({ urlPattern: entry.origin + path, requestStage: 'Request' })),
    ] });
    const entered = await browser.call('Page.navigate', { url: entry.href });
    assert.equal(entered.errorText, undefined, 'I4 browser launch failed');
    const entryPath = seededSession ? '/admin/spaces/' + project + '/workbench/records' : '/admin/spaces/service/manage/index-library';
    await wait('location.origin === ' + expression(entry.origin) + ' && location.pathname === ' + expression(entryPath));
    const searchRoute = '/admin/spaces/' + project + '/workbench/search';
    await browser.call('Page.navigate', { url: entry.origin + searchRoute });
    await wait(searchField);
    await wait('(' + navLink('Search') + ')?.getAttribute("aria-current") === "page"');

    const switcher = element('button.airk-appearance-toggle[role=switch]');
    await wait(switcher + '?.getAttribute("aria-checked") === "true"');
    await click(switcher);
    await wait('document.body.dataset.airkAppearance === "light"');
    await click(switcher);
    await wait('document.body.dataset.airkAppearance === "dark"');
    publicCase('Appearance switch changes both palettes on the authenticated page');

    if (sweep.size) {
      for (const mode of sweep) assert.ok(['navigation', 'search', 'tree', 'recipes', 'recipe-details', 'evidence', 'conflicts', 'conversation'].includes(mode));
      if (sweep.has('tree') || sweep.has('evidence') || sweep.has('conversation')) {
        await check('Seed and queue the scoped fixture source pages', async () => {
          publicCase('Immutable test source pages and native indexing request', await seedSweepFiles({ client, control, folder, project, notes: sweep.has('conversation') }));
        });
      }
      await verifyBrowserControls(sweep, { browser, entry, project, client, control, folder, click, fill, wait, shown, check,
        compareRead, requests, publicCase, search, source, needle });
      if (sweep.has('conversation')) await verifyConversationControls({ browser, entry, project, folder, check, compareRead, requests, publicCase,
        source, needle, startOwner });
      if (failures.length) throw Error('The Workbench control sweep recorded failed operations.');
      return;
    }

    await check('Search and indexed source', async () => {
      await search(needle);
      const resultsList = element('ul[aria-label="Search results"]');
      await shown(resultsList, source);
      await shown(resultsList, needle);
      await compareRead('Search and rendered passage locator', '"query":"' + needle + '"', source);
      const firstPassage = element('ul[aria-label="Search results"] [data-help-action=open-citation]');
      await click(firstPassage);
      await shown(element('ul[aria-label="Search results"] .passage'), needle);
      await compareRead('Inspect passage and its indexed lines', '"airk_read_file"', needle);
      await click(textButton('Close', 'ul[aria-label="Search results"] .passage button'));

      await search(missing);
      await shown(element('.wk-task .empty'), missing);
      await compareRead('Search without matches', '"query":"' + missing + '"');
      assert.equal(await browser.evaluate(searchField + '.value'), missing, 'An empty read preserves the query');

    });
    await check('Evidence desk', async () => {
      await nav('Evidence');
      const evidence = element('[aria-label="Project evidence"]');
      await shown(evidence, 'Evidence task');
      const readForm = element('[aria-label="Project evidence"] form:has(input)');
      await fill(readForm + '?.querySelector("input")', needle);
      await browser.evaluate(readForm + '.requestSubmit()');
      await shown(evidence, source);
      await compareRead('Evidence search shows the matching indexed source', '"airk_search"', source);
      const technical = element('[aria-label="Project evidence"] details.airk-technical-details');
      await wait(technical + ' && !' + technical + '.open');
      await click(technical + '.querySelector("summary")');
      await wait(technical + '.open');
      await click(technical + '.querySelector("summary")');
      const exports = element('[aria-label="Project evidence"] details.wb-export');
      await click(exports + '?.querySelector("summary")');
      await click(textButton('Select rows', '[aria-label="Project evidence"] details.wb-export button'));
      const checked = exports + '?.querySelector("fieldset input[type=checkbox]:checked")';
      await wait(checked);
      await fill(exports + '?.querySelector("input[type=search]")', source);
      await browser.evaluate(`(() => {
        const format = ${exports}.querySelector('select');
        format.value = 'markdown';
        format.dispatchEvent(new Event('change', { bubbles: true }));
      })()`);
      const document = await downloaded('airk-workbench-evidence.md',
        () => click(textButton('Save selected export', '[aria-label="Project evidence"] details.wb-export button')));
      const native = requests.findLast(row => row.ready && row.operation === 'workbench.result.export');
      assert.ok(native, 'A selected export requires a native export result');
      const request = JSON.parse(native.payload);
      assert.equal(request.format, 'markdown');
      assert.equal(request.selection.mode, 'subset');
      assert.equal(request.selection.filter, source);
      assert.ok(request.selection.rows.length > 0);
      const { body } = await browser.call('Network.getResponseBody', { requestId: native.id });
      assert.equal(document.bytes.toString('utf8'), JSON.parse(body).result?.document);
      assert.match(document.bytes.toString('utf8'), /1 of 1 loaded rows exported/);
      assert.ok(document.bytes.includes(source));
      publicCase('Download a filtered native Markdown evidence export', { sha256: digestBytes(document.bytes) });
      await click(textButton('Use complete result', '[aria-label="Project evidence"] details.wb-export button'));
      await wait('!(' + checked + ')');
      if (finalControls && process.env.AIRK_VERIFY_DESKTOP_CLIPBOARD === '1') {
        const after = requests.length;
        await browser.call('Browser.setPermission', { origin: entry.origin, permission: { name: 'clipboard-read' }, setting: 'granted' });
        await click(textButton('Copy complete export', '[aria-label="Project evidence"] details.wb-export button'));
        await shown(exports, 'Copied the export.');
        const exact = await compareRead('Browser copied the complete native document', '"mode":"complete"', source, after);
        assert.equal(await browser.evaluate('navigator.clipboard.readText()'), exact.document);
        publicCase('Browser clipboard matches the native export bytes', { sha256: digestBytes(exact.document) });
      }
      await nav('Search');
    });
    await check('Native Evidence task picker and citation verification', async () => {
      await nav('Search');
      await search(needle);
      await shown(element('ul[aria-label="Search results"]'), source);
      await nav('Evidence');
      const evidence = element('[aria-label="Project evidence"]');
      const choose = async (select, value) => {
        await wait(select + ' && !' + select + '.disabled && [...' + select + '.options].some(option => option.text === ' + expression(value) + ')');
        await browser.evaluate(`(() => {
          const node = ${select};
          node.value = [...node.options].find(option => option.text === ${expression(value)}).value;
          node.dispatchEvent(new Event('change', { bubbles: true }));
        })()`);
      };
      await choose(evidence + '?.querySelector("select[aria-label=\\\"Evidence folder\\\"]")', 'combined2');
      const read = evidence + '?.querySelector("form:has(input)")';
      const task = read + '?.querySelector("select")';
      for (const [label, operation, term, returned] of [
        ['Find a symbol', 'airk_symbols', needle, source],
        ['Find references', 'airk_references', needle, source],
        ['Show file outline', 'airk_outline', source, needle],
        ['Read indexed lines', 'airk_read_file', source, needle],
        ['Check original file', 'airk_file_info', source, source],
      ]) {
        await choose(task, label);
        await fill(read + '?.querySelector("input")', term);
        if (operation === 'airk_read_file') {
          const range = read + '?.querySelectorAll("input[inputmode=numeric]")';
          await fill(range + '?.[0]', '2');
          await fill(range + '?.[1]', '2');
        }
        const from = requests.length;
        await click(read + '?.querySelector("button[type=submit]")');
        await compareRead('Evidence desk runs ' + label, '"' + operation + '"', returned, from);
        await shown(element('[aria-label="Evidence results"]'), returned);
      }
      const report = evidence + '?.querySelector("textarea")';
      await fill(report, 'Check ' + source + ':2 and C:/outside/private.rs:8.');
      const startReport = requests.length;
      await click(textButton('Check citations'));
      const citations = element('[aria-label="Citation checks"]');
      async function compareCitationCheck(label, start, line) {
        const native = await compareRead(label, '"airk_file_info"', source, start);
        await shown(citations, source + ':' + line);
        const observation = await browser.evaluate(citations + '.innerText');
        const member = native.members?.[0]?.result;
        const info = member?.structuredContent ?? member ?? {};
        const verification = info.source_verification;
        publicCase(label + ' outcome', { displayed: observation,
          source_status: verification?.sources?.map(row => row.state), verification_status: verification?.status,
          member_fields: Object.keys(info), wrapper_fields: Object.keys(member ?? {}), combined_fields: Object.keys(native),
          publication: info.publication ?? info.read?.publication,
          source_bound: verification?.sources?.some(row => row.original_root === info.source?.root
            && row.source_relative_path === info.source?.relative_path && row.expected_hash === info.content_hash),
          source_publication_bound: verification?.origins?.some(row => row.publication === info.publication?.token),
          counts: verification?.counts });
        const verified = verification?.status === 'verified' && verification.requirements_satisfied
          && verification.sources?.some(row => row.state === 'matched' && row.source_relative_path === source);
        if (verified) assert.match(observation, /Verified against the original/);
        else assert.match(observation, /Could not verify (?:the original|this citation)/);
      }
      await compareCitationCheck('Evidence checks the cited report path in the admitted folder', startReport, 2);
      await shown(citations, 'Outside the selected folders');
      const passage = evidence + '?.querySelector("form:has(textarea) select")';
      await wait(passage + '?.options.length > 1');
      const first = await browser.evaluate(passage + '.options[1].text');
      await choose(passage, first);
      const startPassage = requests.length;
      await click(textButton('Check citations'));
      // Search starts with Passages, and this passage starts at the first line of the file.
      await compareCitationCheck('Evidence checks a selected indexed passage with its retained revision', startPassage, 1);
      await nav('Search');
    });
    await check('Local records and saved searches', async () => {
      await nav('Records');
      const records = element('#project-records');
      await shown(records, 'No saved records on this page.');
      publicCase('The fixture starts with an empty Records table');
      const recipes = element('[aria-label="Saved searches and workflow guides"]');
      if (!await browser.evaluate(recipes + '?.checkVisibility()')) {
        await click(textButton('Saved searches and workflow guides…', '.wk-work button'));
      }
      const folderPicker = recipes + '?.querySelector("select")';
      await wait(folderPicker + '?.options.length > 1');
      await browser.evaluate(`(() => {
        const select = ${folderPicker};
        const folder = [...select.options].find(option => option.text === 'combined2');
        if (!folder) throw Error('The service omitted the seeded index from the recipe folder picker');
        select.value = folder.value;
        select.dispatchEvent(new Event('change', { bubbles: true }));
      })()`);
      await click(textButton('Saved searches and guides', '.wk-work summary'));
      const namedInput = label => '[...document.querySelectorAll(".wk-work label")].find(node => ' +
        'node.getClientRects().length && node.textContent.trim() === ' + expression(label) + ')?.querySelector("input")';
      await fill(namedInput('Record name'), 'Harbor API review');
      await fill(namedInput('Search query'), needle);
      await click(textButton('Save search'));
      await shown(element('.wk-work'), 'Saved Harbor API review.');
      await click(textButton('List saved recipes'));
      await click(textButton('Harbor API review'));
      const details = element('[aria-label="Saved search or guide details"]');
      await shown(details, 'Query wb_probe');
      await click(textButton('Run saved search'));
      await shown(element('[aria-label="Saved search results"]'), source);
      await compareRead('Save, list, open and replay a scoped search', '"query":"' + needle + '"', source);
      if (finalControls) await check('Export the selected saved item', async () => {
        const after = requests.length;
        const file = await downloaded('airk-saved-search-or-guide.json', () => click(textButton('Export saved item')));
        const exported = await compareRead('Export saved item returns the reviewed native bundle',
          row => row.operation === 'workbench.record.recipe' && row.payload.includes('"operation":"export_record"'), 'Harbor API review', after);
        assert.equal(file.bytes.toString('utf8'), exported.bundle);
        publicCase('The selected saved item download matches the native bundle', { sha256: digestBytes(file.bytes) });
      });

      await check('Reviewed record download', async () => {
        await click(textButton('Back to first page'));
        const row = textButton('Harbor API review', 'table[aria-label="Saved records"] a');
        await click(row);
        await click(textButton('Export record…'));
        const transfer = element('[aria-label="Export record"]');
        await click(textButton('Review record export', '[aria-label="Export record"] button'));
        await shown(transfer, 'Saved under');
        await shown(transfer, 'combined2');
        await shown(transfer, 'Citations omitted');
        const file = await downloaded('airk-record-harbor-api-review.json',
          () => click(textButton('Download record', '[aria-label="Export record"] button')));
        await shown(transfer, 'Download started: airk-record-harbor-api-review.json.');
        const native = requests.findLast(row => row.ready && row.payload.includes('"workbench_record_export"'));
        assert.ok(native, 'Download completed without a native export receipt');
        const { body } = await browser.call('Network.getResponseBody', { requestId: native.id });
        const response = JSON.parse(body);
        const bundle = response.result?.result?.structuredContent?.bundle;
        assert.equal(file.bytes.toString('utf8'), bundle);
        publicCase('Select and download one reviewed record', { bytes: file.bytes.length, sha256: digestBytes(file.bytes) });
        await click(textButton('Close record'));
      });

      await check('Reviewed import', async () => {
        const file = await downloaded('airk-recipe-classes.json', () => click(textButton('Export selected types')));
        const { root } = await browser.call('DOM.getDocument');
        const { nodeId } = await browser.call('DOM.querySelector', {
          nodeId: root.nodeId, selector: '[aria-label="Saved searches and workflow guides"] input[type=file]',
        });
        assert.ok(nodeId, 'Local records should display its import picker');
        await browser.call('DOM.setFileInputFiles', { nodeId, files: [file.path] });
        const review = element('[aria-label="Review import"]');
        await shown(review, 'airk-recipe-classes.json');
        await shown(review, 'combined2');
        await shown(review, 'Items reviewed');
        await shown(review, 'Harbor API review · Ready to import');
        publicCase('Review the named recipe in the downloaded bundle before importing');
        await click(textButton('Import reviewed items'));
        const working = element('[aria-label="Saved searches and workflow guides"]');
        await wait(working + '?.innerText.includes("from airk-recipe-classes.json into combined2.")');
        const text = await browser.evaluate(working + '.innerText');
        const applied = requests.findLast(row => row.ready && row.payload.includes('"apply_bundle"'));
        assert.ok(applied, 'The accepted import requires a completed native application response');
        const { body } = await browser.call('Network.getResponseBody', { requestId: applied.id });
        const reply = JSON.parse(body);
        assert.equal(reply.result?.status, 'applied');
        const accepted = reply.result.result.items.filter(item => item.outcome === 'imported');
        assert.equal(accepted.length, 1, 'The single fresh recipe should be accepted');
        assert.ok(text.includes('Imported 1 item from airk-recipe-classes.json into combined2.'));
        const outcomes = element('[aria-label="Import outcomes"]');
        await shown(outcomes, 'Harbor API review · Imported');
        publicCase('Apply the reviewed recipe bundle', { imported_records: 1, native_body_sha256: digestBytes(body) });
        const beforeReplay = requests.length;
        await click(textButton('Run saved search', '[aria-label="Import outcomes"] button'));
        await compareRead('Run the accepted named search', '"query":"' + needle + '"', source, beforeReplay);
      });
      await nav('Search');
    });
    if (seededSession) await check('Recorded session in Activity', async () => {
      await nav('Activity');
      const roster = await compareRead('List the native recording folder sessions', '"workbench_trail_sessions"', seededSession);
      assert.deepEqual(roster.sessions, [seededSession]);
      const table = element('table[aria-label="Recorded sessions"]');
      await shown(table, 'Session 1');
      const first = await compareRead('Read first native recording event for the sessions table', row =>
        row.payload.includes('"trail_query"') && row.payload.includes(seededSession) && row.payload.includes('"limit":1'));
      publicCase('Private roster annotation evidence', { status: first.result.status, first: first.result.events?.[0]?.row?.witness,
        table: await browser.evaluate(table + '.innerText') });
      const after = requests.length;
      await click(textButton('Session 1', 'table[aria-label="Recorded sessions"] button'));
      const trail = await compareRead('Open the exact native recorded session', row =>
        row.payload.includes('"trail_query"') && row.payload.includes(seededSession), undefined, after);
      assert.equal(trail.result.session_id, seededSession);
      assert.equal(trail.result.index_id, roster.index_id);
      assert.deepEqual(trail.result.events.map(({row}) => row.event.kind), ['command_launch', 'command_exit']);
      const timeline = element('[aria-label="Activity timeline"]');
      await shown(table, 'Claude Code');
      await shown(timeline, 'Command started');
      await shown(timeline, 'Command finished');
      await shown(timeline, 'Details');
      await click(textButton('Back to Activity'));
      await shown(table, 'Session 1');
      await wait('!(' + timeline + ')');
      publicCase('Close the native run and retain its sessions table');
    });
    await check('Selected and saved decision citations', async () => {
      await nav('Search');
      await search(needle);
      const addButton = element('ul[aria-label="Search results"] [data-help-action=add-to-context]');
      await click(addButton);
      await wait(addButton + '?.getAttribute("aria-pressed") === "true"');
      await nav('Records');
      await click(textButton('New decision'));
      const decision = element('[aria-label="Review decisions"]');
      const wanted = element('[aria-label="Citations selected for this decision"]');
      await shown(wanted, '1 selected citation');
      await shown(wanted, source + ' · line');
      if (finalControls) {
        const folders = decision + '?.querySelector("label select")';
        const selected = await browser.evaluate('(' + folders + ')?.selectedOptions[0]?.textContent');
        assert.equal(selected, 'combined2');
        await browser.evaluate('(() => { const field = ' + decision + '.querySelector("form select");'
          + 'field.value = "accept_wording"; field.dispatchEvent(new Event("change",{bubbles:true})); })()');
      }
      await fill(decision + '?.querySelector("form input")', 'Harbor QA');
      await fill(decision + '?.querySelector("form textarea")', 'Retain the probe source before changing the survey.');
      await click(decision + '?.querySelector("form button")');
      const saved = element('[aria-label="Saved decision outcome"]');
      await shown(saved, 'Decision saved with 1 citation.');
      await shown(saved, source + ' · line');
      const native = requests.findLast(row => row.ready && row.operation === 'workbench.record.disposition' && row.payload.includes('"action":"save"'));
      assert.ok(native, 'A saved decision requires a completed native disposition receipt');
      assert.equal(native.http_status, 200);
      const request = JSON.parse(native.payload).request;
      assert.equal(request.author, 'Harbor QA');
      assert.equal(request.text, 'Retain the probe source before changing the survey.');
      const { body } = await browser.call('Network.getResponseBody', { requestId: native.id });
      const receipt = JSON.parse(body).result;
      assert.equal(receipt?.status, 'saved');
      assert.equal(receipt.evidence.length, 1);
      assert.equal(receipt.evidence[0].locator.source_relative_path, source);
      if (finalControls) {
        assert.equal(request.disposition, 'accept_wording');
        publicCase('Review decision uses the selected folder and Accept wording', { folder: 'combined2', disposition: request.disposition });
        const noteInput = decision + '?.querySelector("form textarea")';
        for (let index = 1; index <= 51; index++) {
          const note = 'Private paged review ' + String(index).padStart(2, '0');
          await fill(noteInput, note);
          const offset = requests.length;
          await click(decision + '?.querySelector("form button")');
          const written = await compareRead('Persist a named private decision', row =>
            row.operation === 'workbench.record.disposition' && row.payload.includes(note), source, offset);
          assert.equal(written.status, 'saved');
        }
        const start = requests.length;
        await click(textButton('Find saved decisions', '[aria-label="Review decisions"] button'));
        const list = row => row.payload.includes('"view":"project_list"') && row.payload.includes('"classes":["review_note"]');
        const first = await compareRead('List first saved decision page', list, undefined, start);
        assert.equal(first.schema, 'airk.workbench.read-work-list/2');
        assert.equal(first.result.project_id, project);
        assert.ok(first.result.next_cursor, 'The native page must offer a continuation for the 52 saved decisions');
        assert.ok(first.result.records.length > 0 && first.result.records.length <= 50);
        const next = requests.length;
        await click(textButton('Show more decisions', '[aria-label="Review decisions"] button'));
        const second = await compareRead('Load the next native saved decision page',
          row => list(row) && row.payload.includes(first.result.next_cursor), undefined, next);
        assert.ok(second.result.records.some(row => row.status === 'found' && row.ref.class === 'review_note'));
        assert.notEqual(second.result.records[0].ref.id, first.result.records[0].ref.id);
        const returned = [...first.result.records, ...second.result.records].filter(row => row.status === 'found');
        const expected = returned.map(row => row.ref.id);
        const select = decision + '?.querySelector("label:last-of-type select")';
        await wait('(() => { const options = [...(' + select + ')?.options ?? []].map(option => option.value);'
          + 'return ' + expression(expected) + '.every(id => options.includes(id)); })()');
        publicCase('The decision picker retains both native pages', { returned: expected.length });
      }
      assert.match(await browser.evaluate(saved + '?.innerText'), /api\/probe\.rs · lines? [0-9]+/);
      publicCase('Review and save the named indexed citation', { path: source, evidence: 1, native_body_sha256: digestBytes(body) });
      if (finalControls) {
        assert.match(receipt.id, /^[a-f0-9]{32}$/);
        await browser.evaluate('localStorage.clear();sessionStorage.clear();');
        const bookmark = '/admin/spaces/' + project + '/workbench/records/' + receipt.id;
        const after = requests.length;
        await browser.call('Page.navigate', { url: entry.origin + bookmark });
        const selected = element('[aria-label="Selected record"]');
        await click(textButton('Open saved decision', '[aria-label="Selected record"] button'));
        await shown(selected, request.text);
        await shown(selected, source);
        const opened = await compareRead('Reopen the exact saved decision from a clean browser address', row =>
          row.operation === 'workbench.record.details' && JSON.parse(row.payload).ref.id === receipt.id, request.text, after);
        assert.equal(opened.result.ref.id, receipt.id);
      }
      await nav('Search');
    });
    await check('Workflow guide', async () => {
      await nav('Records');
      const recipes = element('[aria-label="Saved searches and workflow guides"]');
      if (!await browser.evaluate(recipes + '?.checkVisibility()')) {
        await click(textButton('Saved searches and workflow guides…', '.wk-work button'));
      }
      const folderPicker = recipes + '?.querySelector("select")';
      await wait(folderPicker + '?.options.length > 1');
      await browser.evaluate(`(() => {
        const select = ${folderPicker};
        select.value = [...select.options].find(option => option.text === 'combined2').value;
        select.dispatchEvent(new Event('change', { bubbles: true }));
      })()`);
      await click(textButton('Workflow guide', '.wk-work summary'));
      const field = label => '[...document.querySelectorAll(".wk-work label")].find(node => ' +
        'node.getClientRects().length && node.textContent.trim() === ' + expression(label) + ')?.querySelector("input")';
      await fill(field('Search words'), 'wb_probe');
      await fill(field('Symbol'), 'wb_probe');
      await fill(field('Limit to a folder within the index'), 'api');
      await click(textButton('Preview workflow guide'));
      const plan = element('[aria-label="Workflow guide preview"]');
      await shown(plan, 'Searches combined2 / api.');
      assert.ok(await browser.evaluate(plan + '?.querySelectorAll("ol li").length > 0'));
      await compareRead('Preview named Workflow guide and show the scoped steps', '"airk_parse"');
      await click(textButton('Run reviewed plan'));
      const result = await compareRead('Execute the reviewed native Workflow guide', '"mode":"execute"');
      assert.equal(result.executed, true);
      assert.ok(Array.isArray(result.steps) && result.steps.length > 0, 'The native guide should report its attempted steps');
      const completed = result.steps.filter(row => row.status === 'complete').length;
      const notice = 'Completed ' + completed + ' of ' + result.steps.length + (result.steps.length === 1 ? ' guide step.' : ' guide steps.');
      const outcome = element('[aria-label="Workflow guide outcome"]');
      await shown(outcome, notice);
      await shown(outcome, source);
      const referenceStep = outcome + ' && [...' + outcome + '.querySelectorAll(":scope > ol > li")].find(row => '
        + 'row.querySelector("strong")?.textContent === "Find references · wb_probe")';
      const reference = result.steps.find(step => {
        const response = step.result?.structuredContent ?? step.result;
        return response?.members?.some(member => {
          const payload = member.result?.structuredContent ?? member.result;
          return Array.isArray(payload?.evidence?.hits);
        }) || Array.isArray(response?.evidence?.hits);
      });
      assert.ok(reference, 'The reviewed guide should retain the native references response');
      const response = reference.result.structuredContent ?? reference.result;
      const returned = (response.members ?? [{ result: response }]).flatMap(member =>
        (member.result?.structuredContent ?? member.result)?.evidence?.hits ?? []);
      assert.ok(returned.some(hit => hit.citation?.path === source), 'The fictional reference should point to api/probe.rs');
      await shown('(' + referenceStep + ')', source);
      assert.equal(await browser.evaluate('(' + referenceStep + ')?.querySelectorAll(":scope > ul > li strong").length >= ' + returned.length), true);
      publicCase('Find references lists the scoped reference locations from its nested native response', { returned: returned.length, path: source });
      assert.equal(await browser.evaluate(outcome + '?.querySelectorAll(":scope > ol > li").length'), result.steps.length,
        'The visible guide should preserve each scoped native step');
      publicCase('Guide shows the completed step count from the native result', { completed, steps: result.steps.length });
      const capture = process.env.AIRK_WORKBENCH_GUIDE_CAPTURE_DIRECTORY;
      if (capture) {
        await browser.evaluate(element('[aria-label="Workflow guide outcome"] [role=status]') +
          '?.scrollIntoView({ block: "nearest" })');
        const captures = await captureFixturePage(browser, { origin: entry.origin, directory: capture, scene: 'wb06a-guide-executed' });
        publicCase('Workflow guide completion review captures', { captures });
      }
      await nav('Search');
    });
    if (owner) await check('Deterministic browser turn and access policy', async () => {
      const collapsed = element('.chat-closed button');
      if (await browser.evaluate('Boolean(' + collapsed + ')')) await click(collapsed);
      await click(element('[data-help-action=check-helper]'));
      const picker = element('select[data-help-action=client]');
      await wait('[...(' + picker + '?.options ?? [])].map(option => option.value).join() === "claude,codex"');
      await browser.evaluate(`(() => {
        const select = ${picker};
        select.value = 'claude';
        select.dispatchEvent(new Event('change', { bubbles: true }));
      })()`);
      const editPolicy = element('select[data-help-action=permission-level]');
      await wait(editPolicy);
      await browser.evaluate(`(() => {
        const select = ${editPolicy};
        select.value = 'ask_before_editing';
        select.dispatchEvent(new Event('change', { bubbles: true }));
      })()`);
      const folderControl = element('[data-help-action=working-folder]');
      await wait(`[...(${folderControl}?.options ?? [])].some(option => Boolean(option.value))`);
      await browser.evaluate(`(() => {
        const select = ${folderControl};
        select.value = [...select.options].find(option => Boolean(option.value)).value;
        select.dispatchEvent(new Event('change', { bubbles: true }));
      })()`);
      const settings = element('details.wk-conversation-options');
      if (finalControls) {
        if (!await browser.evaluate(settings + '?.open')) await click(settings + '.querySelector("summary")');
        await wait(settings + '?.textContent.includes("In effect: Ask before editing.")');
        await click(textButton('Save for this agent', '.wk-conversation-options button'));
        const clear = textButton('Clear saved level', '.wk-conversation-options button');
        await wait(settings + '?.textContent.includes("Clear saved level")');
        publicCase('Save this editing level into the deterministic client native policy');
        await click(clear);
        await wait('!' + settings + '?.textContent.includes("Clear saved level")');
        publicCase('Clear the stored editing level from the deterministic client native policy');
        await browser.evaluate('(() => { const field = ' + editPolicy + '; field.value = "ask_before_editing";'
          + 'field.dispatchEvent(new Event("change",{bubbles:true})); })()');
        await wait(settings + '?.textContent.includes("In effect: Ask before editing.")');
        publicCase('Native editing level picker applies Ask before editing');
      }
      await fill(element('textarea[data-help-action=message]'), 'Check the isolated fixture.');
      const prepare = element('[data-help-action=prepare-turn]');
      const send = element('[data-help-action=send-turn]');
      await wait(send + '?.disabled');
      await click(prepare);
      await wait(send + ' && !' + send + '.disabled');
      await shown(element('section[aria-label="Outgoing message"]'), 'Check the isolated fixture.');
      if (finalControls) {
        await shown(element('.wk-agent dl.reviewed'), 'Off. The terminal Workbench can allow them with /subagents on.');
        publicCase('Browser turns keep sub-agents off and state the terminal command in the review');
      }
      publicCase('Inspect the deterministic recipient and frozen outgoing message');
      await click(send);
      await shown(element('[aria-label="Current turn"]'), 'fixture cwd verified');
      publicCase('Send launches only the verified deterministic peer in the selected folder');
      if (finalControls) {
        const agentTab = label =>
          '[...document.querySelectorAll(".wk-agent-tabs button")].find(node => node.getClientRects().length && (node.textContent.trim() === '
          + expression(label) + ' || node.textContent.trim().startsWith(' + expression(label + ' (') + ')))';
        await click(agentTab('Tool activity'));
        await wait(element('section[aria-label="Recorded tool activity"]'));
        await click(agentTab('Conversation'));
        await shown(element('[aria-label="Current turn"]'), 'fixture cwd verified');
        const check = element('[data-help-action=check-turn]');
        await click(check);
        await shown(element('[aria-label="Current turn"]'), 'fixture cwd verified');
        publicCase('Tool activity and Check turn status retain the current deterministic turn');
      }
      const stop = element('[data-help-action=stop-turn]');
      await click(stop);
      await wait('!(' + stop + ') || (' + stop + ').disabled');
      publicCase('Stop settles the addressed deterministic turn');

      const level = element('select[data-help-action=permission-level]');
      await wait(level);
      await browser.evaluate(`(() => {
        const select = ${level};
        select.value = 'full_access';
        select.dispatchEvent(new Event('change', { bubbles: true }));
      })()`);
      await click(textButton('I acknowledge the Full access risk'));
      if (!await browser.evaluate(settings + '?.open')) await click(settings + '.querySelector("summary")');
      await wait('!!(' + textButton('Revoke Full access acknowledgement', '.wk-conversation-options button') + ')');
      publicCase('Acknowledge Full access on the deterministic client policy');
      await click(textButton('Revoke Full access acknowledgement', '.wk-conversation-options button'));
      await wait('!!(' + textButton('I acknowledge the Full access risk') + ')');
      publicCase('Revoke Full access acknowledgement from the deterministic client policy');
      await nav('Search');
    });
  } catch (error) {
    failures.push({ action: 'Open authenticated Workbench', message: withoutEntry(error.message).slice(0, 1200), predicate });
  } finally {
    try {
      await Promise.all(substitution);
      await browser.close();
    }
    finally {
      await owner?.close();
      await writeFile(output, JSON.stringify({
        schema: 1, surface: 'Browser Workbench', checks, failures,
        deterministic_owner: owner ? { pid: owner.pid, sha256: owner.sha256, closed: true } : undefined,
        assets: { commit: revision, sha256: assets.digest, manifest: assets.manifest, served,
          method: 'CDP static response substitution at the fixture origin' },
        fixture: { service, control, catalog_root: catalogRoot, port: Number(entry.port), sha256: hashes },
        elapsed_ms: Math.round(performance.now() - start), browser: browser.observation,
      }, null, 2) + '\n', { flag: 'wx' });
    }
  }
  if (failures.length) throw Error(failures.map(failure => failure.action).join(', ') + ' did not pass. See ' + output);
}
