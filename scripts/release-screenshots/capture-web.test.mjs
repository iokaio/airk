// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { mkdir, mkdtemp, readFile, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { captureWebScreenshots } from './capture-web.mjs';
import { BrowserDeadline, browserStep, HarnessFailure } from '../integrated-suite/browser-common.mjs';
import { navigateEntry } from '../integrated-suite/browser-signin.mjs';
import { describe, indexes, project } from '../../packages/ui/test/fixtures/workbenchSearch.mjs';
import { browserSkip, browserHarness } from '../../packages/ui/test/browserHarness.mjs';
import visibleText from './visibleText.cjs';
import { assertCleanFrame, editorFrame } from './capture-vscode.cjs';

const origin = 'http://127.0.0.1:18081';
const fixture = {origin,project,projectName:'payout-demo-012abc',index:indexes[0].id,query:'negative amounts',forbidden:[]};
const base = '/admin/spaces/' + project;
const overview = base + '/manage/overview';
const search = base + '/workbench/search';
const api = '/admin/api/v1/spaces/' + project + '/call/';
const proof = 'a'.repeat(64);
const entry = origin + '/admin/enter?l=' + proof;
const assets = new URL('../../crates/airk-cli/admin-assets/',import.meta.url);

const fixtureRoot = 'D:\\fixture\\payout';

function observeCoverageWait(page) {
  const started = Promise.withResolvers();
  const getByRole = page.getByRole.bind(page);
  page.getByRole = (role, options) => {
    const region = getByRole(role, options);
    if (role === 'region' && options?.name === 'Folders in this project') {
      const filter = region.filter.bind(region);
      region.filter = options => {
        const coverage = filter(options);
        const waitFor = coverage.waitFor.bind(coverage);
        coverage.waitFor = options => {
          const pending = waitFor(options);
          started.resolve();
          return pending;
        };
        return coverage;
      };
    }
    return region;
  };
  return started.promise;
}

