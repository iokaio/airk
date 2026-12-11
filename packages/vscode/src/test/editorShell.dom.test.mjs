// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { indexes, packet, project } from '../../../ui/test/fixtures/workbenchSearch.mjs';
import { createRequire } from 'node:module';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { captureFixturePage } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { exerciseClaimSelections } from '../../../../scripts/ui-review/workbench-claims-journey.mjs';
import { browserAvailable, browserHarness } from '../../../ui/test/browserHarness.mjs';

const require = createRequire(import.meta.url);
const { workbenchHtml } = require('../../out/workbench/webview.js');
const { managementHtml } = require('../../out/management/webview.js');
const { initialState } = require('../../out/workbench/model.js');
const { WindowProjectTree } = require('../../out/workbench/evidencePanel.js');
const { searchMemberSummary } = require('../../out/workbench/searchProjection.js');

test('management Jobs and Service render a retained exit even without a PID',
  { skip: browserAvailable ? false : 'Chromium is required for editor DOM qualification.' }, async () => {
    const browser = await browserHarness();
    try {
      const tag = '<script nonce="fixture">';
      const html = managementHtml('fixture').replace(tag, tag + 'window.acquireVsCodeApi=()=>({postMessage(){}});');
      const { frameTree } = await browser.call('Page.getFrameTree');
      await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
      const previous = { instance: '11'.repeat(16), last_log_unix_ms: 42 };
      const present = (screen, operation, result) => browser.evaluate(
        'window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({
          type: 'state', state: {
            screen, busy: false, ready: { trusted: true, nativeEnabled: true, service: 'ready' },
            workspaceChoices: [], workspaceFolders: [],
            observations: [{ id: 'fixture', operation, ok: true, output: { ok: true, result },
              signals: { readiness: [], coverage: [], continuation: [] } }],
          },
        }) + '})); true');
      const shown = 'document.querySelector("#controls [role=status]")?.textContent';
      const notice = 'Previous instance ended without a record. Instance ' + previous.instance + ', PID unavailable.';
      await present('jobs', 'logs.recent', { page: { records: [{ kind: 'previous_instance_ended_without_record', previous_exit: previous }] } });
      await browser.observed(shown + '?.startsWith(' + JSON.stringify(notice) + ')');
      await present('jobs', 'logs.project_recent', { page: { project: 'ab'.repeat(32), records: [] } });
      await browser.observed('!document.querySelector("#controls [role=status]")');
      await present('service', 'service.health', { observation: { previous_exit: previous } });
      await browser.observed(shown + '?.startsWith(' + JSON.stringify(notice) + ')');
    } finally {
      await browser.close();
    }
  });

test('Management queues an ordinary index job from a registered project card',
  { skip: !browserAvailable }, async () => {
    const browser = await browserHarness();
    try {
      const tag = '<script nonce="fixture">';
      const html = managementHtml('fixture').replace(tag,
        tag + 'window.posts=[];window.acquireVsCodeApi=()=>({postMessage(message){window.posts.push(message);}});');
      const { frameTree } = await browser.call('Page.getFrameTree');
      await browser.call('Page.setDocumentContent', { frameId: frameTree.frame.id, html });
      const binding = 'ab'.repeat(32);
      const state = { screen: 'indexes', busy: false, ready: { trusted: true, nativeEnabled: true, service: 'ready' },
        workspaceChoices: [], workspaceFolders: [],
        observations: [{ id: 'fixture', operation: 'indexes.list', ok: true,
          output: { result: { page: { projects: [{ registration: { binding, collection: 'local', root: '/fixture' } }] } } },
          signals: { readiness: [], coverage: [], continuation: [] } }],
      };
      await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify({type: 'state', state}) + '})); true');
      const control = "[...document.querySelectorAll('#controls button')].find(button => button.textContent === 'Queue reindex')";
      await browser.observed(control);
      assert.deepEqual(await browser.evaluate("posts.filter(post => post.operation === 'jobs.enqueue')"), []);
      await browser.evaluate(control + '.click(); true');
      assert.deepEqual(await browser.evaluate("posts.filter(post => post.operation === 'jobs.enqueue')"),
        [{ type: 'native', operation: 'jobs.enqueue', body: { enqueue: { project: binding, kind: 'index' } } }]);
    } finally { await browser.close(); }
  });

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

test('the VS Code breadcrumb and active project show the admitted display name once it arrives',
  { skip: !browserAvailable }, async () => {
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
      const present = () => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
        JSON.stringify({type:'state',state:{...initial,tree:tree.forDisplay(initial)}}) + '})); true');
      const breadcrumb = 'document.querySelector(".wk-breadcrumb strong")?.textContent';
      await present();
      await browser.observed(breadcrumb + '===' + JSON.stringify('Unavailable project (refresh)'));
      await tree.prepareOverview();
      await present();
      await browser.observed(breadcrumb + '==="Payout demo"');
      assert.equal(await browser.evaluate('document.querySelector(".wk-project-tree > strong").textContent'), 'Payout demo');
      assert.equal(tree.reviewProjects()[0].id, project);
      assert.equal(tree.reviewProjects()[0].name, 'Payout demo');
    } finally { await browser.close(); }
  });

test('editor connection keeps the title and navigation before the host sends state', { skip: !browserAvailable }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const nav = 'document.querySelector(\'nav[aria-label="Project navigation"]\')';
    await browser.observed(nav + '?.querySelector(\'[aria-current="page"]\')?.textContent === "Search"');
    assert.match(await browser.evaluate('document.querySelector(".wk-title-bar").innerText'), /AIRK Workbench/);
    assert.match(await browser.evaluate('document.querySelector(".wk-main [role=status]").innerText'), /Connecting to the Workbench/);
    assert.deepEqual(await browser.evaluate('[...' + nav + '.querySelectorAll("button")].map(button=>button.textContent)'), ["Search", "Workspaces", "Help"]);
    assert.ok(await browser.evaluate('[...' + nav + '.querySelectorAll("section")].every(group=>group.querySelector("button"))'));
    await browser.evaluate(nav + '.querySelector(\'[aria-current="page"]\').click()');
    assert.equal(await browser.evaluate('posts.filter(message => message.type === "ready").length'), 2);
    await capture('connecting');
    const state = { ...initialState(), navigation: { destination: 'Evidence desk', sequence: 1 } };
    const update = () => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state }) + '})); true');
    await update();
    await browser.observed(nav + '?.querySelector(\'[aria-current="page"]\')?.textContent === "Evidence desk"');
    await browser.evaluate('[...' + nav + '.querySelectorAll("button")].find(button => button.textContent === "Search").click()');
    await update();
    await browser.observed(nav + '?.querySelector(\'[aria-current="page"]\')?.textContent === "Search"');
  } finally { await browser.close(); }
});

