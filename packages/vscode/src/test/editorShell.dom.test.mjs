// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { indexes, packet, project } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { captureFixturePage } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip, browserHarness } from '../../../ui/test/browserHarness.mjs';
import { person, WORK_BUTTON, WORK_SAYS } from './editorPerson.mjs';

const require = createRequire(import.meta.url);
const { workbenchHtml } = require('../../out/workbench/webview.js');
const { initialState } = require('../../out/workbench/model.js');
const { WindowProjectTree } = require('../../out/workbench/evidencePanel.js');
const { searchMemberSummary } = require('../../out/workbench/searchProjection.js');

async function loadShell(browser, t) {
  const tag = '<script nonce="fixture">';
  const stub = "window.posts=[];window.acquireVsCodeApi=()=>({postMessage(message){posts.push(message);"
    + "if(message.type==='appearance.ready'||message.type==='appearance.set')queueMicrotask(()=>window.dispatchEvent(new MessageEvent('message',{data:{type:'appearance.state',mode:message.mode||'dark'}})));}});";
  const html = workbenchHtml('fixture').replace(tag, tag + stub);
  const directory = process.env.AIRK_WORKBENCH_CAPTURE_DIRECTORY;
  const selectedScene = process.env.AIRK_WORKBENCH_CAPTURE_SCENE;
  if (t) {
    const server = createServer((_request, response) => response.writeHead(200, { 'Content-Type': 'text/html' }).end(html));
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    t.after(() => new Promise(resolve => server.close(resolve)));
    const origin = 'http://127.0.0.1:' + server.address().port;
    await browser.call('Page.navigate', { url: origin });
    await browser.observed('window.posts?.some(message=>message.type==="ready")');
    return async scene => {
      if (!directory || (selectedScene && scene !== selectedScene)) return;
      const paths = await captureFixturePage(browser, { origin, directory, scene: 'editor-' + scene });
      for (const path of paths) t.diagnostic(path);
    };
  }
  const { frameTree } = await browser.call('Page.getFrameTree');
  await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
  return async () => {};
}

const emitter = browser => state => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
  JSON.stringify({ type: 'state', state }) + '})); true');
const navLink = label => '[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] a\')].find(link=>link.querySelector(".wk-nav-label").textContent===' + JSON.stringify(label) + ')';
const current = 'document.querySelector(\'nav[aria-label="Workbench pages"] [aria-current="page"] .wk-nav-label\')?.textContent';
const buttonNamed = label => '([...document.querySelectorAll("button")].find(el=>el.textContent.trim()===' + JSON.stringify(label) + ') ?? null)';
test('SCR-05 opens a scoped Records table from the rail and drops a late filtered page', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const index = indexes[0], id = '42'.repeat(16), binding = '56'.repeat(32);
    const base = initialState();
    await emitter(browser)({ ...base, project, projects: [{ id: project, name: 'Coastal Atlas', indexes: [{ id: index.id, name: index.name }] }],
      reviewProjects: [{ id: project, name: 'Coastal Atlas', binding, namespace: '12'.repeat(16), revision: 1,
        members: [{ id: index.id, name: index.name, roots: [{ id: index.rootId, path: index.root, missing: false }] }] }] });
    await browser.observed('document.querySelector(\'select[aria-label="Project"]\')?.value === ' + JSON.stringify(project));
    await browser.evaluate(navLink('Records') + '.click()');
    const list = 'posts.filter(message => message.type === "records.read" && message.tool === "read_work")';
    try { await browser.observed(list + '.length === 1'); } catch (error) {
      t.diagnostic(JSON.stringify(await browser.evaluate('({ visible: document.body.innerText, posts })')));
      throw error;
    }
    await browser.observed('document.body.innerText.includes("Loading project records")');
    await capture('records-loading');
    await browser.evaluate('(() => { const select = [...document.querySelectorAll("label")].find(label => label.textContent.startsWith("Record type")).querySelector("select"); select.value = "decision"; select.dispatchEvent(new Event("change", {bubbles:true})); })()');
    await browser.observed(list + '.length === 2');
    const requests = await browser.evaluate(list);
    assert.deepEqual(requests[1].args.classes, ['decision']);
    const answer = (ticket, title) => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
      type: 'records.result', ticket, result: { response: { structuredContent: { schema: 'airk.workbench.read-work-list/2',
        result: { project_id: project, disclosure: 'full_text', records: [{ status: 'found', index_id: index.id,
          ref: { class: 'decision', id }, record: { title, full_text: null } }], next_cursor: null } } } },
    }) + '})); true');
    await answer(requests[1].ticket, 'Retained decision');
    await browser.observed('document.querySelector("table[aria-label=\'Saved records\']")?.innerText.includes("Retained decision")');
    await capture('records-listed');
    await browser.evaluate('Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async () => { throw Error("Clipboard denied"); } } })');
    await browser.evaluate(buttonNamed('Copy shown results') + '.click()');
    await browser.observed('posts.some(message => message.type === "records.copy")');
    const copied = await browser.evaluate('posts.find(message => message.type === "records.copy")');
    assert.deepEqual(copied.exportRequest.selection, { mode: 'subset', filter: '', rows: ['0:/result/records/0'] });
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
      type: 'records.result', ticket: copied.ticket, result: '{"title":"Retained decision"}',
    }) + '})); true');
    await browser.observed('document.querySelector("textarea[aria-label=\'Shown results\']")?.value.includes("Retained decision")');
    assert.equal(await browser.evaluate(buttonNamed('Copy shown results') + '.checkVisibility()'), true);
    assert.equal(await browser.evaluate('document.querySelector("[aria-label=\'Records\'] details.airk-technical-details")?.checkVisibility()'), true);
    await answer(requests[0].ticket, 'Earlier page');
    assert.equal(await browser.evaluate('document.body.innerText.includes("Earlier page")'), false);
  } finally {
    await browser.close();
  }
});


for (const condition of ['running', 'stopped', 'reading']) {
  test('SCR-05 Records removes revoked details · ' + condition, { skip: browserSkip }, async t => {
    const browser = await browserHarness();
    t.after(() => browser.close());
    await loadShell(browser, t);
    const user = person(browser);
    const ref = { class: 'brief', id: '42'.repeat(16) };
    const members = indexes.slice(0, 2).map(index => ({
      id: index.id, name: index.name, roots: [{ id: index.rootId, path: index.root, missing: false }],
    }));
    const state = (revoked = false, stopped = false) => {
      const selected = revoked ? members.slice(1) : members;
      return { ...initialState(), project, projects: [{ id: project, name: 'Coastal Atlas', indexes: selected }],
        reviewProjects: [{ id: project, name: 'Coastal Atlas', binding: (revoked ? '76' : '56').repeat(32),
          namespace: '12'.repeat(16), revision: revoked ? 2 : 1, members: selected }],
        ...(stopped && { step: { id: 'start' } }) };
    };
    const post = view => 'posts.findLast(msg => msg.type === "records.read" && msg.args.view === ' + JSON.stringify(view) + ')';
    const reply = async (request, packet) => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
      type: 'records.result', ticket: request.ticket, result: {request, response: {structuredContent: packet}},
    }) + '})); true');
    const recordTitle = 'Title from the revoked folder';
    const recordText = 'Full note from the revoked folder';
    await emitter(browser)(state());
    await user.press(navLink('Records'));
    await user.see(post('project_list'));
    await reply(await browser.evaluate(post('project_list')), { schema: 'airk.workbench.read-work-list/2', result: {
      project_id: project, disclosure: 'full_text', next_cursor: null,
      records: [{status: 'found', index_id: members[0].id, ref, record: {title: recordTitle}}],
    } });
    const link = 'document.querySelector(\'table[aria-label="Saved records"] a\')';
    await user.press(link);
    await user.see(post('detail'));
    const detail = await browser.evaluate(post('detail'));
    const answer = () => reply(detail, { schema: 'airk.workbench.read-work/1', result: {
      status: 'found', ref, view: 'detail', disclosure: 'full_text', references: [], next_cursor: null,
      record: {full_text: {body: {class: 'brief', text: recordText}}},
    } });
    if (condition !== 'reading') {
      await answer();
      await user.see(WORK_SAYS(recordText));
    }
    if (condition === 'running') {
      await browser.evaluate('Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async () => { throw Error("Clipboard denied"); } } })');
      await user.press(WORK_BUTTON('Copy shown results'));
      const copy = 'posts.find(msg => msg.type === "records.copy")';
      await user.see(copy);
      const { ticket } = await browser.evaluate(copy);
      await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
        type: 'records.result', ticket, result: recordTitle,
      }) + '})); true');
      await user.see('document.querySelector("textarea[aria-label=\'Shown results\']")?.value === ' + JSON.stringify(recordTitle));
    }
    await emitter(browser)(state(true, condition === 'stopped'));
    if (condition === 'stopped') await user.see(WORK_BUTTON('Start service'));
    if (condition === 'reading') await answer();
    await user.see(`!document.querySelector('[aria-label="Selected record"]')`);
    assert.equal(await browser.evaluate(WORK_SAYS(recordTitle)), false);
    assert.equal(await browser.evaluate(WORK_SAYS(recordText)), false);
    assert.equal(await browser.evaluate('!!document.querySelector("textarea[aria-label=\'Shown results\']")'), false);
    assert.equal(await browser.evaluate('posts.filter(msg => msg.type === "records.read" && msg.args.view === "detail").length'), 1);
  });
}


for (const condition of ['running', 'stopped', 'reading']) {
  test('SCR-05 Activity removes revoked sessions · ' + condition, { skip: browserSkip }, async t => {
    const browser = await browserHarness();
    t.after(() => browser.close());
    await loadShell(browser, t);
    const user = person(browser), session = '63'.repeat(16);
    const [removed, remaining] = indexes.map(index => ({
      id: index.id, name: index.name, roots: [{ id: index.rootId, path: index.root, missing: false }],
    }));
    const show = (changed = false) => emitter(browser)({ ...initialState(), project,
      reviewProjects: [{id: project, name: 'Coastal Atlas', binding: (changed ? '76' : '56').repeat(32),
        namespace: '12'.repeat(16), revision: changed ? 2 : 1, members: changed ? [remaining] : [removed, remaining]}],
      ...(changed && condition === 'stopped' && { step: { id: 'start' } }),
    });
    const post = tool => 'posts.findLast(msg => msg.type === "records.read" && msg.tool === ' + JSON.stringify(tool) + ')';
    const response = (request, structuredContent) => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
      type: 'records.result', ticket: request.ticket, result: {request, response: {structuredContent}},
    }) + '})); true');
    await show();
    await user.press(navLink('Activity'));
    await user.see(post('workbench_trail_sessions'));
    await response(await browser.evaluate(post('workbench_trail_sessions')), {
      schema: 'airk.workbench.trail-sessions/1', index_id: removed.id, sessions: [session], next_after: null, scan_limited: false,
    });
    await user.press(WORK_BUTTON('Session 1'));
    await user.see('posts.findLast(msg => msg.tool === "trail_query" && !msg.args.limit)');
    const read = await browser.evaluate('posts.findLast(msg => msg.tool === "trail_query" && !msg.args.limit)');
    const timeline = 'document.querySelector(\'[aria-label="Activity timeline"]\')';
    const reply = () => response(read, { schema: 'airk.workbench.trail-query/1', result: { index_id: removed.id, session_id: session,
      events: [], next_cursor: null, gaps: [], unavailable: [], status: 'found', client_coverage: 'supported', recording: 'on', disclosed_capture: 'outline' } });
    if (condition !== 'reading') {
      await reply();
      await user.see(timeline + '?.querySelector("details")');
    }
    await show(true);
    if (condition === 'reading') await reply();
    await user.see('!' + timeline);
    assert.equal(await browser.evaluate('!!document.querySelector(\'[aria-label="Recorded sessions"] table,table[aria-label="Recorded sessions"]\')'), false);
  });
}