test('release web capture waits for the delivered project region before capturing Workbench', {
  skip: process.env.AIRK_TEST_BROWSER_FIXTURES !== '1' && 'Set AIRK_TEST_BROWSER_FIXTURES=1 with a private Windows temp root',
  timeout: 75_000,
}, async () => {
  const manifest = JSON.parse(await readFile(new URL('manifest.json',assets),'utf8'));
  const files = new Map(await Promise.all(Object.entries(manifest.files).map(async ([name,record]) =>
    [name,{contentType:record.content_type,body:await readFile(new URL(name,assets))}])));
  const css = [...files.keys()].find(name => name.endsWith('.css'));
  const {openPrivateEdge,privateContext} = await import('../integrated-suite/browser-edge.mjs');
  const {createWindowsProfile} = await import('../../packages/ui/test/browserProfiles.mjs');
  const profile = await createWindowsProfile();
  const run = await mkdtemp(join(tmpdir(),'airk-web-captures-'));
  const staging = join(run,'shots');
  await mkdir(staging);
  const described = Promise.withResolvers(), release = Promise.withResolvers();
  let edge, context, denied = false, signedIn = false;
  try {
    edge = await openPrivateEdge({profile:profile.userDataDir, edge:process.env.AIRK_BROWSER});
    context = await privateContext(edge.browser,origin,{denyTurn:true});
    const page = await context.newPage();
    const deliveredCoverage = page.locator('section[aria-label="Folders in this project"] > h2')
      .filter({hasText:fixture.projectName});
    const coverageWait = observeCoverageWait(page);
    let deliveryStarted = false, coverageSeen = false, screenshots = 0;
    const goto = page.goto.bind(page);
    page.goto = async (url, options) => {
      if (url === origin + overview.replace('/overview','/records')) {
        assert.ok(deliveryStarted && await deliveredCoverage.isVisible(),
          'Workbench opened before the fixture project rendered');
        coverageSeen = true;
      }
      return goto(url, options);
    };
    const screenshot = page.screenshot.bind(page);
    page.screenshot = async options => {
      assert.ok(coverageSeen, 'A screenshot was requested before the fixture project rendered');
      assert.equal(await page.locator('.wk-project-tree details[open]').count(), 0, 'The project tree is collapsed');
      if (page.url() === origin + search) assert.equal(await page.locator('.wk-project-tree code').textContent(), fixtureRoot, 'The product still owns the real fixture root');
      screenshots++;
      return screenshot(options);
    };
    await page.route(origin + '/**', async route => {
      const url = new URL(route.request().url());
      if (url.pathname === '/admin/enter' && url.href === entry) {
        signedIn = true;
        return route.fulfill({contentType:'text/html',body:'<h1>Signed in</h1>'});
      }
      if (!signedIn || (denied && url.pathname === overview)) {
        return route.fulfill({status:401,contentType:'text/html',
          body:'<h1>Open AIRK</h1><a href="' + entry + '">Private entry</a>'});
      }
      if (url.pathname === overview) return route.fulfill(files.get('index.html'));
      if (url.pathname === overview.replace('/overview','/records')) return route.fulfill({contentType:'text/html',
        body:'<section aria-label="Browse project records"><h2>Fictional payout records</h2></section>'});
      if (url.pathname.startsWith('/admin/assets/')) return route.fulfill(files.get(url.pathname.split('/').at(-1)));
      if (url.pathname === api + 'project.describe') {
        described.resolve();
        await release.promise;
        deliveryStarted = true;
        return route.fulfill({json:{schema:'airk-admin/1',operation:'project.describe',ok:true,
          result:describe([{...indexes[0],name:fixture.projectName}],{name:fixture.projectName})}});
      }
      if (url.pathname === search) {
        return route.fulfill({contentType:'text/html',body:`<link rel="stylesheet" href="/admin/assets/${css}">
          <aside class="wk-project-tree"><details open><summary>Project actions</summary><code>${fixtureRoot}</code></details></aside>
          <main class="wk-theme"><form role="search"><input type="search" aria-label="Search this project">
          <label>Type<select><option value="references">References</option><option value="passages">Passages</option></select></label>
          <label>Scope<select id="scope"><option value="all">Entire project</option><option value="${fixture.index}">Payout</option></select></label>
          </form><section class="wk-card wk-task" hidden><ul class="wb-citations"></ul></section></main>
          <script>
            document.querySelector('form').onsubmit = async event => {
              event.preventDefault();
              const query = document.querySelector('[type=search]').value;
              const index = document.querySelector('#scope').value;
              const response = await fetch(${JSON.stringify(api+'search.call')},{method:'POST',body:JSON.stringify({
                method:{tools_call:{tool:'airk_search',arguments:{query,index_ids:[index]}}}
              })});
              const payload = await response.json();
              const results = document.querySelector('.wb-citations');
              results.textContent = payload.result.result.citation.path;
              results.parentElement.hidden = false;
            };
          </script>`});
      }
      if (url.pathname === api + 'search.call') {
        assert.deepEqual(route.request().postDataJSON().method.tools_call.arguments,{query:fixture.query,index_ids:[fixture.index]});
        return route.fulfill({json:{ok:true,result:{result:{citation:{path:'payout_export.py'}}}}});
      }
      return route.fulfill({status:404,body:''});
    });

    const signIn = () => navigateEntry(page,entry,origin);
    const capture = captureWebScreenshots(page,{...fixture,staging},signIn);
    void capture.catch(() => {});
    try {
      await browserStep('Observe the project read and region wait while the response is held', () => Promise.race([
        Promise.all([described.promise, coverageWait]),
        capture.then(() => assert.fail('Capture completed before waiting for the fixture project')),
      ]));
      assert.equal(await deliveredCoverage.count(),0);
      assert.equal(screenshots,0);
      assert.deepEqual(await readdir(staging),[]);
    } finally { release.resolve(); }
    await capture;

    assert.equal(screenshots,2);
    assert.deepEqual((await readdir(staging)).sort(),['airk-admin-web.png','airk-workbench-web.png']);
    for (const file of await readdir(staging)) {
      const png = await readFile(join(staging,file));
      assert.equal(png.subarray(0,8).toString('hex'),'89504e470d0a1a0a');
      assert.deepEqual([png.readUInt32BE(16),png.readUInt32BE(20)],[1440,900]);
      assert.ok(png.length <= 2_097_152, file + ' exceeds the release limit');
    }

    denied = true;
    await assert.rejects(captureWebScreenshots(page,{...fixture,staging},signIn), error =>
      error instanceof HarnessFailure && /expected fixture route.*HTTP 401/.test(error.message));
    assert.match(await readFile(join(run,'web-failure.txt'),'utf8'),/Open AIRK/);
    const dom = await readFile(join(run,'web-failure.html'),'utf8');
    assert.match(dom,/<h1>Open AIRK<\/h1>/);
    assert.ok(!dom.includes(proof));
  } finally {
    release.resolve();
    try { await context?.close(); }
    finally {
      await edge?.close();
      await profile.remove();
      await rm(run,{recursive:true,force:true});
    }
  }
});