test('Evidence can read a scoped project folder before any search', { skip: !browserAvailable }, async () => {
  const browser = await browserHarness();
  try {
    await loadShell(browser);
    const folder = indexes[0];
    const state = { ...initialState(), tree: { binding: 'project-fixture', label: 'Harbor', nodes: [] },
      reviewProjects: [{ id: project, name: 'Harbor', members: [{ id: folder.id, name: 'Harbor sources',
        roots: [{ id: 'src_' + '34'.repeat(16), path: 'C:/private/harbor' }] }] }],
      navigation: { destination: 'Evidence desk', sequence: 1 } };
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state }) + '})); true');
    const area = 'document.querySelector(\'[aria-label="Project evidence"]\')';
    const picker = area + '?.querySelector(\'select[aria-label="Evidence folder"]\')';
    const search = area + '?.querySelector("form input")';
    await browser.observed(search + ' && !(' + search + ').disabled');
    assert.deepEqual(await browser.evaluate('[...(' + picker + ').options].map(option => option.textContent)'),
      ['All selected folders', 'Harbor sources']);
    await browser.evaluate('(() => { const picker = ' + picker + '; picker.selectedIndex = 1;'
      + 'picker.dispatchEvent(new Event("change",{bubbles:true})); })()');
    await browser.evaluate('(() => { const input = ' + search + '; input.value = "wb_probe";'
      + 'input.dispatchEvent(new Event("input",{bubbles:true})); })()');
    await browser.evaluate('(' + search + ').form.requestSubmit()');
    await browser.observed('posts.some(message => message.type === "evidence.read")');
    const posted = await browser.evaluate('posts.find(message => message.type === "evidence.read")');
    assert.equal(posted?.tool, 'airk_search');
    assert.deepEqual(posted?.arguments?.index_ids, [folder.id]);
    assert.equal(posted?.arguments?.query, 'wb_probe');
  } finally { await browser.close(); }
});

test('the editor permission controls dispatch the native save and clear requests', { skip: !browserAvailable }, async () => {
  const browser = await browserHarness();
  try {
    await loadShell(browser);
    const base = initialState();
    const client = { id: 'claude', workingDirectory: 'C:/private/harbor', destination: 'Local test client',
      billingMode: 'unknown', capabilitiesVerified: true, editModes: ['ask_before_editing'] };
    const policy = { agent: 'claude', saved_level: null, settings_revision: 'one', full_access_acknowledged: false };
    const permission = { policy, effective: 'ask_before_editing', requested: { level: 'ask_before_editing', source: 'draft' } };
    const present = saved => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state: { ...base, navigation: { destination: 'Conversation', sequence: 1 },
        composer: { ...base.composer, selectedClient: client.id, clients: [client], permission:
          { ...permission, policy: { ...policy, saved_level: saved ? 'ask_before_editing' : null } } },
      } }) + '})); true');
    await present(false);
    const save = 'document.querySelector(\'[data-action="composer.saveLevel"]\')';
    const clear = 'document.querySelector("#clearLevel")';
    await browser.observed(save + ' && !document.querySelector("#permissionSettings").hidden');
    await browser.evaluate(save + '.click()');
    assert.deepEqual(await browser.evaluate('posts.find(message => message.type === "composer.saveLevel")'), { type: 'composer.saveLevel' });
    await present(true);
    await browser.observed(clear + '?.hidden === false');
    await browser.evaluate(clear + '.click()');
    assert.deepEqual(await browser.evaluate('posts.find(message => message.type === "composer.clearLevel")'), { type: 'composer.clearLevel' });
  } finally { await browser.close(); }
});

test('an uncertain failed turn offers Stop only while teardown remains unconfirmed', { skip: !browserAvailable }, async () => {
  const browser = await browserHarness();
  try {
    await loadShell(browser);
    const decisions = await browser.evaluate(`["not_started", "stopped", "unconfirmed"].map(stop_status =>
      EditorWorkbench.canStopComposerTurn({ turn: { phase: "uncertain", stop_status,
        agent_failure: { reason: "agent_error" } } }))`);
    assert.deepEqual(decisions, [false, false, true]);
  } finally { await browser.close(); }
});