test('SCR-05 Activity reads one recorded session and a case chooses a witnessed run without filling expected hashes',
  { skip: browserSkip }, async t => {
    const browser = await browserHarness();
    try {
      const capture = await loadShell(browser, t);
      const base = initialState(), folder = indexes[0], binding = '77'.repeat(32);
      const session = '87'.repeat(16), run = 'ba'.repeat(16);
      await emitter(browser)({ ...base, project, projects: [{ id: project, name: 'Coastal Atlas', indexes: [] }],
        reviewProjects: [{ id: project, name: 'Coastal Atlas', binding, namespace: '12'.repeat(16), revision: 1,
          members: [{ id: folder.id, name: folder.name, roots: [{ id: folder.rootId, path: folder.root, missing: false }] }] }] });
      const read = async (tool, filter = '') => {
        const request = 'posts.findLast(msg => msg.type === "records.read" && msg.tool === ' + JSON.stringify(tool) + filter + ')';
        await browser.observed(request);
        return browser.evaluate(request);
      };
      const reply = (request, value) => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
        type: 'records.result', ticket: request.ticket, ...value,
      }) + '})); true');
      const respond = (request, packet) => reply(request, { result: { request, response: { structuredContent: packet } } });
      const roster = { schema: 'airk.workbench.trail-sessions/1', index_id: folder.id, sessions: [session], next_after: null, scan_limited: true };
      const event = { row: { id: run, index_id: folder.id, session_id: session, observed_at_ms: 1796925600000, status: 'observed',
        witness: { kind: 'workbench_host', client: 'claude', observation_id: run },
        event: { kind: 'case_witness', project_id: project, format: 'manuscript_docx',
          fixture: { source_relative_path: 'manual.docx' }, exit_code: 0, assertions: [] } } };
      const trail = { schema: 'airk.workbench.trail-query/1', result: {
        status: 'found', session_id: session, index_id: folder.id, events: [event], gaps: [], next_cursor: null,
      } };
      await browser.evaluate(navLink('Activity') + '.click()');
      const pending = await read('workbench_trail_sessions');
      assert.deepEqual(pending.indexes, [folder.id]);
      await browser.observed('document.body.innerText.includes("Looking for recorded sessions")');
      await reply(pending, { error: 'The service refused to read the recorded sessions.' });
      await browser.observed('document.body.innerText.includes("The service refused to read the recorded sessions")');
      await browser.evaluate(buttonNamed('Try again') + '.click()');
      const retry = await read('workbench_trail_sessions', ' && msg.ticket !== ' + JSON.stringify(pending.ticket));
      await respond(retry, roster);
      const one = await read('trail_query', ' && msg.args.limit === 1');
      await respond(one, trail);
      await browser.observed('document.querySelector("table[aria-label=\'Recorded sessions\']")?.innerText.includes("Claude")');
      await browser.evaluate(buttonNamed('Session 1') + '.click()');
      const opened = await read('trail_query', ' && !msg.args.limit');
      assert.equal(opened.args.session, session);
      await respond(opened, trail);
      await browser.observed('document.querySelector("[aria-label=\'Activity timeline\']")?.innerText.includes("Test case observed")');
      await capture('activity-session');
      await browser.evaluate(buttonNamed('Saved change reviews') + '.click()');
      await browser.observed(current + ' === "Records"');
      await browser.observed('document.querySelector(\'section[aria-label="Records"] select\')?.value === "change_report"');
      await browser.evaluate('[...document.querySelectorAll("summary")].find(node => node.textContent === "New review").click()');
      await browser.evaluate(buttonNamed('Review a witnessed test case') + '.click()');
      await browser.observed('document.querySelector("[aria-label=\'Find a witnessed run\']")?.checkVisibility()');
      await browser.evaluate('[...document.querySelectorAll("button")].find(node => node.checkVisibility() && node.textContent === "Find recorded sessions").click()');
      const witnessRoster = await read('workbench_trail_sessions', ' && msg.ticket !== ' + JSON.stringify(pending.ticket)
        + ' && msg.ticket !== ' + JSON.stringify(retry.ticket));
      await respond(witnessRoster, roster);
      const sessionButton = '[...document.querySelectorAll("button")].find(node => node.checkVisibility() && node.textContent === "Session 1")';
      await browser.observed(sessionButton);
      await browser.evaluate(sessionButton + '.click()');
      await browser.observed(buttonNamed('Find witnessed runs'));
      await browser.evaluate(buttonNamed('Find witnessed runs') + '.click()');
      const witness = await read('trail_query', ' && msg.args.kinds?.[0] === "case_witness"');
      await respond(witness, trail);
      await browser.observed('document.body.innerText.includes("manual.docx")');
      await browser.evaluate('[...document.querySelectorAll("button")].find(node => node.checkVisibility() && node.textContent.includes("manual.docx")).click()');
      await browser.observed('posts.some(msg => msg.type === "review.call" && msg.intent.action === "read_case_run")');
      const selected = await browser.evaluate('posts.findLast(msg => msg.type === "review.call")');
      assert.equal(selected.intent.run, run);
      const digest = '82'.repeat(32), fixtureHash = '8a'.repeat(32);
      await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
        type: 'review.result', ticket: selected.ticket, scope: binding, result: { status: 'case_run_detail', run_id: run,
          availability: { status: 'qualified' }, receipt: {
            case_id: '91'.repeat(32), project_id: project, format: 'manuscript_docx', exit_code: 0, assertions: [],
            fixture: { ...event.row.event.fixture, index_id: folder.id, source_root_id: folder.rootId, content_sha256: fixtureHash },
            build: { artifact_sha256: digest, relative_path: 'render' }, output: { locator: 'run-output.docx', content_sha256: fixtureHash },
          } },
      }) + '})); true');
      await browser.observed('document.querySelector("input[data-case-field=build]") && document.querySelector("input[data-case-field=fixture]")');
      assert.deepEqual(await browser.evaluate('[...document.querySelectorAll("input[data-case-field=build],input[data-case-field=fixture]")].map(input => input.value)'), ['', '']);
      assert.equal(await browser.evaluate('document.querySelector("input[data-case-field=run],input[data-case-field=record]")'), null);
      await browser.observed('document.querySelector("select[data-case-field=index]")?.labels[0].firstChild.textContent.trim() === "Save under"');
      await capture('witness-selected');
      const user = person(browser), draft = 'a'.repeat(64), build = 'document.querySelector("input[data-case-field=build]")';
      await user.type(build, draft);
      const remaining = indexes[1];
      await emitter(browser)({ ...base, project, step: { id: 'start' },
        reviewProjects: [{ id: project, name: 'Coastal Atlas', binding: '76'.repeat(32), namespace: '12'.repeat(16), revision: 2,
          members: [{ id: remaining.id, name: remaining.name, roots: [{ id: remaining.rootId, path: remaining.root, missing: false }] }] }] });
      await user.see(WORK_BUTTON('Start service'));
      await user.see(build + '?.value === ' + JSON.stringify(draft));
      assert.equal(await browser.evaluate('document.querySelector("main")?.innerText.includes("manual.docx")'), false);
      assert.equal(await browser.evaluate(buttonNamed('Find witnessed runs') + '?.disabled'), true);
    } finally { await browser.close(); }
  });

const harbor = 'C:\\Workspaces\\Coastal Atlas\\Survey guides';
const agentFixture = { id: 'Harbor Code', version: '1.1', executable: 'C:/agents/harbor.exe', capabilitiesVerified: true, permissionRelay: true,
  editModes: ['ask_before_editing'], workingDirectory: harbor, destination: 'Harbor Code', billingMode: 'Local' };

test('the VS Code project menu shows the admitted display name once it arrives',
  { skip: browserSkip }, async () => {
    const browser = await browserHarness();
    try {
      await loadShell(browser);
      const initial = initialState();
      const tree = new WindowProjectTree({
        scope: () => ({ scope_identity: '01'.repeat(32), window_scope_selection: {
          namespace: '02'.repeat(16), expected_catalog_revision: 7, project_ids: [project], index_ids: [],
        } }),
        names: () => undefined,
        async projectName(id) { assert.equal(id, project); return 'Payout demo'; },
        transport: () => ({ async request() { throw Error('Fixture contains no index details'); }, close() {} }),
        changed() {},
      });
      const present = emitter(browser);
      const menu = 'document.querySelector(\'select[aria-label="Project"]\')';
      const shown = () => browser.evaluate('[' + menu + '.selectedOptions[0].textContent, document.querySelector(".project-pick small").textContent]');
      await present({ ...initial, tree: tree.forDisplay(initial), project, projects: [{ id: project, name: '', indexes: [] }] });
      await browser.observed(menu + '?.selectedOptions[0]?.textContent === "Unnamed project"');
      assert.deepEqual(await shown(), ['Unnamed project', 'No indexed folders']);
      await tree.prepareOverview();
      assert.equal(tree.reviewProjects()[0].id, project);
      assert.equal(tree.reviewProjects()[0].name, 'Payout demo');
      await present({ ...initial, tree: tree.forDisplay(initial), project,
        projects: [{ id: project, name: 'Payout demo', indexes: [{ id: indexes[0].id, name: 'Survey guides' }] }] });
      await browser.observed(menu + '?.selectedOptions[0]?.textContent === "Payout demo"');
      assert.deepEqual(await shown(), ['Payout demo', '1 indexed folder']);
      assert.deepEqual(await browser.evaluate('[...' + menu + '.options].map(option=>option.textContent)'),
        ['Payout demo', 'Choose folders for this window…']);
      await browser.evaluate('{const menu=' + menu + ';menu.value="choose-folders";menu.dispatchEvent(new Event("change",{bubbles:true}));}');
      assert.deepEqual(await browser.evaluate('posts.filter(message=>message.type==="setup.folders"||message.type==="project")'), [{ type: 'setup.folders' }]);
      assert.equal(await browser.evaluate(menu + '.selectedOptions[0].textContent'), 'Payout demo');
    } finally { await browser.close(); }
  });

test('editor connection keeps the title and navigation before the host sends state', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    assert.doesNotMatch(workbenchHtml('fixture'), /settlement date|cut scene|payout|exporter patch/i, 'no role or sample question is in the page');
    await browser.observed(current + ' === "Search"');
    assert.match(await browser.evaluate('document.querySelector(".wk-title-bar").innerText'), /AIRK Workbench/);
    assert.match(await browser.evaluate('document.querySelector(".wk-main [role=status]").innerText'), /Connecting to the Workbench/);
    assert.deepEqual(await browser.evaluate('[...document.querySelectorAll(\'nav[aria-label="Workbench pages"] .wk-nav-label\')].map(label=>label.textContent)'),
      ['Search', 'Evidence', 'Context', 'Activity', 'Records', 'Management', 'Help']);
    assert.equal(await browser.evaluate('document.querySelector(\'select[aria-label="Project"]\').disabled'), true);
    assert.equal(await browser.evaluate('document.querySelector(\'input[aria-label="Search this project"]\').disabled'), true);
    await browser.evaluate(navLink('Help') + '.click()');
    await browser.evaluate(navLink('Management') + '.click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message => message.type === "help" || message.type === "management.open")'),
      [{ type: 'help' }, { type: 'management.open', screen: 'open' }]);
    await capture('connecting');
    const update = emitter(browser);
    const state = { ...initialState(), navigation: { destination: 'Evidence', sequence: 1 } };
    await update(state);
    await browser.observed(current + ' === "Evidence"');
    await browser.evaluate(navLink('Search') + '.click()');
    await update(state);
    await browser.observed(current + ' === "Search"');
    await update({ ...state, navigation: { destination: 'Records', sequence: 2 } });
    await browser.observed(current + ' === "Records"');
  } finally { await browser.close(); }
});

test('Evidence can read a scoped project folder before any search', { skip: browserSkip }, async () => {
  const browser = await browserHarness();
  try {
    await loadShell(browser);
    const folder = indexes[0];
    const state = { ...initialState(), tree: { binding: 'project-fixture', label: 'Harbor', nodes: [] }, project,
      projects: [{ id: project, name: 'Harbor', indexes: [{ id: folder.id, name: 'Harbor sources' }, { id: indexes[1].id, name: 'Harbor notes' }] }],
      navigation: { destination: 'Evidence', sequence: 1 } };
    await emitter(browser)(state);
    const area = 'document.querySelector(\'[aria-label="Project evidence"]\')';
    const picker = area + '?.querySelector(\'[data-help-action="evidence-folder"]\')';
    const search = area + '?.querySelector("form input")';
    await browser.observed(search + ' && !(' + search + ').disabled');
    assert.deepEqual(await browser.evaluate('[...(' + picker + ').options].map(option => option.textContent)'),
      ['All selected folders', 'Harbor sources', 'Harbor notes']);
    await browser.evaluate('(() => { const picker = ' + picker + '; picker.selectedIndex = 1;'
      + 'picker.dispatchEvent(new Event("change",{bubbles:true})); })()');
    await browser.evaluate('(() => { const input = ' + search + '; input.value = "wb_probe";'
      + 'input.dispatchEvent(new Event("input",{bubbles:true})); })()');
    const submit = area + '.querySelector("button[type=submit]")';
    await browser.observed('!' + submit + '.disabled');
    await browser.evaluate(submit + '.click()');
    await browser.observed('posts.some(message => message.type === "evidence.read")');
    const posted = await browser.evaluate('posts.find(message => message.type === "evidence.read")');
    assert.equal(posted?.tool, 'airk_search');
    assert.deepEqual(posted?.arguments?.index_ids, [folder.id]);
    assert.equal(posted?.arguments?.query, 'wb_probe');
  } finally { await browser.close(); }
});

test('the editor permission controls dispatch the native save and clear requests', { skip: browserSkip }, async () => {
  const browser = await browserHarness();
  try {
    await loadShell(browser);
    const base = initialState();
    const policy = { agent: agentFixture.id, saved_level: null, settings_revision: 'one', full_access_acknowledged: false };
    const permission = { policy, effective: 'ask_before_editing', requested: { level: 'ask_before_editing', source: 'draft' } };
    const present = saved => emitter(browser)({ ...base, composer: { ...base.composer, checked: true, selectedClient: agentFixture.id,
      clients: [agentFixture], folders: [harbor], folder: harbor,
      permission: { ...permission, policy: { ...policy, saved_level: saved ? 'ask_before_editing' : null } } } });
    await present(false);
    const options = '[...document.querySelectorAll("details.wk-conversation-options")][0]';
    await browser.observed(options + '?.querySelector("summary")?.textContent === "Instructions and saved permission"');
    assert.deepEqual(await browser.evaluate('[...document.querySelector(\'[data-help-action="permission-level"]\').options].map(option=>option.textContent)'),
      ['Ask before editing', 'Edit automatically', 'Full access']);
    assert.equal(await browser.evaluate(options + '.open'), false);
    await browser.evaluate(options + '.querySelector("summary").click()');
    await browser.observed(buttonNamed('Save for this agent'));
    assert.equal(await browser.evaluate(buttonNamed('Clear saved level')), null);
    await browser.evaluate(buttonNamed('Save for this agent') + '.click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message => message.type === "composer.saveLevel")'), [{ type: 'composer.saveLevel' }]);
    await present(true);
    await browser.observed(buttonNamed('Clear saved level'));
    assert.equal(await browser.evaluate(options + '.open'), true, 'A new state keeps the options open');
    await browser.evaluate(buttonNamed('Clear saved level') + '.click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message => message.type === "composer.clearLevel")'), [{ type: 'composer.clearLevel' }]);
  } finally { await browser.close(); }
});