test('the capture guard checks text and displayed controls inside the screenshot viewport', {
  skip: browserSkip,
}, async () => {
  const privatePath = 'D:\\Users\\owner\\private';
  const fixturePath = 'C:\\Users\\demo\\payout';
  const browser = await browserHarness();
  try {
    await browser.call('Emulation.setDeviceMetricsOverride', {width:640,height:360,deviceScaleFactor:1,mobile:false});
    const {frameTree} = await browser.call('Page.getFrameTree');
    await browser.call('Page.setDocumentContent', {frameId:frameTree.frame.id,html:`
      <!doctype html><body>
        <p title="${privatePath}" data-source="${privatePath}">Project search</p>
        <details id="details"><summary>Project actions</summary>
          <p>${privatePath}</p><input value="${privatePath}">
        </details>
        <select id="folder">
          <option value="${privatePath}">Selected folder</option><option label="${privatePath}">Hidden option</option>
        </select>
        <input id="query" value="payout" aria-label="${privatePath}">
        <input type="checkbox" value="${privatePath}"><input hidden value="${privatePath}">
        <p style="visibility:hidden">${privatePath}</p>
        <p style="opacity:0">${privatePath}</p>
        <pre style="height:20px;line-height:20px;overflow:hidden">Visible line\n${privatePath}</pre>
        <p id="shown">${fixturePath}</p>
        <div class="notifications-toasts"><div class="notification-toast" hidden>Runtime arguments error</div></div>
        <p style="position:absolute;top:700px">${privatePath}</p>
      </body>`});
    const read = () => browser.evaluate('(' + visibleText.captureText.toString() + ')()');
    const initial = await read();
    for (const shown of ['Project actions', 'Selected folder', 'payout', 'Visible line', fixturePath]) {
      assert.ok(initial.includes(shown), shown);
    }
    assert.ok(!initial.includes(privatePath), JSON.stringify(initial));
    assert.ok(!initial.includes('Hidden option'));
    assert.doesNotThrow(() => visibleText.assertPublicText(initial, [], 'Fixture'));

    for (const [change, restore] of [
      ['document.querySelector("#details").open = true', 'document.querySelector("#details").open = false'],
      ['document.querySelector("#folder").selectedIndex = 1', 'document.querySelector("#folder").selectedIndex = 0'],
      ['document.querySelector("#query").value = ' + JSON.stringify(privatePath), 'document.querySelector("#query").value = "payout"'],
      ['scrollTo(0, 700)', 'scrollTo(0, 0)'],
    ]) {
      await browser.evaluate(change);
      const captured = await read();
      assert.throws(() => visibleText.assertPublicText(captured, [], 'Fixture'), /Capture refused/, change);
      await browser.evaluate(restore);
    }
    const frame = () => browser.evaluate('(' + editorFrame.toString() + ')()');
    assert.doesNotThrow(() => assertCleanFrame({title:'Fixture',toasts:0}, initial));
    assert.equal((await frame()).toasts, 0);
    await browser.evaluate('document.querySelector(".notification-toast").hidden = false');
    const withToast = await frame();
    assert.equal(withToast.toasts, 1);
    assert.throws(() => assertCleanFrame(withToast, initial), /notification toast/);
  } finally {
    await browser.close();
  }
});

test('missing fixture coverage reports the typed deadline and retains both views', async t => {
  const directory = await mkdtemp(join(tmpdir(),'airk-web-capture-deadline-'));
  t.after(() => rm(directory,{recursive:true,force:true}));
  const text = 'Opening the local Admin page…';
  const dom = '<html><body><p role="status">' + text + '</p></body></html>';
  const page = {
    emulateMedia:async () => {},
    goto:async () => ({ok:() => true}),
    url:() => origin + overview,
    getByRole:() => ({filter:() => ({waitFor:async () => {
      const error = Error('Fixture coverage never arrived');
      error.name = 'TimeoutError';
      throw error;
    }})}),
    evaluate:async () => ({text,dom}),
  };
  await assert.rejects(captureWebScreenshots(page,{...fixture,staging:join(directory,'shots')},async () => {}), error =>
    error instanceof BrowserDeadline && error.code === 'browser_step_deadline' && error.step === 'Wait for the fixture project folders');
  assert.equal(await readFile(join(directory,'web-failure.txt'),'utf8'),text);
  assert.equal(await readFile(join(directory,'web-failure.html'),'utf8'),dom);
});