test('the shared Workbench shell keeps navigation and search legible at 600 px', { skip: !browserAvailable }, async () => {
  const browser = await browserHarness();
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 600, height: 800, deviceScaleFactor: 1, mobile: false });
    await loadShell(browser);
    const state = { ...initialState(), tree: { binding: 'layout-fixture', label: 'Coastal Atlas', nodes: [] } };
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state }) + '})); true');
    const navigation = 'document.querySelector(".wk-rail nav")';
    await browser.observed(navigation + '?.querySelector(\'[aria-label="Workflow guide"]\')');
    const links = await browser.evaluate(`[...${navigation}.querySelectorAll('button')].map(button => ({
      name: button.getAttribute('aria-label'), label: button.textContent.trim(),
      iconHidden: button.querySelector('svg').getAttribute('aria-hidden'),
      icon: [...button.querySelectorAll('svg path')].find(path => getComputedStyle(path).display !== 'none').getAttribute('d'),
      labelHidden: getComputedStyle(button.querySelector('.wk-nav-label')).display === 'none',
    }))`);
    assert.ok(links.length > 10 && links.every(link => link.name && link.name === link.label && link.iconHidden === 'true' && link.labelHidden));
    assert.equal(new Set(links.map(link => link.name)).size, links.length);
    assert.equal(new Set(links.map(link => link.icon)).size, links.length);
    assert.equal(await browser.evaluate(navigation + '.querySelector(\'[aria-current="page"]\').getAttribute("aria-label")'), 'Search');

    const workflow = navigation + '.querySelector(\'[aria-label="Workflow guide"]\')';
    await browser.evaluate(workflow + '.focus()');
    const focus = await browser.evaluate(`(() => {
      const button = ${workflow};
      return { focused: button.matches(':focus-visible'), outline: getComputedStyle(button).outlineStyle,
        label: button.querySelector('.wk-nav-label').innerText };
    })()`);
    assert.deepEqual(focus, { focused: true, outline: 'solid', label: 'Workflow guide' });
    await browser.observed(`(() => {
      const label = ${workflow}.querySelector('.wk-nav-label');
      const bounds = label.getBoundingClientRect(), rail = label.closest('.wk-rail').getBoundingClientRect();
      return bounds.width > 0 && bounds.left >= rail.left && bounds.right <= rail.right;
    })()`);

    const layout = await browser.evaluate(`(() => {
      const search = document.querySelector('.wk-global-search input');
      const selector = document.querySelector('.wk-switch button');
      const agent = document.querySelector('.wk-client-picker select');
      const name = document.querySelector('.wk-breadcrumb strong');
      const header = search.closest('.wk-header');
      const styles = getComputedStyle(search);
      const context = document.createElement('canvas').getContext('2d');
      const available = search.clientWidth - parseFloat(styles.paddingLeft) - parseFloat(styles.paddingRight);
      context.font = styles.font;
      const promptFits = context.measureText(search.placeholder).width <= available;
      const agentStyle = getComputedStyle(agent);
      context.font = agentStyle.font;
      const agentLabel = agent.selectedOptions[0].textContent;
      const agentWidth = agent.clientWidth - parseFloat(agentStyle.paddingLeft) - parseFloat(agentStyle.paddingRight);
      const agentLabelFits = context.measureText(agentLabel).width + 16 <= agentWidth;
      const headerBounds = header.getBoundingClientRect();
      const fits = element => {
        const range = document.createRange();
        range.selectNodeContents(element);
        return [...range.getClientRects()].every(rect => rect.left >= headerBounds.left && rect.right <= headerBounds.right + 1);
      };
      return { prompt: search.placeholder, promptFits, agentLabel, agentLabelFits,
        selector: selector.innerText, project: name.innerText, labelsFit: fits(selector) && fits(name),
        fitsViewport: document.documentElement.scrollWidth <= innerWidth };
    })()`);
    assert.deepEqual(layout, { prompt: 'Search the project', promptFits: true, agentLabel: 'Choose an agent', agentLabelFits: true,
      selector: 'Switch project', project: 'Coastal Atlas', labelsFit: true, fitsViewport: true });
  } finally {
    await browser.close();
  }
});