test('an uncertain failed turn offers Stop only while teardown remains unconfirmed', { skip: browserSkip }, async () => {
  const browser = await browserHarness();
  try {
    await loadShell(browser);
    const base = initialState();
    const turn = stop_status => ({ phase: 'uncertain', stop_status, terminal_kind: null,
      agent_failure: { reason: 'agent_error', message: 'The agent stopped answering.' },
      receipt: { adapter_id: agentFixture.id, click_id: '11'.repeat(16), conversation_id: '22'.repeat(16) } });
    const offered = [];
    for (const stop_status of ['not_started', 'stopped', 'unconfirmed']) {
      await emitter(browser)({ ...base, composer: { ...base.composer, checked: true, clients: [agentFixture], selectedClient: agentFixture.id,
        folders: [harbor], folder: harbor, turn: turn(stop_status) } });
      await browser.observed('document.querySelector(\'[aria-label="Agent feedback"]\') && ' + buttonNamed(stop_status === 'unconfirmed' ? 'Stop' : 'Send'));
      offered.push(await browser.evaluate('!!' + buttonNamed('Stop')));
    }
    assert.deepEqual(offered, [false, false, true]);
  } finally { await browser.close(); }
});

test('the shared Workbench page keeps navigation and search legible at 600 px', { skip: browserSkip }, async () => {
  const browser = await browserHarness();
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 600, height: 800, deviceScaleFactor: 1, mobile: false });
    await loadShell(browser);
    await emitter(browser)({ ...initialState(), tree: { binding: 'layout-fixture', label: 'Coastal Atlas', nodes: [] },
      project, projects: [{ id: project, name: 'Coastal Atlas', indexes: [{ id: indexes[0].id, name: 'Survey guides' }] }] });
    const navigation = 'document.querySelector(\'nav[aria-label="Workbench pages"]\')';
    await browser.observed(current + ' === "Search" && document.querySelector(\'select[aria-label="Project"]\')?.selectedOptions[0]?.textContent === "Coastal Atlas"');
    const links = await browser.evaluate(`[...${navigation}.querySelectorAll('a')].map(link => ({
      label: link.querySelector('.wk-nav-label').textContent, iconHidden: link.querySelector('svg').getAttribute('aria-hidden'),
      icon: link.querySelector('svg path').getAttribute('d'), shown: link.getBoundingClientRect().width > 0,
    }))`);
    assert.equal(links.length, 7);
    assert.ok(links.every(link => link.label && link.iconHidden === 'true' && link.shown));
    assert.equal(new Set(links.map(link => link.icon)).size, links.length);
    const search = navLink('Search');
    await browser.evaluate(navLink('Help') + '.focus()');
    assert.equal(await browser.evaluate('document.activeElement === ' + navLink('Help')), true);
    const layout = await browser.evaluate(`(() => {
      const search = document.querySelector('input[aria-label="Search this project"]');
      const styles = getComputedStyle(search);
      const context = document.createElement('canvas').getContext('2d');
      context.font = styles.font;
      const available = search.clientWidth - parseFloat(styles.paddingLeft) - parseFloat(styles.paddingRight);
      const menu = document.querySelector('select[aria-label="Project"]').getBoundingClientRect();
      const rail = document.querySelector('.wk-rail').getBoundingClientRect();
      return { placeholder: search.placeholder, fits: context.measureText(search.placeholder).width <= available,
        menuInRail: menu.left >= rail.left - 1 && menu.right <= rail.right + 1,
        fitsViewport: document.documentElement.scrollWidth <= innerWidth };
    })()`);
    assert.deepEqual(layout, { placeholder: 'Search this project', fits: true, menuInRail: true, fitsViewport: true });
    assert.equal(await browser.evaluate(search + '.getAttribute("aria-current")'), 'page');
  } finally {
    await browser.close();
  }
});

test('the shipped editor shell shows the reviewed turn, blocked previews and project cutoffs',
  { skip: browserSkip }, async t => {
    const browser = await browserHarness();
    try {
      await browser.call('Emulation.setDeviceMetricsOverride',{width:1680,height:1030,deviceScaleFactor:1,mobile:false});
      const capture = await loadShell(browser, t);
      const initial = initialState();
      const emit = emitter(browser);
      const folderRow = { id: indexes[0].id, name: 'Survey guides' };
      const state = {...initial,roots:[{ id: indexes[0].id, name: 'Survey guides', root: 'C:/Fixture/Survey guides' }],
        project, projects: [{ id: project, name: 'Coastal Atlas', indexes: [folderRow] }],
        tree:{binding:'fixture',label:'Coastal Atlas',nodes:[{id:'p',kind:'project',label:'Project',
        children:[{id:'i',kind:'index',label:'Manuscript',path:'fixture/root',status:'1 root',watchLabel:'Watch paused',coverage:'Search coverage · complete',readiness:'Readiness unavailable',children:[{id:'r',kind:'root',label:'source3',path:'fixture/root',children:[{id:'f',kind:'file',label:'survey.md',path:'fixture/root/survey.md'}]}]}],status:'Some items aren\u2019t shown',partial:true}]}};
      const present = composer => emit({ ...state, composer });
      await present(initial.composer);
      await browser.observed(buttonNamed('Browse files'));
      await browser.evaluate(buttonNamed('Browse files') + '.click()');
      await browser.observed('document.querySelector(".wk-project-tree details > summary")?.innerText.includes("Some items aren\\u2019t shown")');
      await browser.evaluate('document.querySelector(".wk-project-tree details").open=true');
      const index='document.querySelector(".wk-project-tree .wk-named-root")';
      const name=index+'?.querySelector(":scope > summary > span[title]")';
      await browser.observed(name+'?.textContent==="Manuscript" && '+name+'.title.includes("Update monitoring paused")');
      await browser.evaluate(index+'.open=true');
      await browser.observed(index+'.querySelector(":scope > .wk-tree-status")?.textContent.replaceAll("\\u2009"," ")==="1 root · Update monitoring paused · Searched · Index status unknown"');
      const width = await browser.evaluate('(()=>{const row='+index+'.querySelector(":scope > .wk-tree-status");return {needed:row.scrollWidth,available:row.clientWidth};})()');
      assert.ok(width.needed<=width.available+1,'Expanded root status width '+JSON.stringify(width));
      // A file of the tree opens the file itself. It is not a passage, so the tree does not add its first line.
      const treeFile = 'document.querySelector(\'.wk-project-tree [data-tree-id="f"]\')';
      assert.equal(await browser.evaluate(treeFile + '.textContent'), 'survey.md');
      assert.doesNotMatch(await browser.evaluate('document.querySelector(".wk-project-tree").textContent'), /Add to context|Open cited file|First indexed line/);
      await browser.evaluate(treeFile + '.click()');
      await browser.evaluate(index + '.querySelector(\'[data-tree-id="i/jobs"]\').click()');
      assert.deepEqual(await browser.evaluate('posts.filter(message=>message.type==="open"||message.type==="tree.manage")'),
        [{ type: 'open', id: 'f' }, { type: 'tree.manage', id: 'i', screen: 'jobs' }]);

      const attachment = JSON.stringify({ schema: 'airk.workbench.attachment/1', items: [{
        origin: { index_id: indexes[0].id, source_root_id: indexes[0].rootId, source_relative_path: 'survey.md', publication: indexes[0].publication },
        lines: { first: 12, last: 12 }, text: 'Record the highest water level after the tide turns.',
      }] });
      const client = agentFixture;
      const excerpt = { id: 'survey-excerpt', nativeId: 'ae'.repeat(16), label: 'Survey guide',
        originalText: 'Record the highest water level after the tide turns.', text: 'Record the highest water level after the tide turns.',
        origin: { index_id: indexes[0].id, source_root_id: indexes[0].rootId, source_relative_path: 'survey.md', publication: indexes[0].publication },
        lines: { first: 12, last: 12 }, edit: 'original', pinned: true, removed: false };
      const composer = { ...initial.composer, prompt: 'Review the survey guide', clients: [client], selectedClient: client.id, askBeforeEditing: true,
        items: [excerpt], checked: true, folders: [harbor], folder: harbor };
      const request = {packet_id:'fixture-packet',packet_sha256:'0'.repeat(64),destination:client.destination,prompt:'Review the survey guide',
        skill:{name:'Survey guide review',text:'Cite the indexed tide measurement instructions.'},
        history:[{role:'user',text:'Check whether the tide reading needs a time stamp.'}],
        attachment_utf8:attachment,attachment_budget_bytes:4096,context_enabled:true};
      const preview = { request, clientId: client.id, draftRevision: composer.revision,
        binding: { working_directory: client.workingDirectory, adapter_id: client.id, adapter_version: client.version, destination: client.destination, effective_edit_mode: 'ask_before_editing' },
        previewBinding: { scope: { project_ids: [project, 'prj_other'], index_ids: [indexes[0].id, indexes[1].id, 'idx_unknown'] } },
        scopeNames: { projects: [{ id: project, name: 'Coastal Atlas', members: [indexes[0].id] },
          { id: 'prj_other', name: 'Dune Survey', members: [indexes[1].id] }],
          folders: [{ id: indexes[0].id, name: 'Survey guides' }, { id: indexes[1].id, name: 'Tide charts' }] },
        receipt: { included_item_ids: [excerpt.nativeId], omissions: [{item_id:'source1',reason:'secret_redaction',secret_rule:'private_key_marker'}] } };
      await present(composer);
      await browser.observed(buttonNamed('Preview outgoing turn') + '?.disabled === false');
      const pane = 'document.querySelector(".wk-agent")';
      assert.equal(await browser.evaluate(pane + '.querySelector(\'[data-help-action="include-context"]\').parentElement.textContent.trim()'), 'Attach selected evidence (1 item)');
      assert.doesNotMatch(await browser.evaluate(pane + '.textContent'), /sub-agents|Propose Options|Use in draft|Send screen context/i, 'the message has no control that does nothing');
      await present({ ...composer, preview });
      const review = 'document.querySelector(\'[aria-label="Outgoing message"]\')';
      await browser.observed('document.querySelector(".wk-header h1")?.textContent === "Review outgoing message" && ' + review);
      assert.equal(await browser.evaluate(current), 'Context');
      const said = await browser.evaluate(review + '.innerText');
      for (const text of ['Review the survey guide', 'Check whether the tide reading needs a time stamp.', 'Survey guides · survey.md · line 12',
        'Record the highest water level after the tide turns.', 'Sensitive content · private key marker']) assert.ok(said.includes(text), text + ' in ' + said);
      assert.equal(await browser.evaluate(review + '.querySelector("details").open'), false);
      assert.equal(await browser.evaluate(review + '.querySelector("details pre").textContent'), 'Cite the indexed tide measurement instructions.');
      const reviewed = 'document.querySelector(".wk-agent dl.reviewed")';
      assert.match(await browser.evaluate(reviewed + '.innerText'),
        /Can read\s+Coastal Atlas: Survey guides[\s\S]*Dune Survey: Tide charts[\s\S]*AIRK could not name folder idx_unknown/);
      assert.match(await browser.evaluate(reviewed + '.innerText'), /Agent\s+Harbor Code[\s\S]*Working folder\s+C:\\Workspaces\\Coastal Atlas\\Survey guides[\s\S]*Permission\s+Ask before editing[\s\S]*Billing\s+Unknown[\s\S]*Sub-agents\s+Off\. The terminal Workbench can allow them with \/subagents on\./);
      assert.equal(await browser.evaluate(pane + '.querySelectorAll("input").length'), 0, 'Sub-agents is information, not a control');
      assert.equal(await browser.evaluate(buttonNamed('Send') + '.disabled'), false);
      await capture('outgoing-preview');

      const helpPreview = { ...preview, request: { ...request, context_enabled: false, history: [],
        skill: { name: 'Help chat', text: 'Use AIRK release Help to answer the question.' } },
        binding: { ...preview.binding, effective_edit_mode: 'read_only' } };
      await present({ ...composer, helpChat: true, preview: helpPreview });
      await browser.observed(reviewed + '.querySelectorAll("dd")[3]?.textContent === "Release guides"');

      const screenOrigin = { screen_context: { operation: 'covering_tests', read_scope_id: 'ab'.repeat(32) } };
      const exactScreenText = JSON.stringify({ arguments: { path: 'api/settlement.ts' }, result: {
        schema: 'airk.agent.tests/1', target: { path: 'api/settlement.ts' },
        links: [{ path: 'tests/settlement.test.ts', tests: ['checks the settlement date'] }],
        catalog_entry: 'fixture-engineering-token',
      } }, null, 2);
      const screenItem = { ...excerpt, id: 'covering-tests', nativeId: 'af'.repeat(16), label: 'Covering tests', origin: screenOrigin, lines: null,
        text: exactScreenText, originalText: exactScreenText };
      const screenAttachment = JSON.stringify({ schema: 'airk.workbench.attachment/1',
        items: [{ origin: screenOrigin, lines: null, text: exactScreenText }] });
      await present({ ...composer, items: [screenItem], preview: { ...preview,
        request: { ...request, packet_id: 'screen-packet', attachment_utf8: screenAttachment },
        receipt: { included_item_ids: [screenItem.nativeId], omissions: [] } } });
      await browser.observed(review + '?.innerText.includes("tests/settlement.test.ts")');
      assert.match(await browser.evaluate(review + '.innerText'),
        /Covering tests · From this screen[\s\S]*Covering tests for api\/settlement.ts[\s\S]*checks the settlement date/);
      assert.ok(!(await browser.evaluate('document.body.innerText')).includes('fixture-engineering-token'));
      await capture('outgoing-screen-evidence');

      await present({ ...composer, clients: [{ ...client, editModes: ['automatic'] }], preview });
      await browser.observed('document.querySelector(".wk-agent .why")?.textContent === "Choose a permission."');
      assert.equal(await browser.evaluate(buttonNamed('Send') + '.disabled'), true);
      await present({ ...composer, preview, previewStale: true });
      await browser.observed('document.querySelector(".wk-agent .why")?.textContent === "The draft changed. Preview it again before sending."');
      assert.match(await browser.evaluate(review + '.innerText'), /^The draft changed after this preview\./, 'the review stays and says that it is out of date');
      assert.equal(await browser.evaluate('document.querySelector(".wk-header h1").textContent'), 'Review outgoing message');
      assert.equal(await browser.evaluate(buttonNamed('Send') + '.disabled'), true);
      assert.equal(await browser.evaluate(buttonNamed('Preview outgoing turn') + '.disabled'), false);
      await capture('outgoing-changed');

      await present({...composer,preview:{blocked:{reason:'oversized_pins',requiredBytes:4200,budget:4096,pinIds:[excerpt.nativeId]},
        receipt:{omissions:[]}}});
      await browser.observed('[...document.querySelectorAll(".wk-agent [role=alert]")].some(el=>el.innerText.includes("Pinned items need 4,200 bytes and the limit is 4,096"))');
      assert.ok(await browser.evaluate(buttonNamed('Send') + '.disabled'));
      await capture('outgoing-blocked');
      await present({...composer,problem:'AIRK could not prepare the outgoing message. Preview it again.'});
      await browser.observed('[...document.querySelectorAll(".wk-agent [role=alert]")].some(el=>el.innerText.includes("could not prepare the outgoing message"))');
      assert.ok(await browser.evaluate(buttonNamed('Send') + '.disabled'));
      await capture('outgoing-error');

      const turn = { phase: 'streaming', stop_status: 'running', terminal_kind: null,
        receipt: { adapter_id: 'claude', click_id: '11'.repeat(16), conversation_id: '22'.repeat(16) } };
      await present({ ...composer, turn });
      await browser.observed(buttonNamed('Stop') + '?.disabled === false');
      assert.equal(await browser.evaluate(buttonNamed('Send')), null);
      assert.equal(await browser.evaluate(buttonNamed('Check turn status')), null);
      await present({ ...composer, turn: { ...turn, phase: 'terminal', terminal_kind: 'cancelled', stop_status: 'stopped' } });
      await browser.observed('!' + buttonNamed('Stop') + ' && ' + buttonNamed('Send'));
      await browser.observed('document.querySelector(".wk-agent").innerText.includes("Stopped")');
    } finally { await browser.close(); }
  });