test('the shipped editor shell visibly discloses the frozen turn, blocked previews and project cutoffs',
  { skip: browserAvailable ? false : 'Chromium is required for editor DOM qualification.' }, async t => {
    const browser = await browserHarness();
    try {
      await browser.call('Emulation.setDeviceMetricsOverride',{width:1680,height:1030,deviceScaleFactor:1,mobile:false});
      const capture = await loadShell(browser, t);
      const initial = initialState();
      const state = {...initial,roots:[{ id: indexes[0].id, name: 'Survey guides', root: 'C:/Fixture/Survey guides' }],tree:{binding:'fixture',label:'Coastal Atlas',nodes:[{id:'p',kind:'project',label:'Project',
        children:[{id:'i',kind:'index',label:'Manuscript',path:'fixture/root',status:'1 root',watchLabel:'Watch paused',coverage:'Search coverage · complete',readiness:'Readiness unavailable',children:[{id:'r',kind:'root',label:'source3',path:'fixture/root'}]}],status:'Some items aren\u2019t shown',partial:true}]}};
      const present = async composer => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'+
        JSON.stringify({type:'state',state:{...state,composer}})+'})); true');
      const pending={id:'payments',kind:'index',label:'Payments spec',path:'/payments',search:{state:'unavailable',reasons:['unpublished','read_failed']}};
      const pendingTree={...state.tree,nodes:[{id:'p',kind:'project',label:'Project',children:[pending]}]};
      await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'+JSON.stringify({type:'state',state:{...initial,tree:pendingTree}})+'})); true');
      const row='document.querySelector(".wk-project-tree > .wk-named-root > summary")';
      await browser.observed(row+'?.querySelector(".wk-badge")?.textContent==="not published"');
      assert.ok(await browser.evaluate('(()=>{const row='+row+',name=row.querySelector("span[title]"),badge=row.querySelector(".wk-badge");return name.scrollWidth<=name.clientWidth+1 && name.getBoundingClientRect().right<=badge.getBoundingClientRect().left+1 && badge.getBoundingClientRect().right<=row.closest(".wk-rail").getBoundingClientRect().right;})()'), 'Payments spec and its full publication badge fit the rail');
      assert.ok(await browser.evaluate('(()=>{const name='+row+'.querySelector("span[title]"),word=new Range();word.setStart(name.firstChild,0);word.setEnd(name.firstChild,8);return word.getClientRects().length===1;})()'), 'Payments wraps at the space before spec');
      assert.ok(await browser.evaluate('(()=>{const text=new Range();text.selectNodeContents('+row+'.querySelector(".wk-badge"));return text.getClientRects().length===1;})()'), 'The publication badge occupies one line');
      await present(initial.composer);
      await browser.observed('document.querySelector(".wk-project-tree > details > summary")?.innerText.includes("Some items aren\\u2019t shown")');
      await browser.evaluate('document.querySelector(".wk-project-tree > details").open=true');
      const index='document.querySelector(".wk-project-tree .wk-named-root")';
      const name=index+'?.querySelector(":scope > summary > span[title]")';
      await browser.observed(name+'?.textContent==="Manuscript" && '+name+'.title.includes("Update monitoring paused")');
      await browser.evaluate(index+'.open=true');
      await browser.observed(index+'.querySelector(":scope > .wk-tree-status")?.textContent.replaceAll("\\u2009"," ")==="1 root · Update monitoring paused · Searched · Index status unknown"');
      const width = await browser.evaluate('(()=>{const row='+index+'.querySelector(":scope > .wk-tree-status");return {needed:row.scrollWidth,available:row.clientWidth};})()');
      assert.ok(width.needed<=width.available+1,'Expanded root status width '+JSON.stringify(width));
      assert.equal(await browser.evaluate(index+'.querySelector(":scope > .wk-named-root > summary > span[title]").textContent'),'Manuscript');
      assert.equal(await browser.evaluate(index+'.querySelectorAll(":scope > .wk-tree-action").length'),3);
      const attachment = JSON.stringify({ schema: 'airk.workbench.attachment/1', items: [{
        origin: { index_id: indexes[0].id, source_root_id: indexes[0].rootId, source_relative_path: 'survey.md', publication: indexes[0].publication },
        lines: { first: 12, last: 12 }, text: 'Record the highest water level after the tide turns.',
      }] });
      const client = { id: 'Harbor Code', version: '1.1', capabilitiesVerified: true, permissionRelay: true, editModes: ['ask_before_editing'],
        workingDirectory: 'C:\\Workspaces\\Coastal Atlas\\Survey guides', destination: 'Harbor Code', billingMode: 'Local' };
      const excerpt = { id: 'survey-excerpt', nativeId: 'ae'.repeat(16), label: 'Survey guide',
        originalText: 'Record the highest water level after the tide turns.', text: 'Record the highest water level after the tide turns.',
        origin: { index_id: indexes[0].id, source_root_id: indexes[0].rootId, source_relative_path: 'survey.md', publication: indexes[0].publication },
        lines: { first: 12, last: 12 }, edit: 'original', pinned: true, removed: false };
      const composer = { ...initial.composer, prompt: 'Review the survey guide', clients: [client], selectedClient: client.id, askBeforeEditing: true, items: [excerpt] };
      const request = {packet_id:'fixture-packet',packet_sha256:'0'.repeat(64),destination:client.destination,prompt:'Review the survey guide',
        skill:{name:'Survey guide review',text:'Cite the indexed tide measurement instructions.'},
        history:[{role:'user',text:'Check whether the tide reading needs a time stamp.'}],
        attachment_utf8:attachment,attachment_budget_bytes:4096,context_enabled:true};
      const preview = { request, clientId: client.id, draftRevision: composer.revision,
        binding: { working_directory: client.workingDirectory, adapter_id: client.id, adapter_version: client.version, destination: client.destination, effective_edit_mode: 'ask_before_editing' },
        receipt: { included_item_ids: ['kept'], omissions: [{item_id:'source1',reason:'secret_redaction',secret_rule:'private_key_marker'}] } };
      await present({ ...composer, preview });
      const visible = 'document.body.innerText';
      for(const text of ['Harbor Code','Survey guides','Survey guide review','Check whether the tide reading needs a time stamp.','Sensitive content redacted · private key marker']){
        await browser.observed(visible+'.includes('+JSON.stringify(text)+')');
      }
      assert.equal(await browser.evaluate('document.getElementById("send").disabled'), false);
      assert.ok(!(await browser.evaluate(visible)).includes('Choose an agent'));
      assert.match(await browser.evaluate('document.querySelector(".wk-packet-summary").innerText'), /Harbor Code · Billing · Local/);
      assert.ok(!(await browser.evaluate('document.querySelector(".wk-packet-summary").innerText')).includes('Harbor Code · Harbor Code'));
      await capture('outgoing-preview');
      const screenOrigin = { screen_context: { operation: 'covering_tests', read_scope_id: 'ab'.repeat(32) } };
      const exactScreenText = JSON.stringify({ arguments: { path: 'api/settlement.ts' }, result: {
        schema: 'airk.agent.tests/1', target: { path: 'api/settlement.ts' },
        links: [{ path: 'tests/settlement.test.ts', tests: ['checks the settlement date'] }],
        catalog_entry: 'fixture-engineering-token',
      } }, null, 2);
      const screenItem = { ...excerpt, id: 'covering-tests', label: 'Covering tests', origin: screenOrigin, lines: null,
        text: exactScreenText, originalText: exactScreenText };
      const screenAttachment = JSON.stringify({ schema: 'airk.workbench.attachment/1',
        items: [{ origin: screenOrigin, lines: null, text: exactScreenText }] });
      await present({ ...composer, items: [screenItem], preview: { ...preview,
        request: { ...request, attachment_utf8: screenAttachment },
      } });
      await browser.observed('document.querySelector(".wk-packet-text")?.innerText.includes("tests/settlement.test.ts")');
      assert.match(await browser.evaluate('document.querySelector(".wk-packet").innerText'),
        /From this screen · Covering tests[\s\S]*Covering tests for api\/settlement.ts[\s\S]*checks the settlement date/);
      assert.equal(await browser.evaluate('document.querySelector(".wk-packet h3").textContent'), 'Evidence to send');
      assert.match(await browser.evaluate('document.querySelector(".wk-packet").innerText'),
        /Open Technical details to inspect the exact outgoing attachment/);
      assert.ok(!(await browser.evaluate(visible)).includes('fixture-engineering-token'));
      const disclosure = 'document.querySelector(".wk-packet details")';
      assert.equal(await browser.evaluate(disclosure + '.open'), false);
      await capture('outgoing-screen-evidence');
      await browser.evaluate(disclosure + '.open=true');
      const technical = await browser.evaluate(disclosure + '.querySelector("pre").textContent');
      assert.equal(JSON.parse(technical).attachment, screenAttachment, 'The preview retains the exact attachment bytes');
      await present({ ...composer, clients: [{ ...client, editModes: ['automatic'] }], preview });
      await browser.observed(visible + '.includes("Choose an editing level this agent supports")');
      assert.equal(await browser.evaluate('document.getElementById("send").disabled'), true);
      assert.equal(await browser.evaluate('document.querySelector(".wk-rail [aria-current=page]").textContent'), 'Conversation');
      await present({ ...composer, clients: [{ ...client, destination: 'Another agent' }], preview });
      await browser.observed(visible + '.includes("draft, agent or working folder changed")');
      assert.equal(await browser.evaluate('document.getElementById("send").disabled'), true);
      assert.equal(await browser.evaluate('document.querySelector(".wk-rail [aria-current=page]").textContent'), 'Conversation');
      assert.match(await browser.evaluate('document.querySelector(".wk-header h1").innerText'), /Review the evidence going to the agent/);
      await capture('outgoing-changed');
      await present({ ...composer, preview: undefined });
      await browser.observed(visible + '.includes("draft or destination changed")');
      assert.equal(await browser.evaluate('document.querySelector(".wk-rail [aria-current=page]").textContent'), 'Conversation');
      await browser.evaluate('[...document.querySelectorAll(".wk-rail button")].find(button=>button.textContent==="Conversation").click()');
      await present({...composer,preview:{blocked:{reason:'oversized_pins',requiredBytes:4200,budget:4096,pinIds:[excerpt.nativeId]},
        receipt:{omissions:[]}}});
      await browser.observed('[...document.querySelectorAll("[role=alert]")].some(el=>el.getClientRects().length && el.innerText.includes("Pinned items exceed the attachment budget") && el.innerText.includes("4,200") && el.innerText.includes("Survey guide") && el.innerText.includes("Edit selection"))');
      assert.ok(await browser.evaluate('document.getElementById("send").disabled'));
      await capture('outgoing-blocked');
      await present({...composer,previewError:'workbench_search_unavailable'});
      await browser.observed('[...document.querySelectorAll("[role=alert]")].some(el=>el.getClientRects().length && el.innerText.includes("preparing a sendable preview") && el.innerText.includes("Preview again"))');
      assert.ok(!(await browser.evaluate(visible)).includes('workbench_search_unavailable'));
      assert.ok(await browser.evaluate('document.getElementById("send").disabled'));
      await capture('outgoing-error');
      const turn = { phase: 'streaming', stop_status: 'running', terminal_kind: null,
        receipt: { adapter_id: 'claude', click_id: '11'.repeat(16), conversation_id: '22'.repeat(16) } };
      await present({ ...composer, turn });
      await browser.observed('!document.getElementById("stop").disabled');
      await present({ ...composer, turn: { ...turn, phase: 'terminal', terminal_kind: 'cancelled', stop_status: 'stopping' } });
      await browser.observed('document.getElementById("stop").disabled');
      await browser.observed('document.querySelector(".wk-agent").innerText.includes("Stopped")');
    } finally { await browser.close(); }
  });

test('editor Briefs offers Search with no pins and after every pin is removed', { skip: !browserAvailable }, async t => {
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
      tree: { label: 'Coastal Atlas', binding: 'briefs-fixture', nodes: [] }, navigation: { destination: 'Briefs', sequence: 1 } };
    const present = items => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state: { ...state, composer: { ...initial.composer, items } } }) + '})); true');
    const active = 'document.querySelector(".wk-rail [aria-current=page]")?.textContent.trim()';
    const empty = 'document.querySelector(".wk-work .airk-empty-state")';
    const assertEmpty = async () => {
      await browser.observed(active + ' === "Briefs" && ' + empty + '?.querySelector("h3").textContent === "No pinned evidence yet"');
      assert.match(await browser.evaluate(empty + '.querySelector("p").textContent'), /select Pin to brief/);
      assert.equal(await browser.evaluate(empty + '.querySelector("button").textContent'), 'Search the project');
    };

    await present([]);
    await assertEmpty();
    await capture('briefs-no-pins');

    const unpinned = { ...pin, id: 'other-passage', nativeId: '72'.repeat(16), label: 'Loose notes', pinned: false };
    await present([pin, unpinned]);
    await browser.observed('document.querySelector(".wk-work .wk-context-item")?.textContent.includes("Tide survey guide")');
    assert.equal(await browser.evaluate(empty), null);

    await present([{ ...pin, removed: true }, unpinned]);
    await assertEmpty();
    assert.equal(await browser.evaluate('document.querySelector(".wk-work .wk-context-item")'), null);
    await capture('briefs-removed-pins');

    await browser.evaluate(empty + '.querySelector("button").click()');
    await browser.observed(active + ' === "Search" && document.querySelector(\'[aria-label="Search project indexes"]\')');
    assert.equal(await browser.evaluate('document.querySelector(".wk-breadcrumb strong").textContent'), 'Coastal Atlas');
  } finally { await browser.close(); }
});

test('editor Conflicts describes only selected sources and resets when cleared', { skip: !browserAvailable }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const initial = initialState();
    const index = indexes[0];
    const passages = [
      ['Survey policy', 'survey.md', 'Measure the water before recording the result.'],
      ['Tide calculation', 'src/tide.rs', 'The calculation uses the current measurement.'],
      ['Survey retest', 'tests/survey.rs', 'The retest records the observed water level.'],
    ];
    const items = passages.map(([label, path, text], offset) => ({
      id: 'survey-' + offset, nativeId: String(71 + offset).repeat(16), label,
      origin: { source_relative_path: path, index_id: index.id, source_root_id: index.rootId, publication: index.publication },
      lines: { first: 12, last: 12 }, edit: 'original', originalText: text, text, pinned: false, removed: false,
    }));
    const state = { ...initial, roots: [{ id: index.id, name: 'Survey guides', root: index.root }],
      tree: { label: 'Coastal Atlas', binding: 'claims-fixture', nodes: [] }, navigation: { destination: 'Conflicts', sequence: 1 },
      composer: { ...initial.composer, items } };
    await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state }) + '})); true');
    const wait = browser.observed;
    const click = async selector => {
      await wait(selector);
      await browser.evaluate('(' + selector + ').click()');
    };
    const active = 'document.querySelector(".wk-rail [aria-current=page]")?.getAttribute("aria-label")';
    await wait(active + ' === "Conflicts"');
    const titles = await exerciseClaimSelections({ observe: browser.evaluate, wait, click, dispatch: browser.evaluate, capture },
      passages.map(([,path]) => path));
    assert.deepEqual(titles, passages.map(([title]) => title));
    await click('document.querySelector(".wk-claims .airk-empty-state button")');
    await wait(active + ' === "Search" && document.querySelector(\'[aria-label="Search project indexes"]\')');
    assert.equal(await browser.evaluate('document.querySelector(".wk-breadcrumb strong").textContent'), 'Coastal Atlas');
  } finally { await browser.close(); }
});