test('editor Context lists the added passages and says how to add one when it is empty', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const initial = initialState();
    const index = indexes[0];
    const passage = 'Record the tide level at the time of the survey.';
    const pin = { id: 'survey-passage', nativeId: '71'.repeat(16), label: 'Tide survey guide',
      origin: { source_relative_path: 'survey.md', index_id: index.id, source_root_id: index.rootId, publication: index.publication },
      lines: { first: 12, last: 12 }, edit: 'original', originalText: passage, text: passage, pinned: true, removed: false };
    const state = { ...initial, roots: [{ id: index.id, name: 'Survey guides', root: index.root }],
      tree: { label: 'Coastal Atlas', binding: 'context-fixture', nodes: [] } };
    const present = items => emitter(browser)({ ...state, composer: { ...initial.composer, items } });
    const area = 'document.querySelector(".wk-context-page")', titles = '[...' + area + '.querySelectorAll(".wk-context-entry > h2")].map(row=>row.textContent)';
    await present([]);
    await browser.observed(navLink('Context'));
    await browser.evaluate(navLink('Context') + '.click()');
    await browser.observed(current + ' === "Context" && ' + area);
    assert.match(await browser.evaluate(area + '.innerText'), /0 in context · 0 removed · 0 pinned[\s\S]*No evidence in this draft/);
    assert.equal(await browser.evaluate(navLink('Context') + '.querySelector(".wk-count")'), null);
    await capture('context-empty');

    const unpinned = { ...pin, id: 'other-passage', nativeId: '72'.repeat(16), label: 'Loose notes', pinned: false };
    await present([pin, unpinned]);
    await browser.observed(area + '.innerText.includes("2 in context · 0 removed · 1 pinned")');
    assert.deepEqual(await browser.evaluate(titles), ['Tide survey guidePinned', 'Loose notes']);
    assert.equal(await browser.evaluate(navLink('Context') + '.querySelector(".wk-count").textContent'), '2');

    await present([{ ...pin, removed: true }, unpinned]);
    await browser.observed(area + '.innerText.includes("1 in context · 1 removed · 0 pinned")');
    assert.deepEqual(await browser.evaluate(titles), ['Loose notes']);
    await browser.evaluate(buttonNamed('Removed') + '.click()');
    await browser.observed(area + '.innerText.includes("Tide survey guide")');
    await capture('context-removed');
    await browser.evaluate(buttonNamed('Restore') + '.click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message=>message.type==="composer.item")'),
      [{ type: 'composer.item', id: pin.id, action: 'restore' }]);
  } finally { await browser.close(); }
});

test('editor selection keeps keyboard focus and preserves the original excerpt on cancel', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const initial = initialState();
    const original = 'Tide level café\nRecord the time.';
    const item = { id: 'fixture-selection', nativeId: '71'.repeat(16), label: 'Survey guide',
      origin: { source_relative_path: 'survey.md', index_id: indexes[0].id, source_root_id: indexes[0].rootId, publication: indexes[0].publication },
      lines: { first: 12, last: 13 }, edit: 'original', originalText: original, text: original, pinned: false, removed: false };
    const state = { ...initial, roots: [{ id: indexes[0].id, name: 'Survey guides', root: indexes[0].root }],
      tree: { label: 'Coastal Atlas', binding: 'excerpt-fixture', nodes: [] }, composer: { ...initial.composer, items: [item] } };
    const present = (value, changed) => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state: { ...state, composer: { ...state.composer, items: [value], changed } } }) + '})); true');
    await present(item);
    const text = (tag, label) => '[...document.querySelectorAll(".wk-work '+ tag +'")].find(node=>node.textContent.trim()===' + JSON.stringify(label) + ')';
    await browser.observed(navLink('Context'));
    await browser.evaluate(navLink('Context') + '.click()');
    await browser.observed(current + ' === "Context"');
    const excerpt = 'document.querySelector(".wk-work .wk-context-entry")';
    await browser.evaluate(text('button', 'Trim excerpt') + '.click()');
    await browser.observed('document.activeElement === ' + excerpt + '.querySelector("textarea")');
    assert.equal(await browser.evaluate(excerpt + '.querySelector("textarea").value'), original);
    await browser.evaluate(text('button', 'Keep selection') + '.click()');
    await browser.observed(excerpt + '?.querySelector("[role=alert]")?.innerText.includes("Select text")');
    assert.equal(await browser.evaluate('posts.filter(message=>message.type==="composer.item").length'), 0);
    await browser.evaluate(text('button', 'Cancel') + '.click()');
    await browser.observed(text('button', 'Trim excerpt'));
    await browser.evaluate(text('button', 'Trim excerpt') + '.click()');
    const editor = excerpt + '.querySelector("textarea")';
    await browser.observed(editor);
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await browser.observed('(() => {const box=' + editor + '.getBoundingClientRect(), page=document.querySelector(".wk-work").getBoundingClientRect();return box.width>0 && box.left>=page.left-1 && box.right<=page.right+1;})()');
    await browser.evaluate(excerpt + '.querySelector("textarea").setSelectionRange(0, 15)');
    await capture('context-selection');
    await browser.evaluate(text('button', 'Cancel') + '.click()');
    await browser.observed('document.activeElement === ' + excerpt + '.querySelector("h2") && document.activeElement.textContent === "Survey guide"');
    assert.equal(await browser.evaluate(excerpt + '.querySelector("pre").innerText'), original);
    await browser.evaluate(text('button', 'Trim excerpt') + '.click()');
    await browser.observed(editor);
    await browser.evaluate(excerpt + '.querySelector("textarea").setSelectionRange(0, 15)');
    await browser.evaluate(text('button', 'Keep selection') + '.click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message=>message.type==="composer.item")'),
      [{type: 'composer.item', id: item.id, action: 'trim', start: 0, end: Buffer.byteLength(original.slice(0, 15))}]);
    await present({ ...item, edit: 'trimmed', text: original.slice(0, 15), trimStart: 0, trimEnd: Buffer.byteLength(original.slice(0, 15)) },
      { serial: 1, change: 'trimmed', id: item.id, title: 'Survey guide' });
    await browser.observed(text('button', 'Restore original excerpt'));
    await browser.evaluate(text('button', 'Restore original excerpt') + '.click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message=>message.type==="composer.item").at(-1)'),
      {type: 'composer.item', id: item.id, action: 'original'});
  } finally { await browser.close(); }
});

test('shipped editor cards follow native scores across indexes and restore ordinary order from the same read',
  { skip: browserSkip }, async t => {
    const browser = await browserHarness();
    try {
      const capture = await loadShell(browser, t);
      const present = emitter(browser);
      const state = { ...initialState(), tree: { label: 'Coastal Atlas', binding: 'search-fixture', nodes: [] }, project,
        projects: [{ id: project, name: 'Coastal Atlas', indexes: [{ id: 'first', name: 'Survey guides' }, { id: 'second', name: 'Harbor handbook' }] }] };
      const row = (id, name, indexId) => ({
        id, name, indexId, indexName:indexId === 'first' ? 'Survey guides' : 'Harbor handbook', relative:name+'.rs', role:'Evidence', sourceState:'current', coverage:'complete',
        text:'Full '+name, startLine:1, endLine:1, origin:{index_id:indexId,source_relative_path:name+'.rs', publication:indexes[indexId === 'first' ? 0 : 1].publication},
      });
      const results = [row('a','Alpha','first'),row('b','Beta','second'),row('c','Gamma','first')];
      const coverage = ['Survey guides', 'Harbor handbook'].map((name, position) => ({
        indexId: position ? 'second' : 'first', name, coverage: 'complete', reasons: [],
        summary: searchMemberSummary(name, {}, { publication: indexes[position].publication, freshness: { live_source_verified: true } },
          undefined, { state: 'complete' }),
      }));
      const details = 'document.querySelector(".wk-work details")';
      const scored = {state:'scored',availability:'verified',profile_sha256:'09'.repeat(32),ordinary_count:3,eligible_count:3,
        scored:[{ordinary_rank:2,score:0.9,scored_passage_tokens:30},{ordinary_rank:1,score:0.6}]};
      for (const [generation, ids, expected] of [[1, undefined, ['Beta','Alpha','Gamma']], [2,['c','a'],['Gamma','Alpha','Beta']]]) {
        const searchRead = {request:{arguments:{query:'combined'}}, response:{structuredContent:{members:[{index_id:'first'},{index_id:'second'}],
          ranking:['a','b','c'],cursor:'retained'},_meta:{'airk.workbench.search-scoring/1':scored}}};
        await present({...state,generation,initialized:true,query:'combined',asked:{query:'combined',kind:'code'},results,codeScoring:scored,scoredCodeIds:ids,searchRead,
          coverage, rows: { a: { opened: { text: 'Full Alpha', truncated: false, observation: searchRead } } }});
        await browser.observed('document.querySelectorAll(".wb-citations .wk-result-title").length === 3');
        assert.deepEqual(await browser.evaluate('[...' + details + '.querySelectorAll(".detail-list li")].map(el=>el.textContent.trim())'), [
          'Survey guides · Indexed version 1 · Up to date · Searched · Text not checked · 2 matches',
          'Harbor handbook · Indexed version 2 · Up to date · Searched · Text not checked · 1 match',
          '2 of 3 passages scored before the time limit.',
        ]);
        assert.equal(await browser.evaluate(details + '.open'), false);
        assert.equal(await browser.evaluate('!!(' + details + '.compareDocumentPosition(document.querySelector(".wb-citations")) & Node.DOCUMENT_POSITION_FOLLOWING)'), true);
        const titles = () => browser.evaluate('[...document.querySelectorAll(".wb-citations .wk-result-title")].map(el=>el.textContent)');
        assert.deepEqual(await titles(), expected);
        assert.match(await browser.evaluate('document.querySelector(".wb-citations .wk-score").title'), /0[.]90.*position before scoring 2.*30 tokens/);
        const order = 'document.querySelector(\'[data-help-action="show-order"]\')';
        assert.equal(await browser.evaluate(order + '.textContent'), 'Show ordinary order');
        await browser.evaluate(order + '.click()');
        assert.deepEqual(await titles(), ['Alpha','Beta','Gamma']);
        assert.equal(await browser.evaluate('document.querySelectorAll(".wb-citations .wk-score").length'),0);
        await browser.evaluate(order + '.click()');
        assert.deepEqual(await titles(), expected);
        assert.deepEqual(await browser.evaluate('JSON.parse(' + details + '.querySelector("pre").textContent)'), { search: searchRead, outlines: [] });
      }
      await browser.observed('document.querySelector(".wb-citations .passage")?.innerText.includes("Full Alpha")');
      // What the search left out waits in Details, and is said once. Above the results there is only the status line.
      const notes = ['Outlines are limited to 25 files.', 'Local scoring was withheld because the reply could not be matched exactly to the stored workspace default.'];
      await present({ ...state, generation: 3, initialized: true, query: 'combined', asked: { query: 'combined', kind: 'code' }, results, coverage,
        codeScoring: scored, searchLimitNote: notes[0], scoringWithheld: notes[1], scoring: { state: 'fixture' }, scoringLines: ['Local scoring is on.'] });
      await browser.observed(details + '?.textContent.includes(' + JSON.stringify(notes[0]) + ')');
      const card = 'document.querySelector(".wk-work section.wk-task")';
      assert.deepEqual(await browser.evaluate('(()=>{const card=' + card + ',list=card.querySelector(".wb-citations");return [...card.children].slice(0,[...card.children].indexOf(list)).map(node=>node.className||node.tagName);})()'),
        ['results-head', 'DETAILS']);
      assert.equal(await browser.evaluate(details + '.open'), false);
      const shown = await browser.evaluate(card + '.innerText'), all = await browser.evaluate(card + '.textContent');
      for (const note of [...notes, '2 of 3 passages scored before the time limit.']) {
        assert.equal(shown.includes(note), false, 'closed: ' + note);
        assert.equal(all.split(note).length, 2, 'once: ' + note);
      }
      await browser.evaluate(buttonNamed('Open Local scoring settings') + '.click()');
      assert.deepEqual(await browser.evaluate('posts.filter(message=>message.type==="scoring.settings")'), [{ type: 'scoring.settings' }]);
      await capture('search');
      for (const [scoring, codeScoring, kind, said] of [
        [{ search_enabled: false }, undefined, 'passages', 'local scoring is off'], [{ search_enabled: false }, undefined, 'code', 'local scoring is off'],
        [{ search_enabled: false }, undefined, 'documents', ''], [{ search_enabled: true }, undefined, 'passages', ''],
        [{ search_enabled: true }, { state: 'ordinary', reason: 'timed_out' }, 'passages', 'scoring did not finish in time'],
      ]) {
        await present({ ...state, generation: 4, initialized: true, query: 'combined', asked: { query: 'combined', kind }, results, coverage, codeScoring, scoring, scoringLines: [] });
        await browser.observed(details + '?.querySelector("summary").textContent === ' + JSON.stringify(said ? 'Details · ' + said : 'Details'));
        assert.equal(await browser.evaluate(details + '.open'), false);
        assert.equal((await browser.evaluate(card + '.textContent')).split('Showing index order because ' + said + '.').length, said ? 2 : 1);
      }
      for (const [scene, disposition, selector, text] of [
        ['search-fresh', {}, '.wk-work .empty', 'Search for a name, a setting or a question'],
        ['search-loading', { busy: true, query: 'high tide' }, '.wk-work [role=status]', 'Searching 2 indexes'],
        ['search-empty', { initialized: true, query: 'high tide', asked: { query: 'high tide', kind: 'passages' }, coverage: coverage.slice(0, 1) },
          '.wk-work .empty', 'Nothing in Coastal Atlas matches “high tide”.'],
        ['search-unsearched', { initialized: true, query: 'high tide', asked: { query: 'high tide', kind: 'passages' } }, '.wk-work [role=status]', 'No matches · 0 of 2 indexes searched'],
        ['search-error', { initialized: true, query: 'high tide', failure: { code: 'workbench_search_unavailable' } }, '.wk-work [role=alert]', 'Search failed.'],
      ]) {
        await present({ ...state, ...disposition });
        await browser.observed('document.querySelector(' + JSON.stringify(selector) + ')?.innerText.includes(' + JSON.stringify(text) + ')');
        assert.equal(await browser.evaluate(current), 'Search');
        assert.equal(await browser.evaluate(buttonNamed('Open Local scoring settings')), null, scene + ': scoring is offered only beside its state');
        await capture(scene);
      }
      assert.ok(!(await browser.evaluate('document.querySelector(".wk-work [role=alert]").innerText')).includes('workbench_search_unavailable'));
    } finally { await browser.close(); }
  });