test('editor selection keeps keyboard focus and preserves the original excerpt on cancel', { skip: !browserAvailable }, async t => {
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
    const present = value => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state: { ...state, composer: { ...state.composer, items: [value] } } }) + '})); true');
    await present(item);
    const text = (tag, label) => '[...document.querySelectorAll(".wk-agent '+ tag +'")].find(node=>node.textContent.trim()===' + JSON.stringify(label) + ')';
    await browser.observed(text('button', 'Context'));
    await browser.evaluate(text('button', 'Context') + '.click()');
    await browser.observed(text('summary', 'Edit context and history'));
    await browser.evaluate(text('summary', 'Edit context and history') + '.click()');
    assert.equal(await browser.evaluate('document.querySelector("#curatedHistoryHeading").hidden'), true);
    const excerpt = 'document.querySelector(".wk-agent details.wb-citation")';
    await browser.evaluate(excerpt + '.querySelector("summary").click()');
    await browser.evaluate(text('button', 'Trim excerpt') + '.click()');
    await browser.observed('document.activeElement === ' + excerpt + '.querySelector("textarea")');
    assert.equal(await browser.evaluate(excerpt + '.querySelector("textarea").value'), original);
    await browser.evaluate(text('button', 'Keep selection') + '.click()');
    await browser.observed(excerpt + '?.querySelector("[role=alert]")?.innerText.includes("Select text")');
    assert.equal(await browser.evaluate('posts.filter(message=>message.type==="composer.item").length'), 0);
    await browser.evaluate(text('button', 'Cancel') + '.click()');
    await browser.evaluate(text('button', 'Trim excerpt') + '.click()');
    const editor = 'document.querySelector(".wk-excerpt-editor")';
    await browser.call('Emulation.setDeviceMetricsOverride', { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await browser.observed('(() => {const box=' + editor + '.getBoundingClientRect(), pane=document.querySelector(".wk-agent-body").getBoundingClientRect();return box.top>=pane.top-1 && box.bottom<=pane.bottom+1;})()');
    assert.equal(await browser.evaluate('document.querySelector("#client").selectedOptions[0].textContent'), 'Choose an agent');
    await browser.evaluate(excerpt + '.querySelector("textarea").setSelectionRange(0, 15)');
    await capture('context-selection');
    await browser.evaluate(text('button', 'Cancel') + '.click()');
    assert.equal(await browser.evaluate('document.activeElement.textContent'), 'Trim excerpt');
    assert.equal(await browser.evaluate(excerpt + '.querySelector("pre").innerText'), original);
    await browser.evaluate(text('button', 'Trim excerpt') + '.click()');
    await browser.evaluate(excerpt + '.querySelector("textarea").setSelectionRange(0, 15)');
    await browser.evaluate(text('button', 'Keep selection') + '.click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message=>message.type==="composer.item")'),
      [{type: 'composer.item', id: item.id, action: 'trim', start: 0, end: Buffer.byteLength(original.slice(0, 15))}]);
    await present({ ...item, edit: 'trimmed', text: original.slice(0, 15), trimStart: 0, trimEnd: Buffer.byteLength(original.slice(0, 15)) });
    await browser.observed(text('button', 'Restore original excerpt'));
    await browser.evaluate(text('button', 'Restore original excerpt') + '.click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message=>message.type==="composer.item").at(-1)'),
      {type: 'composer.item', id: item.id, action: 'original'});
  } finally { await browser.close(); }
});

test('shipped editor cards follow native scores across indexes and restore ordinary order from the same read',
  { skip: browserAvailable ? false : 'Chromium is required for editor DOM qualification.' }, async t => {
    const browser = await browserHarness();
    try {
      const capture = await loadShell(browser, t);
      const state = { ...initialState(), tree: { label: 'Coastal Atlas', binding: 'search-fixture', nodes: [] } };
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
      const summaries = 'document.querySelectorAll(\'.wk-main [aria-label="Searched and skipped folders"] li\')';
      const scored = {state:'scored',availability:'verified',profile_sha256:'09'.repeat(32),ordinary_count:3,eligible_count:3,
        scored:[{ordinary_rank:2,score:0.9,scored_passage_tokens:30},{ordinary_rank:1,score:0.6}]};
      for (const [generation, ids, expected] of [[1, undefined, ['Beta','Alpha','Gamma']], [2,['c','a'],['Gamma','Alpha','Beta']]]) {
        const searchRead = {request:{arguments:{query:'combined'}}, response:{structuredContent:{members:[{index_id:'first'},{index_id:'second'}],
          ranking:['a','b','c'],cursor:'retained'},_meta:{'airk.workbench.search-scoring/1':scored}}};
        const next = {...state,generation,initialized:true,query:'combined',results,codeScoring:scored,scoredCodeIds:ids,searchRead,
          coverage,
          sourceOpen: { citation: results[0], observation: searchRead, dirty: false, verification: 'matches_index' }};
        await browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:'+JSON.stringify({type:'state',state:next})+'})); true');
        await browser.observed('document.querySelectorAll(".wb-results .wk-result-title").length === 3');
        assert.deepEqual(await browser.evaluate('[...' + summaries + '].map(el=>el.innerText.trim())'), [
          'Survey guides · Indexed version 1 · Up to date · Searched · Text not checked',
          'Harbor handbook · Indexed version 2 · Up to date · Searched · Text not checked',
        ]);
        assert.equal(await browser.evaluate('!!(' + summaries + '[0].compareDocumentPosition(document.querySelector(".wb-results")) & Node.DOCUMENT_POSITION_FOLLOWING)'), true);
        const titles = () => browser.evaluate('[...document.querySelectorAll(".wb-results .wk-result-title")].map(el=>el.textContent)');
        assert.deepEqual(await titles(), expected);
        assert.match(await browser.evaluate('document.querySelector(".wb-results .wk-score").title'), /0[.]90.*position before scoring 2.*30 tokens/);
        assert.equal(await browser.evaluate('document.getElementById("codeOrder").hidden'),false);
        await browser.evaluate('document.getElementById("codeOrder").click()');
        assert.deepEqual(await titles(), ['Alpha','Beta','Gamma']);
        assert.equal(await browser.evaluate('document.querySelectorAll(".wb-results .wk-score").length'),0);
        await browser.evaluate('document.getElementById("codeOrder").click()');
        assert.deepEqual(await titles(), expected);
        const secondary = await browser.evaluate('document.querySelector("#results article p.meta").textContent');
        assert.match(secondary,/position before scoring 2.*30 tokens/);
        assert.deepEqual(await browser.evaluate('JSON.parse(document.querySelector("#searchReceipt pre").textContent)'),searchRead);
      }
      await browser.observed('document.querySelector(".wk-current-excerpt")?.textContent==="Full Alpha"');
      await capture('search');
      const present = next => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
        JSON.stringify({ type: 'state', state: next }) + '})); true');
      const nav = 'document.querySelector(".wk-rail [aria-current=page]")';
      for (const [scene, disposition, role, text] of [
        ['search-fresh', {}, 'status', 'Enter a query'],
        ['search-loading', { busy: true, query: 'high tide' }, 'status', 'Searching'],
        ['search-empty', { initialized: true, query: 'high tide', coverage: coverage.slice(0, 1) }, 'status', 'No matches'],
        ['search-unsearched', { initialized: true, query: 'high tide' }, 'status', 'No folders could be searched'],
        ['search-error', { initialized: true, query: 'high tide', error: 'workbench_search_unavailable' }, 'alert', 'AIRK could not complete searching this workspace'],
      ]) {
        await present({ ...state, ...disposition });
        const status = 'document.querySelector(".wk-main [role=' + role + ']")?.innerText';
        await browser.observed(status + '?.includes(' + JSON.stringify(text) + ')');
        assert.equal(await browser.evaluate(nav + '.textContent'), 'Search');
        await capture(scene);
      }
    } finally { await browser.close(); }
  });