test('editor evidence shows its form, a read that goes on, an answer, a failure and closed technical details', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const index = { id: indexes[0].id, name: 'Survey guides', root: '/fixture' };
    const initial = { ...initialState(), roots: [index], tree: { label: 'Coastal Atlas', binding: 'evidence-fixture', nodes: [] } };
    const present = state => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state }) + '})); true');
    await present(initial);
    const area = 'document.querySelector(\'[aria-label="Project evidence"]\')', page = area + '.querySelector(".wk-evidence-page")';
    await browser.observed(navLink('Evidence'));
    await browser.evaluate(navLink('Evidence') + '.click()');
    await browser.observed(area + '?.innerText.includes("Enter a search query.")');
    await capture('evidence-fresh');
    await browser.evaluate('{const query=' + area + '.querySelector("form input");query.value="high tide";query.dispatchEvent(new Event("input",{bubbles:true}));}');
    const select = async task => {
      await browser.evaluate('{const tool=' + area + '.querySelector("form select");tool.value=' + JSON.stringify(task) + ';tool.dispatchEvent(new Event("change",{bubbles:true}));}');
      await browser.observed(area + '.querySelector("form select").value === ' + JSON.stringify(task));
    };
    await select('airk_symbols');
    await select('airk_search');
    await browser.observed(area + '.querySelector("form input").value === "high tide"');
    await present({ ...initial, evidence: { busy: 'read', observations: [] } });
    await browser.observed(area + '?.innerText.includes("Finding passages in Survey guides")');
    await capture('evidence-loading');
    const request = { tool: 'airk_search', arguments: { query: 'high tide' } }, response = { members: [] };
    const answer = { request, rows: [{ folder: index.name, title: 'High tide', location: 'Field Guide.md · line 12', text: 'Record the observation.', version: 'Indexed version 1' }],
      folders: [{ indexId: index.id, name: index.name, kind: 'Scope', state: 'complete', reasons: [] }], readiness: ['Source discovery ready'], more: false };
    const observations = [{ request: { name: 'airk_search' }, response }];
    await present({ ...initial, evidence: { busy: false, observations, answer } });
    await browser.observed(area + '?.innerText.includes("Field Guide.md")');
    assert.match(await browser.evaluate(area + '.innerText'), /1 match · 1 of 1 selected folder · Source discovery ready[\s\S]*Survey guides · Field Guide\.md · line 12 · Indexed version 1/);
    assert.equal(await browser.evaluate(area + '.querySelector("details").open'), false);
    assert.ok(!(await browser.evaluate(area + '.innerText')).includes(index.id));
    await capture('evidence');
    await browser.evaluate(area + '.querySelector("summary").click()');
    await capture('evidence-technical-details');
    assert.deepEqual(await browser.evaluate('JSON.parse([...' + area + '.querySelectorAll("details pre")].at(-1).textContent)'), observations);
    await present({ ...initial, evidence: { busy: false, observations, answer, failure: { message: 'AIRK could not read Survey guides. Try again.', retry: true, request } } });
    await browser.observed(page + '.querySelector("[role=alert]")?.textContent.includes("AIRK could not read Survey guides.")');
    assert.ok((await browser.evaluate(area + '.innerText')).includes('Previous result'));
    await capture('evidence-error');
    await browser.evaluate('[...' + area + '.querySelectorAll("button")].find(button=>button.textContent==="Retry").click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message => message.type === "evidence.read")'), [{ type: 'evidence.read', ...request }]);
    await present({ ...initial, evidence: { busy: false, observations, failure: { message: 'AIRK cannot access Survey guides.', retry: false, request } } });
    await browser.observed(page + '.querySelector("[role=alert]")?.textContent === "AIRK cannot access Survey guides."');
    assert.equal(await browser.evaluate('[...' + area + '.querySelectorAll("button")].some(button=>button.textContent==="Retry")'), false);
  } finally { await browser.close(); }
});

test('editor reviews a recipe file inline and checks an unconfirmed import before another apply', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const [index] = indexes, binding = '4a'.repeat(32);
    await emitter(browser)({ ...initialState(), project, projects: [{ id: project, name: 'Coastal Atlas', indexes: [] }],
      reviewProjects: [{ id: project, name: 'Coastal Atlas', binding, namespace: '5a'.repeat(16), revision: 7,
        members: [{ id: index.id, name: index.name, roots: [{ id: index.rootId, path: index.root, missing: false }] }] }] });
    const emit = data => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(data) + '})); true');
    const listen = async (type, count = 1) => {
      const expression = 'posts.filter(post => post.type === ' + JSON.stringify(type) + ')';
      await browser.observed(expression + '.length === ' + count);
      return browser.evaluate(expression + '.at(-1)');
    };
    const key = { id: 'ac'.repeat(16), origin_scope: 'source-index', kind: 'saved_query' };
    const bundle = JSON.stringify({ manifest: { classes: ['saved_query'] }, items: [
      { ...key, payload: { body: { class: 'saved_query', recipe: { title: 'Harbor inventory', inputs: { query: 'inventory' } } } } },
    ] });
    async function chooseFile() {
      await browser.evaluate(`(() => {
        const input = document.querySelector('[aria-label="Import records"] input[type=file]');
        const transfer = new DataTransfer();
        transfer.items.add(new File([${JSON.stringify(bundle)}], 'harbor.json', { type: 'application/json' }));
        input.files = transfer.files; input.dispatchEvent(new Event('change', { bubbles: true })); return true;
      })()`);
    }
    await browser.evaluate(navLink('Records') + '.click()');
    await browser.observed(buttonNamed('Import records…'));
    await browser.evaluate(buttonNamed('Import records…') + '.click()');
    const region = 'document.querySelector(\'[aria-label="Import records"]\')';
    await browser.observed(region + '?.innerText.includes("Destination folder")');
    const fileInput = region + '.querySelector("input[type=file]")';
    assert.equal(await browser.evaluate(fileInput + '.getAttribute("aria-label")'), 'Choose file');
    assert.doesNotMatch(await browser.evaluate(region + '.innerText'), /Choose file…/);
    const destination = region + '.querySelector("select")';
    await browser.evaluate(destination + '.value=' + JSON.stringify(index.id) + '; ' + destination + '.dispatchEvent(new Event("change",{bubbles:true})); true');
    await chooseFile();
    let preview = await listen('records.import.preview');
    assert.equal(preview.index, index.id);
    assert.equal(preview.bundle, bundle);
    assert.deepEqual(preview.classes, ['saved_query', 'reusable_read_plan']);
    await browser.observed(region + '.innerText.includes("Reviewing the selected file")');
    assert.equal(await browser.evaluate('posts.some(post => post.type === "records.import.apply")'), false);
    await emit({ type: 'records.result', ticket: preview.ticket, error: 'The destination folder is read only.' });
    await browser.observed(region + '.innerText.includes("The destination folder is read only.")');
    await chooseFile();
    preview = await listen('records.import.preview', 2);
    const item = { key, class: 'saved_query', outcome: 'imported' };
    const plan = { items: [item], citation_omissions: [{ ...key, class: 'saved_query', citations: [{ ordinal: 1, reason: 'outside_scope' }] }] };
    await emit({ type: 'records.result', ticket: preview.ticket, result: { plan } });
    await browser.observed(region + '.innerText.includes("Harbor inventory · Ready to import")');
    await browser.observed(region + '.innerText.includes("Citation 2 · Outside the selected folders")');
    await capture('records-import-reviewed');
    await browser.evaluate(buttonNamed('Import reviewed items') + '.click()');
    const apply = await listen('records.import.apply');
    assert.equal(apply.bundle, undefined, 'the host owns the reviewed bundle');
    await emit({ type: 'records.result', ticket: apply.ticket, error: 'The import reply was lost.' });
    await browser.observed(buttonNamed('Check saved records'));
    assert.equal(await browser.evaluate(buttonNamed('Import reviewed items')), null);
    await browser.evaluate(buttonNamed('Check saved records') + '.click()');
    const check = await listen('records.import.check');
    await emit({ type: 'records.result', ticket: check.ticket,
      result: { plan: { ...plan, items: [{ ...item, outcome: 'already_imported' }] } } });
    await browser.observed(region + '.innerText.includes("Harbor inventory · Already imported")');
    assert.equal(await browser.evaluate('posts.filter(post => post.type === "records.import.apply").length'), 1);
    await chooseFile();
    preview = await listen('records.import.preview', 3);
    await emit({ type: 'records.result', ticket: preview.ticket, result: { plan } });
    await browser.observed(region + '.innerText.includes("Harbor inventory · Ready to import")');
    await browser.evaluate(buttonNamed('Import reviewed items') + '.click()');
    const confirmed = await listen('records.import.apply', 2);
    await emit({ type: 'records.result', ticket: confirmed.ticket, result: { result: { items: [item] } } });
    await browser.observed(region + '.innerText.includes("Harbor inventory · Imported")');
    assert.equal(await browser.evaluate('posts.some(post => post.type === "search.run")'), false);

    await chooseFile();
    preview = await listen('records.import.preview', 4);
    await browser.evaluate(buttonNamed('Cancel') + '.click()');
    await browser.observed('!' + region);
    await emit({ type: 'records.result', ticket: preview.ticket, result: { plan } });
    await browser.evaluate(buttonNamed('Import records…') + '.click()');
    await browser.observed(region + '?.innerText.includes("Destination folder")');
    assert.doesNotMatch(await browser.evaluate(region + '.innerText'), /Harbor inventory/);
  } finally { await browser.close(); }
});


test('SCR-05 automatic import recovery keeps the check result until Cancel', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  t.after(() => browser.close());
  await loadShell(browser, t);
  const user = person(browser), [folder] = indexes;
  const state = { ...initialState(), project, reviewProjects: [{ id: project, name: 'Coastal Atlas', binding: 'c2'.repeat(32),
    namespace: '5a'.repeat(16), revision: 8, members: [{ id: folder.id, name: folder.name,
      roots: [{ id: folder.rootId, path: folder.root, missing: false }] }] }] };
  await emitter(browser)({ ...state, recordImportRecovery: folder.id });
  await user.press(navLink('Records'));
  await user.press(WORK_BUTTON('Check saved records'));
  const posted = 'posts.find(post => post.type === "records.import.check")';
  await user.see(posted);
  const { ticket, index } = await browser.evaluate(posted);
  assert.equal(index, folder.id);
  await emitter(browser)(state);
  const key = { id: 'ac'.repeat(16), origin_scope: 'source-index', kind: 'saved_query' };
  const bundle = JSON.stringify({ manifest: { classes: ['saved_query'] }, items: [
    { ...key, payload: { body: { class: 'saved_query', recipe: { title: 'Recovered harbor inventory' } } } },
  ] });
  await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
    type: 'records.result', ticket, result: { bundle, plan: { items: [{ key, class: 'saved_query', outcome: 'already_imported' }] } },
  }) + '})); true');
  await user.see(WORK_SAYS('Recovered harbor inventory · Already imported'));
  await user.press(WORK_BUTTON('Cancel'));
  await user.see('!document.querySelector(\'[aria-label="Import records"]\')');
  assert.equal(await browser.evaluate('posts.some(post => post.type === "records.import.apply")'), false);
});

test('editor Records reopens the saved decision and original receipt with two project folders', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const initial = initialState(), binding = '4a'.repeat(32), id = 'ea'.repeat(16);
    const members = indexes.slice(0, 2).map(index => ({ id: index.id, name: index.name, roots: [
      { id: index.rootId, path: index.root, missing: false },
    ] }));
    await emitter(browser)({ ...initial, project, projects: [{ id: project, name: 'Coastal Atlas', indexes: [] }],
      reviewProjects: [{ id: project, name: 'Coastal Atlas', binding, namespace: '5a'.repeat(16), revision: 7, members }] });
    const emit = data => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(data) + '})); true');
    const wait = async (type, suffix = '') => {
      const expression = 'posts.findLast(message => message.type === ' + JSON.stringify(type) + suffix + ')';
      await browser.observed(expression);
      return browser.evaluate(expression);
    };
    const read = (request, body) => emit({ type: 'records.result', ticket: request.ticket,
      result: { request, response: { structuredContent: body } } });
    const selected = 'document.querySelector(\'[aria-label="Selected record"]\')';
    const [first, second] = indexes;
    const citations = [first, second].map((index, offset) => ({ status: 'available', reference: {
      id: (offset ? 'ab' : 'ac').repeat(16), class: 'selected_evidence', locator: {
        index_id: index.id, source_root_id: index.rootId, source_relative_path: offset ? 'operations.md' : 'indexer.md',
        publication: index.publication.token, lines: { first: 4, last: 6 }, content_sha256: null,
      },
    } }));
    await browser.evaluate(navLink('Records') + '.click()');
    const list = await wait('records.read', ' && message.args.view === "project_list"');
    assert.deepEqual(list.indexes, [first.id, second.id]);
    const ref = { class: 'review_note', id };
    await read(list, { schema: 'airk.workbench.read-work-list/2', result: {
      project_id: project, disclosure: 'full_text', next_cursor: 'next-records',
      records: [{ status: 'found', index_id: first.id, ref, record: { title: 'Keep the governing passage', citations } },
        { status: 'omitted', reason: 'outside_scope' }],
    } });
    await browser.observed('document.body.innerText.includes("1 record was withheld")');
    await browser.evaluate(buttonNamed('Load more records') + '.click()');
    const more = await wait('records.read', ' && message.args.cursor === "next-records"');
    await emit({ type: 'records.result', ticket: more.ticket, error: 'The next page could not be read.' });
    await browser.observed('document.body.innerText.includes("The next page could not be read")');
    const row = '[...document.querySelectorAll("table a,table button")].find(node => node.textContent === "Keep the governing passage")';
    await browser.observed(row);
    await browser.evaluate(row + '.click()');
    const detail = await wait('records.read', ' && message.args.view === "detail"');
    assert.deepEqual(detail.indexes, [first.id]);
    await read(detail, { schema: 'airk.workbench.read-work/1', result: {
      status: 'found', ref, view: 'detail', disclosure: 'full_text', references: [], next_cursor: null,
      record: { full_text: { saved_at_ms: 1796925600000, body: { class: 'review_note', text: 'Keep both sources with this decision.' } } },
    } });
    await browser.observed(buttonNamed('Open saved decision'));
    await browser.evaluate(buttonNamed('Open saved decision') + '.click()');
    await browser.observed(selected + '.innerText.includes("Keep both sources with this decision")');
    const text = await browser.evaluate(selected + '.innerText');
    assert.match(text, /indexer\.md:4–6/);
    assert.match(text, /operations\.md:4–6/);
    await browser.evaluate(buttonNamed('Open receipt') + '.click()');
    const reopen = await wait('review.call', ' && message.intent.action === "reopen"');
    assert.equal(reopen.id, id);
    assert.equal(reopen.index, first.id);
    await emit({ type: 'review.result', ticket: reopen.ticket, scope: binding,
      result: { status: 'found', id, author: 'Harbor QA', citations: citations.map(({ reference }) => ({
        status: 'available', id: reference.id, locator: reference.locator,
      })), saved_at_ms: 1796925600000, disposition: 'offer_patch' },
    });
    await browser.observed(selected + '.innerText.includes("Saved decision receipt")');
    await capture('records-selected');
    await browser.evaluate(buttonNamed('Export record…') + '.click()');
    await browser.evaluate(buttonNamed('Review record export') + '.click()');
    const preview = await wait('records.preview');
    await emit({ type: 'records.result', ticket: preview.ticket, result: { title: 'Keep the governing passage', omitted: [2] } });
    await browser.observed(selected + '.innerText.includes("Citation 2 · Outside the selected folders")');
    await capture('records-export-reviewed');
    await browser.evaluate(buttonNamed('Save record') + '.click()');
    const save = await wait('records.save');
    assert.deepEqual(save.record, { index: first.id, id, class: 'review_note' });
    await emit({ type: 'records.result', ticket: save.ticket, result: 'C:/fixture/decision.json' });
    await browser.observed(selected + '.innerText.includes("Export saved to C:/fixture/decision.json.")');
  } finally { await browser.close(); }
});

test('editor review shows each planned and confirmed citation by indexed source rather than record ID', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    await loadShell(browser, t);
    const initial = initialState(), index = indexes[0], binding = '9e'.repeat(32);
    const nativeId = '6a'.repeat(16), publication = index.publication;
    const item = { id: 'included-citation', nativeId, label: 'Survey guide',
      origin: { source_relative_path: 'survey.md', index_id: index.id, source_root_id: index.rootId,
        project_ids: [project], publication },
      lines: { first: 12, last: 13 }, edit: 'original', originalText: 'Record the tide.', text: 'Record the tide.',
      pinned: false, removed: false };
    const fixture = { ...initial, project, tree: { label: 'Coastal Atlas', binding, nodes: [] },
      composer: { ...initial.composer, items: [item] }, reviewProjects: [{
        id: project, name: 'Coastal Atlas', binding, namespace: '5a'.repeat(16), revision: 7,
        members: [{ id: index.id, name: 'Survey guides', roots: [{ id: index.rootId, path: index.root, missing: false }] }],
      }] };
    const emit = data => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(data) + '})); true');
    await emit({ type: 'state', state: fixture });
    await browser.observed(navLink('Records'));
    await browser.evaluate(navLink('Records') + '.click()');
    await browser.observed(buttonNamed('New decision'));
    await browser.evaluate(buttonNamed('New decision') + '.click()');
    const area = 'document.querySelector(\'[aria-label="Review decisions"]\')';
    await browser.observed(area);
    assert.match(await browser.evaluate(area + '.innerText'), /1 selected citation\s+survey\.md · lines 12–13 · Survey guides/);
    await browser.evaluate(`for(const [query,value] of [['form input','Harbor QA'],['form textarea','Retain the tide measurement']]){
      const field=${area}.querySelector(query);field.value=value;field.dispatchEvent(new Event('input',{bubbles:true}));
    }`);
    await browser.evaluate(area + '.querySelector("form").requestSubmit()');
    const first = await browser.evaluate('posts.find(message=>message.type==="review.call")');
    assert.deepEqual(first.intent.items, [nativeId]);
    await emit({ type: 'review.result', scope: binding, ticket: first.ticket, error: 'workbench_disposition_unknown_fixture_code', noSave: true });
    await browser.observed(area + '?.querySelector("[role=status]")?.innerText.includes("AIRK")');
    assert.equal(await browser.evaluate(area + '.innerText.includes("workbench_disposition_unknown_fixture_code")'), false);
    await browser.evaluate(area + '.querySelector("form").requestSubmit()');
    await browser.observed('posts.filter(message=>message.type==="review.call").length === 2');
    const refusedSave = await browser.evaluate('posts.findLast(message=>message.type==="review.call")');
    await emit({ type: 'review.result', scope: binding, ticket: refusedSave.ticket, result: { status: 'recording_off' } });
    await browser.observed(area + '.innerText.includes("Recording is off")');
    await browser.evaluate(buttonNamed('Record settings') + '.click()');
    await browser.observed('posts.some(message => message.type === "management.open" && message.screen === "records")');
    assert.equal(await browser.evaluate(area + '.querySelector("textarea").value'), 'Retain the tide measurement');
    await browser.evaluate(area + '.querySelector("form").requestSubmit()');
    await browser.observed('posts.filter(message=>message.type==="review.call").length === 3');
    const sent = await browser.evaluate('posts.findLast(message=>message.type==="review.call")');
    assert.deepEqual(sent.intent.items, [nativeId]);
    assert.equal(sent.intent.text, 'Retain the tide measurement');
    await emit({ type: 'review.result', scope: binding, ticket: sent.ticket, result: {
      status: 'saved', id: sent.id, evidence_omitted: false, evidence: [{ id: nativeId, class: 'selected_evidence', locator: {
        index_id: index.id, source_root_id: index.rootId, source_relative_path: 'survey.md',
        lines: { first: 12, last: 13 }, publication: publication.token, content_sha256: null,
      } }],
    } });
    const outcome = area + '.querySelector(\'[aria-label="Saved decision outcome"]\')';
    await browser.observed(outcome);
    const visible = await browser.evaluate(outcome + '.innerText');
    assert.match(visible, /Decision saved with 1 citation\.\s+survey\.md · lines 12–13/);
    assert.ok(!visible.includes(nativeId) && !visible.includes(sent.id));
    const other = indexes[1];
    await emit({ type: 'state', state: { ...fixture, step: { id: 'start' },
      reviewProjects: [{ ...fixture.reviewProjects[0], binding: '76'.repeat(32), revision: 8,
        members: [{ id: other.id, name: other.name, roots: [{ id: other.rootId, path: other.root, missing: false }] }] }],
    } });
    await browser.observed('!' + outcome);
    assert.equal(await browser.evaluate(area + '?.innerText.includes("survey.md")'), false);
    assert.equal(await browser.evaluate(area + '.querySelector("textarea").value'), 'Retain the tide measurement');
  } finally { await browser.close(); }
});


const reviewFixture = () => {
  const [folder, otherFolder] = indexes, binding = '14'.repeat(32), initial = initialState();
  const sources = [
    ['governing', 'Retry policy', 'retry-policy.md', folder, 'Retain the old scope until Stop is confirmed.'],
    ['log', 'Recorded test output', 'run.log', otherFolder, 'Command: test retry\nExit: 0'],
    ['candidate', 'Candidate implementation', 'runner.rs', folder, 'if stopped { switch_project(); }'],
    ['manual', 'Witnessed manual', 'manual.docx', folder, 'Approved retry policy.'],
    ['duplicate-governing', 'Retry policy again', 'retry-policy.md', folder, 'Retain the old scope until Stop is confirmed.'],
  ].map(([id, label, path, owner, originalText], at) => ({
    id, label, nativeId: String(at + 1).repeat(32), originalText, text: originalText, edit: 'original',
    lines: { first: 1, last: 2 }, pinned: false, removed: false, origin: {
      index_id: owner.id, source_root_id: owner.rootId, project_ids: [project], source_relative_path: path, publication: owner.publication,
    },
  }));
  return { folder, otherFolder, binding, state: { ...initial, project, composer: { ...initial.composer, items: sources },
    projects: [{ id: project, name: 'Harbor project', indexes: [] }],
    reviewProjects: [{ id: project, name: 'Harbor project', binding, namespace: '13'.repeat(16), revision: 7,
      members: [folder, otherFolder].map(index => ({ id: index.id, name: index.name,
        roots: [{ id: index.rootId, path: index.root, missing: false }] })) }],
  } };
};

async function openReviewForm(browser, t, route) {
  await loadShell(browser, t);
  const fixture = reviewFixture(), user = person(browser);
  await emitter(browser)(fixture.state);
  await user.press(navLink('Records'));
  await user.press(`[...document.querySelectorAll('summary')].find(node => node.checkVisibility() && node.textContent === 'New review')`);
  await user.press(WORK_BUTTON(route));
  await user.see('document.querySelector(".wk-review-work")?.checkVisibility()');
  return { ...fixture, user };
}

const inputMessages = '[...document.querySelectorAll(\'.wk-review-work ul[aria-label="Required inputs"] button\')].filter(node => node.checkVisibility())';
const requiredMessage = text => `(${inputMessages}.find(node => node.textContent.trim() === ${JSON.stringify(text)}))`;
const reviewField = (family, name) => `[...document.querySelectorAll('.wk-review-work [data-${family}-field="${name}"]')].find(node => node.checkVisibility())`;

async function exerciseRequiredInputs(browser, user, family, steps, action, deviations = [], otherMessages = []) {
  for (const [position, { name, message, value, select }] of steps.entries()) {
    const remaining = steps.slice(position).map(step => step.message).filter(Boolean);
    const actual = await browser.evaluate(`[...new Set(${inputMessages}.map(node => node.textContent.trim()))]`);
    for (const missing of remaining) {
      if (!actual.includes(missing) && !deviations.includes('Missing guidance: ' + missing)) deviations.push('Missing guidance: ' + missing);
    }
    for (const unexpected of actual.filter(text => !remaining.includes(text) && !otherMessages.includes(text))) {
      deviations.push('Unexpected guidance before filling ' + name + ': ' + unexpected);
    }
    if (await browser.evaluate(`(${action})?.disabled !== true`)) deviations.push('Action enabled before filling ' + name);
    const field = reviewField(family, name);
    if (message && actual.includes(message)) {
      await user.press(requiredMessage(message));
      if (!await browser.evaluate(`document.activeElement === ${field}`)) deviations.push('Guidance did not focus ' + name);
    }
    if (select) await user.choose(field, value);
    else if (value.length > 50) {
      await user.press(field);
      await browser.call('Input.insertText', { text: value });
      await user.see(`${field}.value === ${JSON.stringify(value)}`);
    } else await user.type(field, value);
  }
  return deviations;
}