test('editor evidence renders task drafts, loading, success, error and closed technical details', { skip: !browserAvailable }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const index = { id: indexes[0].id, name: 'Survey guides', root: '/fixture' };
    const initial = { ...initialState(), roots: [index], tree: { label: 'Coastal Atlas', binding: 'evidence-fixture', nodes: [] } };
    const present = state => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' +
      JSON.stringify({ type: 'state', state }) + '})); true');
    await present(initial);
    const area = 'document.querySelector(\'[aria-label="Project evidence"]\')';
    await browser.observed('[...document.querySelectorAll("nav button")].some(button=>button.textContent==="Evidence desk")');
    await browser.evaluate('[...document.querySelectorAll("nav button")].find(button=>button.textContent==="Evidence desk").click()');
    await browser.observed(area + '?.innerText.includes("Choose an evidence task")');
    await capture('evidence-fresh');
    await browser.evaluate('{const form=' + area + '.querySelector("form"), query=form.querySelector("input");query.value="high tide";query.dispatchEvent(new Event("input",{bubbles:true}));}');
    const select = task => browser.evaluate('{const tool=' + area + '.querySelector("form select");tool.value=' + JSON.stringify(task)
      + ';tool.dispatchEvent(new Event("change",{bubbles:true}));}');
    await select('airk_symbols');
    await select('airk_search');
    assert.equal(await browser.evaluate(area + '.querySelector("form input").value'), 'high tide');
    await present({ ...initial, evidence: { busy: true, observations: [] } });
    await browser.observed(area + '?.innerText.includes("Reading evidence")');
    await capture('evidence-loading');
    const response = {
      members: [{ index_id: index.id, outcome: 'complete', result: {
        semantic_readiness: { state: 'partial' }, discovery_readiness: { state: 'ready' }, truncated: true, total: 3,
        hits: [{ title: 'High tide', text: 'Record the observation.', citation: { path: 'Field Guide.md', start_line: 12 } }],
      } }], publication_vector: { members: [{ index_id: index.id, publication: indexes[0].publication }] },
      agent_evidence: { members: [{ index_id: index.id, coverage: 'partial' }] },
    };
    await present({ ...initial, evidence: { busy: false, observations: [{ request: { name: 'airk_search' }, response }] } });
    await browser.observed(area + '?.innerText.includes("Field Guide.md")');
    assert.match(await browser.evaluate(area + '.innerText'), /Survey guides[\s\S]*Indexed version \d+[\s\S]*Partly searched[\s\S]*Meaning-based search partly ready[\s\S]*Source discovery ready[\s\S]*Showing 1 of 3 results/);
    assert.equal(await browser.evaluate(area + '.querySelector("details").open'), false);
    assert.ok(!(await browser.evaluate(area + '.innerText')).includes(index.id));
    await capture('evidence');
    await browser.evaluate(area + '.querySelector("summary").click()');
    await capture('evidence-technical-details');
    assert.deepEqual(await browser.evaluate('JSON.parse(' + area + '.querySelector("pre").textContent)[0].response'), response);
    await present({ ...initial, evidence: { busy: false, observations: [], error: 'workbench_search_unavailable' } });
    await browser.observed(area + '.querySelector("[role=alert]")?.textContent.includes("reading evidence")');
    assert.ok(!(await browser.evaluate(area + '.innerText')).includes('workbench_search_unavailable'));
    await browser.evaluate(area + '.querySelector("form").requestSubmit()');
    const submitted = await browser.evaluate('posts.findLast(message => message.type === "evidence.read")');
    assert.equal(submitted.arguments.query, 'high tide');
    const evidenceRequest = { name: submitted.tool, arguments: submitted.arguments };
    const unavailable = { members: [{ index_id: index.id, outcome: 'failed', is_error: true,
      result: { code: 'publication_busy', action: 'repeat_same_request', retryable: true, retry_after_ms: 2000 } }] };
    await present({ ...initial, evidence: { busy: false, observations: [{ request: evidenceRequest, response: unavailable }] } });
    await browser.observed(area + '.innerText.includes("Try again in 2 seconds.")');
    assert.ok(!(await browser.evaluate(area + '.innerText')).includes('publication_busy'));
    await capture('evidence-error');
    await browser.evaluate('[...' + area + '.querySelectorAll("button")].find(button=>button.textContent==="Retry").click()');
    assert.deepEqual(await browser.evaluate('posts.filter(message => message.type === "evidence.read")'), [submitted, submitted]);
    await present({ ...initial, evidence: { busy: false, observations: [{ request: evidenceRequest, response: {
      members: [{ index_id: index.id, outcome: 'failed', is_error: true, result: { error: { class: 'forbidden', retryable: false } } }],
    } }] } });
    await browser.observed(area + '.innerText.includes("cannot access Survey guides")');
    assert.ok(!(await browser.evaluate(area + '.innerText')).includes('Try again in'));
    assert.equal(await browser.evaluate('[...' + area + '.querySelectorAll("button")].some(button=>button.textContent==="Retry")'), false);
    const minimal = { items: [
      { name: 'sampleTide', file: 0, lines: [5, 7], signature: 'fn sampleTide()' },
      { name: 'unbound', file: 1, lines: [5, 7] },
    ], files: [{ path: 'harbor.rs' }], provenance: [] };
    const showNative = (name, result) => present({ ...initial, evidence: { busy: false, observations: [{ request: { name }, response: {
      members: [{ index_id: index.id, outcome: 'complete', result: { structuredContent: result } }],
    } }] } });
    await showNative('airk_symbols', { minimal });
    const compact = area + '.querySelector(\'[aria-label="Evidence results"]\')';
    await browser.observed(compact + '?.innerText.includes("harbor.rs · lines 5–7")');
    assert.match(await browser.evaluate(compact + '.innerText'), /sampleTide[\s\S]*Survey guides[\s\S]*fn sampleTide\(\)/);
    assert.doesNotMatch(await browser.evaluate(compact + '.innerText'), /unbound/);
    await showNative('airk_outline', { read: { status: 'success' }, content: {
      representation: 'minimal', items: [{ name: 'section', lines: [3, 3], location: { Page: { number: 4 } } }],
      files: [{ path: 'outline.pdf' }], provenance: [],
    } });
    await browser.observed(compact + '?.innerText.includes("outline.pdf · Page 4")');
  } finally { await browser.close(); }
});

test('editor saved decisions show the scoped titles returned by the host', { skip: !browserAvailable }, async t => {
  const browser = await browserHarness();
  try {
    const capture = await loadShell(browser, t);
    const initial = initialState();
    const index = indexes[0];
    const binding = '4a'.repeat(32);
    const fixture = { ...initial, tree: { label: 'Coastal Atlas', binding, nodes: [] }, reviewProjects: [{
      id: project, name: 'Coastal Atlas', binding, namespace: '5a'.repeat(16), revision: 7,
      members: [{ id: index.id, name: 'Survey guides', roots: [{ id: index.rootId, path: index.root, missing: false }] }],
    }] };
    const emit = data => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(data) + '})); true');
    await emit({ type: 'state', state: fixture });
    const button = label => '[...document.querySelectorAll("button")].find(el=>el.textContent===' + JSON.stringify(label) + ')';
    await browser.observed(button('Local records'));
    await browser.evaluate(button('Local records') + '.click()');
    await browser.observed(button('Find saved decisions'));
    await capture('records-fresh');
    await browser.evaluate(button('Find saved decisions') + '.click()');
    await browser.observed('posts.find(message=>message.type==="review.list")');
    const sent = await browser.evaluate('posts.find(message=>message.type==="review.list")');
    assert.equal(sent.project, project);
    assert.equal(sent.index, index.id);
    await capture('records-loading');
    const id = 'ea'.repeat(16);
    await emit({ type:'review.list.result', scope: binding, ticket: sent.ticket,
      result: { rows: [{ id, title: 'Keep the governing passage' }], next: null } });
    const area = 'document.querySelector(\'[aria-label="Review decisions"]\')';
    await browser.observed(area + '?.innerText.includes("Keep the governing passage")');
    assert.equal(await browser.evaluate(area + '.innerText.includes(' + JSON.stringify(id) + ')'), false);
    await capture('records');
    await browser.evaluate(button('Find saved decisions') + '.click()');
    const replaced = await browser.evaluate('posts.findLast(message=>message.type==="review.list")');
    assert.notEqual(replaced.ticket, sent.ticket);
    await emit({ type: 'review.list.result', scope: binding, ticket: replaced.ticket,
      error: 'The workspace changed. Choose a folder and find saved decisions again.' });
    await browser.observed(area + '?.innerText.includes("Could not list saved decisions")');
    assert.equal(await browser.evaluate(button('Find saved decisions') + '.disabled'), false);
  } finally { await browser.close(); }
});

test('editor review shows each planned and confirmed citation by indexed source rather than record ID', { skip: !browserAvailable }, async t => {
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
    const fixture = { ...initial, tree: { label: 'Coastal Atlas', binding, nodes: [] },
      composer: { ...initial.composer, items: [item] }, reviewProjects: [{
        id: project, name: 'Coastal Atlas', binding, namespace: '5a'.repeat(16), revision: 7,
        members: [{ id: index.id, name: 'Survey guides', roots: [{ id: index.rootId, path: index.root, missing: false }] }],
      }] };
    const emit = data => browser.evaluate('window.dispatchEvent(new MessageEvent("message",{data:' + JSON.stringify(data) + '})); true');
    await emit({ type: 'state', state: fixture });
    const button = '[...document.querySelectorAll("button")].find(el=>el.textContent==="Local records")';
    await browser.observed(button);
    await browser.evaluate(button + '.click()');
    const area = 'document.querySelector(\'[aria-label="Review decisions"]\')';
    await browser.observed(area);
    assert.match(await browser.evaluate(area + '.innerText'), /1 selected citation\s+survey\.md · lines 12–13 · Survey guides/);
    await browser.evaluate(`for(const [query,value] of [['form input','Harbor QA'],['form textarea','Retain the tide measurement']]){
      const field=${area}.querySelector(query);field.value=value;field.dispatchEvent(new Event('input',{bubbles:true}));
    }`);
    await browser.evaluate(area + '.querySelector("form").requestSubmit()');
    const sent = await browser.evaluate('posts.find(message=>message.type==="review.call")');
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