async function recoverReviewAfterNavigation(browser, user, route, action, intent = 'save') {
  const emit = data => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(data) + '})); true');
  const saves = 'posts.filter(message => message.intent?.action === ' + JSON.stringify(intent) + ')';
  await user.press(action);
  const save = await user.see(saves + '[0]');
  await emit({ type: 'review.result', ticket: save.ticket, scope: save.scope, error: 'The write reply was lost.' });
  await user.see(WORK_BUTTON('Check Records'));
  await user.press(navLink('Search'));
  await user.press(navLink('Records'));
  await user.press(WORK_BUTTON('Back to Records'));
  const chooser = `[...document.querySelectorAll('summary')].find(node => node.checkVisibility() && node.textContent === 'New review')`;
  if (!await browser.evaluate(chooser + '.parentElement.open')) await user.press(chooser);
  await user.press(WORK_BUTTON(route === 'Check expected output' ? 'Review a change against its evidence' : 'Check expected output'));
  await user.press(WORK_BUTTON('Back to Records'));
  if (!await browser.evaluate(chooser + '.parentElement.open')) await user.press(chooser);
  await user.press(WORK_BUTTON(route));
  await user.press(WORK_BUTTON('Check Records'));
  const check = await user.see('posts.findLast(message => message.intent?.action === ' +
    JSON.stringify(intent === 'accept_case' ? 'reopen_case' : 'reopen') + ')');
  assert.deepEqual([check.project, check.index, check.id], [save.project, save.index, save.id]);
  assert.equal(await browser.evaluate(saves + '.length'), 1);
}

const runFields = [
  { name: 'title', message: 'Enter a review title.', value: 'Retry check' },
  { name: 'source', message: 'Choose the governing source.', value: 'governing', select: true },
  { name: 'log', message: 'Choose the run log.', value: 'log', select: true },
  { name: 'scope', message: 'Describe the build, fixture and review scope.', value: 'Build 7' },
  { name: 'followup', message: 'Enter the open follow-up.', value: 'Check delay' },
  { name: 'author', message: 'Enter who is recording the review.', value: 'Harbor QA' },
];
const candidate = { name: 'candidate', message: 'Choose the candidate file.', value: 'candidate', select: true };
for (const { flow, route, fields, action } of [
  { flow: 'patch', route: 'Review a change against its evidence', fields: [...runFields.slice(0, 3), candidate, ...runFields.slice(3)], action: 'Record change review' },
  { flow: 'hold', route: 'Check a recorded run’s result', fields: runFields, action: 'Record run review' },
  { flow: 'worksheet', route: 'Check expected output',
    fields: [{ name: 'log', message: 'Choose the indexed output log.', value: 'log', select: true }], action: 'Open output log' },
]) {
  test('SCR-05 names and focuses each required input for ' + route, { skip: browserSkip }, async t => {
    const browser = await browserHarness();
    try {
      const { user, otherFolder } = await openReviewForm(browser, t, route);
      const actionButton = WORK_BUTTON(action);
      const deviations = await exerciseRequiredInputs(browser, user, 'run', fields, actionButton);
      await user.see(`${actionButton}?.disabled === false`);
      if (flow === 'worksheet') {
        await user.press(actionButton);
        await user.see(`[...document.querySelectorAll('pre')].some(node => node.checkVisibility() && node.textContent.includes('Exit: 0'))`);
      } else {
        await user.choose(reviewField('run', 'index'), otherFolder.id);
        const log = reviewField('run', 'log'), duplicateLog = 'Choose a different log from the governing source.';
        await user.choose(log, 'duplicate-governing');
        await user.see(`${actionButton}.disabled && ${requiredMessage(duplicateLog)}`);
        await user.press(requiredMessage(duplicateLog));
        assert.equal(await browser.evaluate(`document.activeElement === ${log}`), true);
        await user.choose(log, 'log');
        if (flow === 'patch') {
          const input = reviewField('run', 'candidate'), duplicate = 'Choose a candidate file distinct from the source and log.';
          await user.choose(input, 'log');
          await user.see(`${actionButton}.disabled && ${requiredMessage(duplicate)}`);
          await user.press(requiredMessage(duplicate));
          assert.equal(await browser.evaluate(`document.activeElement === ${input}`), true);
          await user.choose(input, 'candidate');
        }
      }
      await user.see(`${actionButton}?.disabled === false`);
      assert.deepEqual(await browser.evaluate(`${inputMessages}.map(node => node.textContent.trim())`), []);
      assert.equal(await browser.evaluate('posts.some(message => message.type === "review.call")'), false);
      assert.deepEqual(deviations, []);
      if (flow !== 'worksheet') await recoverReviewAfterNavigation(browser, user, route, actionButton);
    } finally { await browser.close(); }
  });
}

const editorialFields = [
  { name: 'subject', message: 'Enter the question or section.', value: 'Retry scope' },
  { name: 'firstText', message: 'Describe the first option or current wording.', value: 'Switch now' },
  { name: 'secondText', message: 'Describe the alternative or proposed wording.', value: 'Wait for Stop' },
  { name: 'owner', message: 'Enter the decision owner or evidence summary.', value: 'Harbor QA' },
  { name: 'rationale', message: 'Describe the rationale or scope of the evidence.', value: 'Keep scope' },
  { name: 'source', message: 'Choose a governing source from this project.', value: 'governing', select: true },
];
const recorder = { name: 'author', message: 'Enter who is recording the review.', value: 'Harbor QA' };
for (const { route, action, wording } of [
  { route: 'Compare two options and record a decision', action: 'Save recommendation' },
  { route: 'Review documentation wording', action: 'Accept wording', wording: true },
]) {
  test('SCR-05 names and focuses each required input for ' + route, { skip: browserSkip }, async t => {
    const browser = await browserHarness();
    try {
      const { user, otherFolder } = await openReviewForm(browser, t, route);
      const preview = WORK_BUTTON('Review draft'), save = WORK_BUTTON(action);
      const deviations = await exerciseRequiredInputs(browser, user, 'review', editorialFields, preview, [],
        wording ? ['Choose the edited source from this project.'] : []);
      if (wording) {
        // Drawing 45 and the control record require a distinct, qualified edited passage alongside the governing one.
        const editedSource = reviewField('review', 'editedSource');
        const guidance = `(${inputMessages}.find(node => /edited source|guide passage being edited/i.test(node.textContent)))`;
        if (await browser.evaluate(`Boolean(${guidance})`)) {
          await user.press(guidance);
          if (!await browser.evaluate(`document.activeElement === ${editedSource}`)) deviations.push('Edited source guidance did not focus its field');
        } else deviations.push('No missing-input guidance for the edited source');
        if (!await browser.evaluate(`${preview}.disabled`)) deviations.push('Review draft enabled without an edited source');
        await user.choose(editedSource, 'duplicate-governing');
        if (!await browser.evaluate(`${preview}.disabled`)) deviations.push('Review draft enabled when the edited and governing sources are the same');
        if (!await browser.evaluate(`Boolean(${guidance})`)) deviations.push('No guidance to choose a distinct edited source');
        await user.choose(editedSource, 'candidate');
      }
      await user.see(`${preview}?.disabled === false`);
      await user.press(preview);
      await user.see(`!!${save}`);
      await exerciseRequiredInputs(browser, user, 'review', [recorder], save, deviations);
      await user.choose(reviewField('review', 'index'), otherFolder.id);
      await user.see(`${save}.disabled === false`);
      assert.deepEqual(await browser.evaluate(`${inputMessages}.map(node => node.textContent.trim())`), []);
      assert.equal(await browser.evaluate('posts.some(message => message.type === "review.call")'), false);
      assert.deepEqual(deviations, []);
      await recoverReviewAfterNavigation(browser, user, route, save);
    } finally { await browser.close(); }
  });
}

test('SCR-05 names and focuses the witnessed run, each expected case input and both acceptance fields', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    const { user, folder, binding } = await openReviewForm(browser, t, 'Review a witnessed test case');
    const session = '34'.repeat(16), run = '56'.repeat(16), caseId = '78'.repeat(32);
    const executable = '12'.repeat(32), fixtureHash = '34'.repeat(32);
    const fixture = { index_id: folder.id, source_root_id: folder.rootId, source_relative_path: 'manual.docx',
      publication: folder.publication.token, content_sha256: fixtureHash, lines: null };
    const build = { artifact_sha256: executable, relative_path: 'render' };
    const trailRow = { row: { id: run, index_id: folder.id, session_id: session, observed_at_ms: 1796925600000,
      status: 'observed', witness: { kind: 'workbench_host', client: 'claude', observation_id: run },
      event: { kind: 'case_witness', project_id: project, format: 'manuscript_docx', fixture, exit_code: 0, assertions: [] } } };
    const trail = { schema: 'airk.workbench.trail-query/1', result: {
      status: 'found', session_id: session, index_id: folder.id, events: [trailRow], gaps: [], next_cursor: null,
    } };
    const emit = data => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(data) + '})); true');
    async function post(type, predicate) {
      const expression = 'posts.findLast(message => message.type === ' + JSON.stringify(type) + ' && ' + predicate + ')';
      await user.see(expression);
      return browser.evaluate(expression);
    }
    const read = async (predicate, data) => {
      const request = await post('records.read', predicate);
      await emit({ type: 'records.result', ticket: request.ticket,
        result: { request, response: { structuredContent: data } } });
    };
    const reply = (request, result) => emit({ type: 'review.result', ticket: request.ticket, scope: binding, result });
    // The first selectable run is discovered through the native session roster.
    await user.press(WORK_BUTTON('Find recorded sessions'));
    await read('message.tool === "workbench_trail_sessions"', {
      schema: 'airk.workbench.trail-sessions/1', index_id: folder.id, sessions: [session], next_after: null, scan_limited: false,
    });
    await read('message.tool === "trail_query" && message.args.limit === 1', trail);
    await user.press(WORK_BUTTON('Session 1'));
    const runMessage = 'Choose a witnessed run with an available receipt.';
    await user.press(requiredMessage(runMessage));
    assert.equal(await browser.evaluate(`document.activeElement === ${reviewField('case', 'run')}`), true, 'run guidance focuses the witness finder');
    await user.key('Enter');
    await read('message.tool === "trail_query" && message.args.kinds?.[0] === "case_witness"', trail);
    await user.press(requiredMessage(runMessage));
    assert.equal(await browser.evaluate(`document.activeElement === ${reviewField('case', 'run')}`), true, 'once loaded, run guidance focuses the witness row');
    await user.key('Enter');
    const chosen = await post('review.call', 'message.intent.action === "read_case_run"');
    assert.equal(chosen.intent.run, run);
    await reply(chosen, { status: 'case_run_detail', run_id: run, availability: { status: 'qualified' },
      receipt: { case_id: caseId, project_id: project, format: 'manuscript_docx', build, fixture,
        output: { locator: 'run-output.docx', content_sha256: 'cd'.repeat(32) }, exit_code: 0, assertions: [] } });
    await user.see(`${reviewField('case', 'build')}?.value === '' && ${reviewField('case', 'fixture')}?.value === ''`);
    const qualify = WORK_BUTTON('Check this case'), accept = WORK_BUTTON('Accept this case');
    const deviations = await exerciseRequiredInputs(browser, user, 'case', [
      { name: 'source', message: 'Choose the indexed fixture.', value: 'manual', select: true },
      { name: 'build', message: 'Enter the full expected executable SHA-256.', value: executable },
      { name: 'fixture', message: 'Enter the full expected fixture SHA-256.', value: fixtureHash },
      { name: 'present', message: 'Enter the text the output must contain on one line.', value: 'Harbor' },
      { name: 'absent', message: 'Enter the text the output must not contain on one line.', value: 'Unsafe' },
    ], qualify, [], ['Enter who is recording the decision.', 'Enter a coverage note.']);
    const absent = reviewField('case', 'absent');
    await user.type(absent, 'Harbor');
    await user.see(`${qualify}.disabled && ${requiredMessage('Enter different text for the present and absent checks.')}`);
    await user.press(requiredMessage('Enter different text for the present and absent checks.'));
    assert.equal(await browser.evaluate(`document.activeElement === ${absent}`), true);
    await user.type(absent, 'Unsafe');
    await user.see(`${qualify}.disabled === false && ${accept}.disabled === true`);
    await user.press(requiredMessage('Check this case.'));
    assert.equal(await browser.evaluate(`document.activeElement === ${qualify}`), true);
    await user.key('Enter');
    const check = await post('review.call', 'message.intent.action === "qualify_case"');
    assert.deepEqual([check.intent.inputs.source, check.intent.inputs.build, check.intent.inputs.fixture],
      ['4'.repeat(32), executable, fixtureHash]);
    await reply(check, { status: 'case_qualified', case_id: caseId, run_id: run });
    await user.see(WORK_SAYS('Both observations recorded'));
    await exerciseRequiredInputs(browser, user, 'case', [
      { ...recorder, message: 'Enter who is recording the decision.' },
      { name: 'note', message: 'Enter a coverage note.', value: 'One fixture' },
    ], accept, deviations);
    await user.see(`${accept}.disabled === false`);
    assert.deepEqual(await browser.evaluate(`${inputMessages}.map(node => node.textContent.trim())`), []);
    await user.press(WORK_BUTTON('Find saved decisions'), { patience: 3000 });
    await user.see('document.querySelector("section[aria-label=Records] select")?.value === "decision"');
    const chooser = `[...document.querySelectorAll('summary')].find(node => node.checkVisibility() && node.textContent === 'New review')`;
    if (!await browser.evaluate(chooser + '.parentElement.open')) await user.press(chooser);
    await user.press(WORK_BUTTON('Review a witnessed test case'));
    await user.see(`${accept}.disabled === false`);
    assert.equal(await browser.evaluate('posts.some(message => message.intent?.action === "accept_case")'), false);
    assert.deepEqual(deviations, []);
    await recoverReviewAfterNavigation(browser, user, 'Review a witnessed test case', accept, 'accept_case');
  } finally { await browser.close(); }
});


const agentReport = `[...document.querySelectorAll('.wk-review-work .wk-review-choice')].find(node => node.checkVisibility()
  && node.querySelector('h3')?.textContent === 'Agent report')?.innerText.replace(/\\s+/g, ' ')`;
const noReport = `(${agentReport})?.includes('No completed agent reply in this scope.')`;
const endedTurn = (over = {}) => {
  const { terminal_kind = 'completed', skill = null, packet = '9a'.repeat(16), ...rest } = over;
  return { submission: { askBeforeEditing: false, client: { id: 'codex', workingDirectory: indexes[0].root },
      preview: { receipt: {}, request: { packet_id: packet, prompt: 'Check the retry test', skill, history: [], attachment_utf8: '' } } },
    turn: { phase: 'terminal', terminal_kind, stop_status: 'not_requested', receipt: { click_id: '5c'.repeat(16), packet_id: packet } },
    transcript: { text: 'The retry test passed on the candidate build.\nCommand: test retry', gap: false }, ...rest };
};

for (const route of ['Review a change against its evidence', 'Check a recorded run’s result']) {
  test('SCR-05 shows the last complete agent reply as its statement in: ' + route, { skip: browserSkip }, async t => {
    const browser = await browserHarness();
    try {
      const { state, user } = await openReviewForm(browser, t, route);
      const other = 'prj_' + '0a'.repeat(16);
      const show = (over, extra = {}) => emitter(browser)({ ...state, ...extra, composer: { ...state.composer, ...over } });
      await user.see(noReport);
      await show(endedTurn());
      await user.see(`(${agentReport})?.includes('The retry test passed on the candidate build.')`);
      const said = await browser.evaluate(agentReport);
      assert.equal(said, 'Agent report Agent statement The retry test passed on the candidate build.');
      // The agent's words say nothing about a log that they do not name.
      await user.choose(reviewField('run', 'log'), 'log');
      await user.see(`[...document.querySelectorAll('.wk-review-work .wk-wording .wk-badge')].some(node => node.checkVisibility() && node.textContent === 'Indexed source')`);
      for (const over of [{ transcript: { text: 'The retry test passed.', gap: true } }, { terminal_kind: 'cancelled' }, { terminal_kind: 'failed' },
        { earlierScope: true }, { skill: { name: 'Help chat', text: 'Use Help.' } },
        { turn: undefined, transcript: undefined, sending: true }]) {
        await show(endedTurn(over));
        await user.see(noReport);
        await show(endedTurn());
        await user.see('!' + noReport);
      }
      // Another project of the same window. Its own page and, on the way back, the first one show nothing of that turn.
      const projects = { projects: [...state.projects, { id: other, name: 'Checkout project', indexes: [] }],
        reviewProjects: [...state.reviewProjects, { ...state.reviewProjects[0], id: other, name: 'Checkout project' }] };
      await show(endedTurn(), { ...projects, project: other });
      await user.see('document.querySelector(\'select[aria-label="Project"]\')?.value === ' + JSON.stringify(other));
      await show(endedTurn(), projects);
      await user.see('document.querySelector(\'select[aria-label="Project"]\')?.value === ' + JSON.stringify(project));
      if (!await browser.evaluate('document.querySelector(".wk-review-work")?.checkVisibility() ?? false')) {
        const chooser = `[...document.querySelectorAll('summary')].find(node => node.checkVisibility() && node.textContent === 'New review')`;
        await user.press(chooser);
        await user.press(WORK_BUTTON(route));
      }
      await user.see(noReport);
      await show(endedTurn({ packet: '9b'.repeat(16) }), projects);
      await user.see('!' + noReport);
    } finally { await browser.close(); }
  });
}

test('SCR-05 stays quiet while a person is still choosing a saved search or workflow guide', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    await loadShell(browser, t);
    const user = person(browser);
    await emitter(browser)(reviewFixture().state);
    await user.press(navLink('Records'));
    // Run only the page's long reply limit of this request, at once.
    await browser.evaluate(`const timer = window.setTimeout; window.limits = []; window.setTimeout =
      (callback, delay, ...args) => delay >= 20000 ? limits.push(callback) : timer(callback, delay, ...args); true`);
    await user.press(WORK_BUTTON('Saved searches and workflow guides…'));
    const request = await user.see('posts.find(message => message.type === "records.recipes")');
    await browser.evaluate('limits.splice(0).forEach(limit => limit()); true');
    assert.equal(await browser.evaluate(WORK_SAYS('AIRK did not reply. Try again.')), false);
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
      type: 'records.result', ticket: request.ticket, error: 'The recipe window scope has changed.',
    }) + '})); true');
    await user.see(WORK_SAYS('The recipe window scope has changed.'));
  } finally { await browser.close(); }
});

test('SCR-05 keeps a lost decision reply recoverable across closing, another review and Search', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    await loadShell(browser, t);
    const fixture = reviewFixture(), user = person(browser);
    await emitter(browser)(fixture.state);
    await user.press(navLink('Records'));
    await user.press(WORK_BUTTON('New decision'));
    const field = name => `document.querySelector('[data-decision-field="${name}"]')`;
    await user.type(field('author'), 'Harbor QA');
    await user.type(field('note'), 'Keep the original record ID');
    const writes = 'posts.filter(message => message.intent?.action === "save")';
    const save = 'document.querySelector("section[aria-label=\\"Review decisions\\"] form > button.wk-primary")';
    await user.press(save);
    const original = await user.see(writes + '[0]');
    await user.press(WORK_BUTTON('Close decision form'));
    await user.press(navLink('Search'));
    // The service did not answer within the extension's own limit, which starts after the person confirmed the save.
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
      type: 'review.result', scope: original.scope, ticket: original.ticket, error: 'session_deadline_exceeded',
    }) + '})); true');
    await user.press(navLink('Records'));
    await user.press(`[...document.querySelectorAll('summary')].find(node => node.checkVisibility() && node.textContent === 'New review')`);
    await user.press(WORK_BUTTON('Review a change against its evidence'));
    await user.press(WORK_BUTTON('Back to Records'));
    await user.press(WORK_BUTTON('New decision'));
    await user.see(`${field('note')}?.value === 'Keep the original record ID' && ${WORK_BUTTON('Check Records')}`, { patience: 3000 });
    await user.press(WORK_BUTTON('Check Records'));
    const check = await user.see('posts.find(message => message.intent?.action === "reopen")');
    assert.deepEqual([check.project, check.index, check.id], [original.project, original.index, original.id]);
    assert.equal(await browser.evaluate(writes + '.length'), 1);
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
      type: 'review.result', scope: fixture.binding, ticket: check.ticket, result: { status: 'missing' },
    }) + '})); true');
    await user.see(WORK_SAYS('not found'));
    await user.press(save);
    await user.see(writes + '.length === 2');
    assert.equal(await browser.evaluate(writes + '[1].id'), original.id);
  } finally { await browser.close(); }
});


for (const change of ['unrelated folder', 'stopped service', 'late reply', 'absent folder and return', 'a save into another folder', 'an unconfirmed save into another folder']) {
  test('SCR-05 editor decision recovery keeps its address through ' + change, { skip: browserSkip }, async t => {
    const browser = await browserHarness();
    t.after(() => browser.close());
    await loadShell(browser, t);
    const user = person(browser), fixture = reviewFixture(), [other, original] = fixture.state.reviewProjects[0].members;
    const send = (members, revision, extra = {}) => emitter(browser)({ ...fixture.state, recordScopeGeneration: revision,
      reviewProjects: [{ ...fixture.state.reviewProjects[0], members, revision, binding: String(revision).repeat(64) }], ...extra });
    const reply = (request, result) => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
      type: 'review.result', scope: request.scope, ticket: request.ticket, ...result,
    }) + '})); true');
    const index = 'document.querySelector("[data-decision-field=index]")';
    const writes = 'posts.filter(message => message.intent?.action === "save")';
    const primary = 'document.querySelector(\'[aria-label="Review decisions"] form > button.wk-primary\')';
    const check = WORK_BUTTON('Check Records');
    await send([other, original], 1);
    await user.press(navLink('Records'));
    await user.press(WORK_BUTTON('New decision'));
    await user.choose(index, original.id);
    await user.type('document.querySelector("[data-decision-field=author]")', 'Harbor QA');
    await user.type('document.querySelector("[data-decision-field=note]")', 'One scope change');
    await user.press(primary);
    const first = await user.see(writes + '[0]');
    assert.equal(first.index, original.id);
    if (change !== 'late reply') {
      await reply(first, { error: 'The owner reply was lost.' });
      await user.see(check);
    }
    if (change === 'stopped service') {
      await send([], 2, { reviewProjects: [], step: { id: 'start' } });
      await user.see(WORK_BUTTON('Start service'));
      await user.see(check + '?.matches(":disabled")');
    }
    const another = change.endsWith('save into another folder');
    if (change === 'absent folder and return' || another) {
      await send([other], 3);
      await user.see(WORK_SAYS('The folder where the save went is not in this project now.'));
      assert.equal(await browser.evaluate(check + '?.disabled'), true);
      assert.equal(await browser.evaluate(writes + '.length'), 1);
      if (another) {
        await user.choose(index, other.id);
        await user.press(primary);
        const second = await user.see(writes + '[1]');
        assert.equal(second.index, other.id);
        assert.notEqual(second.id, first.id);
        const confirmed = change === 'a save into another folder', dirty = () => browser.evaluate('posts.findLast(message => message.type === "review.work-state").dirty');
        if (confirmed) {
          await reply(second, { result: { status: 'saved', id: second.id, evidence: [], evidence_omitted: false } });
          await user.see(WORK_SAYS('Decision saved.'));
        } else {
          await reply(second, { error: 'The second reply was lost.' });
          await user.see(check + '?.disabled === false');
        }
        assert.equal(await dirty(), true, 'a change of project still warns about the first save');
        // Both folders are there again. Each choice checks its own save, under the ID that it was sent with.
        await send([other, original], 4);
        const read = async save => {
          const reads = 'posts.filter(message => message.intent?.action === "reopen")', count = await browser.evaluate(reads + '.length');
          await user.choose(index, save.index);
          await user.see(`${check}?.disabled === false && ${primary} === ${check}`);
          await user.press(check);
          const read = await user.see(`${reads}[${count}]`);
          assert.deepEqual([read.project, read.index, read.id], [save.project, save.index, save.id]);
          assert.equal(await browser.evaluate(writes + '.length'), 2, 'nothing is saved again before its check');
          return read;
        };
        await reply(await read(first), { result: { status: 'missing' } });
        await user.see(WORK_SAYS('The decision was not found in Records.'));
        if (!confirmed) {
          assert.equal(await dirty(), true);
          await reply(await read(second), { result: { status: 'found', id: second.id, author: 'Harbor QA', disposition: 'request_owner_approval',
            saved_at_ms: 1796820000000, retention: { mode: 'until_removed' }, citations: [] } });
          await user.see(WORK_SAYS('The decision is saved in Records.'));
          await user.choose(index, original.id);
        }
        await user.see(primary + '?.textContent === "Save recommendation" && !' + primary + '.disabled');
        await user.press(primary);
        const again = await user.see(writes + '[2]');
        assert.equal(again.index, first.index, 'once Records has answered, the folder can be saved to again');
        return;
      }
    }
    await send([original], 4);
    if (change === 'late reply') {
      await user.see(check + '?.disabled');
      await reply(first, { result: { status: 'saved', id: first.id, evidence: [{ id: '24'.repeat(16),
        locator: { source_relative_path: 'retired-receipt.txt' } }], evidence_omitted: false } });
      await user.see(primary + '?.textContent === "Save recommendation" && !' + primary + '.disabled');
      assert.equal(await browser.evaluate('document.querySelector(\'[aria-label="Saved decision outcome"]\')'), null);
      assert.equal(await browser.evaluate(writes + '.length'), 1);
      return;
    }
    await user.press(check);
    const read = await user.see('posts.find(message => message.intent?.action === "reopen")');
    assert.deepEqual([read.project, read.index, read.id], [first.project, first.index, first.id]);
    assert.equal(await browser.evaluate(writes + '.length'), 1);
    await reply(read, { result: { status: 'missing' } });
    await user.see(WORK_SAYS('The decision was not found in Records.'));
    await user.see(primary + '?.textContent === "Save recommendation"');
  });
}

test('SCR-05 keeps the confirmed project label until the host settles a picker switch', { skip: browserSkip }, async t => {
  const browser = await browserHarness();
  try {
    await loadShell(browser, t);
    const { state } = reviewFixture(), user = person(browser), target = 'prj_' + '91'.repeat(16);
    const projects = [...state.projects, { id: target, name: 'Other project', indexes: [] }];
    await emitter(browser)({ ...state, projects });
    const picker = 'document.querySelector("select[aria-label=Project]")';
    await user.pick(picker, target);
    await user.see('posts.some(message => message.type === "project" && message.id === ' + JSON.stringify(target) + ')');
    assert.equal(await browser.evaluate(picker + '.value'), project);
    await emitter(browser)({ ...state, projects, project: target });
    await user.see(picker + '.value === ' + JSON.stringify(target));
  } finally { await browser.close(); }
});

test('editor keeps first-use and covering-test locations from both selected indexes', () => {
  const {projectSearch} = require('../../out/workbench/model.js');
  const source = packet('find_code', indexes.slice(0,2));
  const before = structuredClone(source);
  const view = projectSearch(source, indexes.slice(0,2), []);
  assert.deepEqual(view.results.map(row=>[row.indexName,row.relative,row.role]), [
    ['Exporter','src/csv.rs',source.members[0].result.structuredContent.results[0].role],
    ['Exporter','src/csv.rs','First use'], ['Exporter','checks/test_csv_export.py','Covering test'],
    ['Importer','tests/payout.rs',source.members[1].result.structuredContent.results[0].role],
  ]);
  assert.deepEqual(view.results.map(row=>row.origin.project_ids), [[project],[project],[project],[project]]);
  assert.equal(view.results[1].startLine,88);
  assert.equal(view.results[2].origin.publication.token,indexes[0].publication.token);
  assert.deepEqual(source,before);
  const crossed = structuredClone(source);
  crossed.agent_evidence.members[0].locations[1].result_pointer = '/members/1/result/structuredContent/results/0/first_uses/0';
  const partial = projectSearch(crossed,indexes.slice(0,2),[]);
  assert.equal(partial.partial,true);
  assert.equal(partial.coverage[0].coverage,'partial');
  assert.ok(partial.coverage[0].reasons.includes('unverified citation'));
  assert.equal(partial.coverage[1].coverage,'complete');
  assert.equal(partial.results.length,3);
});
