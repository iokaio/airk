// SPDX-License-Identifier: Apache-2.0
// Real rendering controls only. This does not claim live native transport parity.
import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { browserAvailable, browserHarness } from './browserHarness.mjs';
const { build } = createRequire(new URL('../../vscode/package.json', import.meta.url))('esbuild');
const root = fileURLToPath(new URL('../../../', import.meta.url));
const manifest = JSON.parse(await readFile(new URL('../generated/help-manifest.json', import.meta.url), 'utf8'));
const noProject = JSON.parse(await readFile(new URL('../../../fixtures/split/workbench_help/no-project.json', import.meta.url), 'utf8'));
let browser;
before(async () => { if (browserAvailable) browser = await browserHarness(); });
after(async t => { try { await browser?.close(); } finally { t.diagnostic(JSON.stringify({browser_ownership:browser?.observation})); } });

for (const host of ['browser', 'editor']) {
  test(`shared Help ${host}: real full-text selection, article focus and complete native tool definition at390px`,
    { skip: browserAvailable ? false : 'Set AIRK_BROWSER to Chromium for real DOM qualification.' }, async () => {
      const browserHost = host === 'browser';
      const source = browserHost ? 'packages/admin/src' : 'packages/vscode/src/explorerWebview';
      const contents = browserHost
        ? `import {h,render} from 'preact'; import {BundledHelp} from './bundledHelp'; render(h(BundledHelp,{}),document.body);`
        : `import {h,render} from 'preact';
          import {useEffect} from 'preact/hooks';
          import {HelpScreen} from './help';
          function EditorHelpFixture() {
            useEffect(() => { queueMicrotask(() => { window.helpMountEffectsFlushed = true; }); }, []);
            return h(HelpScreen,{route:{view:'help'},state:{trusted:false,nativeExecutionEnabled:false,connection:'disconnected'},go(){}});
          }
          render(h(EditorHelpFixture),document.body);`;
      const isolated = contents.replace('render(h(', `const host=document.createElement('main');document.body.append(host);window.unmountHelp=()=>render(null,host);render(h(`).replace(',document.body);', ',host);');
      const bundle = await build({ stdin: { contents: isolated, resolveDir: `${root}/${source}`, sourcefile: 'help-dom.tsx' },
        bundle: true, write: false, format: 'iife', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact',
        plugins: [{ name: 'offline-help', setup(plugin) {
          plugin.onResolve({ filter: /^airk-explorer-help$/ }, () => ({ path: 'manifest', namespace: 'offline-help' }));
          plugin.onLoad({ filter: /.*/, namespace: 'offline-help' }, () => ({ contents: JSON.stringify(manifest), loader: 'json' }));
          plugin.onResolve({ filter: /^\.\/api$/ }, args => !browserHost && args.importer.includes('explorerWebview') ? { path: 'api', namespace: 'offline-api' } : undefined);
          plugin.onLoad({ filter: /.*/, namespace: 'offline-api' }, () => ({ contents: `export function request(){window.unexpectedNativeCalls++;return Promise.reject(Error('offline'));}` }));
        } }],
      });
      await browser.call('Emulation.setDeviceMetricsOverride', { width: 390, height: 760, deviceScaleFactor: 1, mobile: false });
      await browser.evaluate('window.unmountHelp?.();document.body.replaceChildren();window.unexpectedNativeCalls=0;');
      const css = await readFile(new URL(browserHost ? '../../admin/src/app.css' : '../../vscode/src/explorerWebview/styles.css', import.meta.url), 'utf8');
      await browser.evaluate(`document.head.replaceChildren();{const style=document.createElement('style');style.textContent=${JSON.stringify(css)};document.head.append(style);}`);
      const phrase = 'source freshness';
      const enterPhrase = `{const input=document.querySelector('input[type="search"],input[aria-label="Search help"]');input.value=${JSON.stringify(phrase)};input.dispatchEvent(new Event('input',{bubbles:true}));}`;
      if (browserHost) {
        await browser.evaluate(bundle.outputFiles[0].text);
      } else {
        // Enter the query in the mount task, before the first passive effects run.
        await browser.evaluate(`window.helpMountEffectsFlushed = false;\n${bundle.outputFiles[0].text}\n${enterPhrase}`);
        await browser.observed('window.helpMountEffectsFlushed === true');
        assert.equal(await browser.evaluate(`document.querySelector('input[aria-label="Search help"]').value`),
          phrase, 'editor Help retains the first query after the mount effects flush');
      }
      await browser.observed(`document.querySelector('input[type="search"],input[aria-label="Search help"]')`);
      const helpGuide = manifest.topics.find(topic => topic.id === noProject.topic);
      assert.ok(helpGuide, 'frozen topic identity is in the shared release');
      await browser.evaluate(`{const input=document.querySelector('input[type="search"],input[aria-label="Search help"]');
        input.value=${JSON.stringify(noProject.question)};input.dispatchEvent(new Event('input',{bubbles:true}));}`);
      const resultSelector = '.bundled-help details li button,.help-index li button';
      await browser.observed(`[...document.querySelectorAll(${JSON.stringify(resultSelector)})].slice(0,3)
        .some(button=>button.textContent.trim()===${JSON.stringify(helpGuide.title)})`);
      await browser.evaluate(`[...document.querySelectorAll(${JSON.stringify(resultSelector)})].slice(0,3)
        .find(button=>button.textContent.trim()===${JSON.stringify(helpGuide.title)}).click()`);
      await browser.observed(`document.activeElement?.tagName==='ARTICLE' &&
        document.activeElement.textContent.includes(${JSON.stringify(noProject.success)}) &&
        document.activeElement.textContent.includes(${JSON.stringify(manifest.productVersion)})`);
      await browser.evaluate(`[...document.querySelectorAll('nav[aria-label="Guide sections"] button')]
        .find(button=>button.textContent===${JSON.stringify(noProject.heading)}).click()`);
      assert.equal(await browser.evaluate('document.activeElement.dataset.helpSection'), noProject.anchor);
      assert.equal(await browser.evaluate('window.unexpectedNativeCalls'), 0);

      const expected = manifest.topics.filter(topic => topic.body.toLowerCase().includes(phrase));
      assert.ok(expected.length, 'independent literal task phrase exists in emitted content');
      await browser.evaluate(enterPhrase);
      await browser.observed(`document.body.textContent.includes('matching')`);
      const title = expected[0].title;
      await browser.evaluate(`{const button=[...document.querySelectorAll('button')].find(button=>button.textContent.trim()===${JSON.stringify(title)});if(!button)throw Error('Full-text topic absent');button.click();}`);
      await browser.observed(`document.activeElement?.tagName==='ARTICLE'`);
      assert.equal(await browser.evaluate(`document.activeElement.textContent.includes(${JSON.stringify(title)})`), true);
      assert.ok(await browser.evaluate('document.activeElement.getBoundingClientRect().top<100'), 'selected article is first in the compact viewport');
      for(const [label,guide]of [['Create an index','indexing.library'],['Connect an agent','management.agents'],['Find missing results','recovering-errors']]){
        const topic=manifest.topics.find(topic=>topic.id===guide);assert.ok(topic,'reviewed existing guide is bundled');
        await browser.evaluate(`[...document.querySelectorAll('button')].find(button=>button.textContent.trim()===${JSON.stringify(label)}).click()`);
        await browser.observed(`document.activeElement?.tagName==='ARTICLE'`);
        assert.equal(await browser.evaluate(`document.activeElement.textContent.includes(${JSON.stringify(topic.title)})`),true,`${label} selects the preserved guide`);
        assert.ok(await browser.evaluate('document.activeElement.getBoundingClientRect().top<100'),'task selection brings article ahead of the long catalog');
      }
      await browser.evaluate(`{const details=[...document.querySelectorAll('details')].find(details=>details.querySelector('summary')?.textContent==='Bundled public tool reference');details.open=true;const select=details.querySelector('select');select.value='help';select.dispatchEvent(new Event('change',{bubbles:true}));}`);
      await browser.observed(`document.body.textContent.includes('Complete native tool definition (JSON)')`);
      const tool = manifest.tools.find(tool => tool.name === 'help');
      const raw = await browser.evaluate(`JSON.parse([...document.querySelectorAll('pre')].find(pre=>{try{return JSON.parse(pre.textContent)?.name==='help';}catch{return false;}}).textContent)`);
      assert.deepEqual(raw, tool);
      assert.equal(await browser.evaluate('window.unexpectedNativeCalls'), 0);
    });
}

test('offline Help restores its search and article after Back, Forward and remount without a native read',
  { skip: browserAvailable ? false : 'Set AIRK_BROWSER to Chromium for real DOM qualification.' }, async () => {
    const server = createServer((_request, response) => { response.setHeader('Content-Type', 'text/html'); response.end('<!doctype html><html><head></head><body></body></html>'); });
    server.listen(0, '127.0.0.1'); await once(server, 'listening');
    try {
      await browser.call('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/admin/#help` });
      await browser.observed(`location.pathname==='/admin/'&&document.readyState==='complete'`);
      const bundle = await build({ stdin: { resolveDir: `${root}/packages/admin/src`, sourcefile: 'offline-app-dom.tsx', contents: `
        import {h,render} from 'preact'; import {App} from './app';
        window.unexpectedNativeCalls=0;window.fetch=()=>{window.unexpectedNativeCalls++;return Promise.reject(Error('Offline Help must not fetch'));};
        window.mountOfflineApp=()=>{const host=document.createElement('main');document.body.append(host);
          window.unmountHelp=()=>render(null,host);render(h(App,{initialGate:{kind:'none'}}),host);};window.mountOfflineApp();
      ` }, bundle: true, write: false, format: 'iife', platform: 'browser', jsx: 'automatic', jsxImportSource: 'preact' });
      await browser.evaluate(bundle.outputFiles[0].text);
      await browser.observed(`document.body.textContent.includes('Find a guide')`);
      await browser.evaluate(`{const search=document.querySelector('input[type="search"]');search.value='source freshness';search.dispatchEvent(new Event('input',{bubbles:true}));}`);
      await browser.observed(`new URLSearchParams(location.hash.split('?')[1]).get('q')==='source freshness'`);
      await browser.evaluate(`{[...document.querySelectorAll('button')].find(button=>button.textContent==='Create an index').click();}`);
      await browser.observed(`new URLSearchParams(location.hash.split('?')[1]).get('guide')==='indexing.library'&&document.querySelector('article')`);
      await browser.evaluate('history.back()');
      await browser.observed(`!new URLSearchParams(location.hash.split('?')[1]).has('guide')&&!document.querySelector('article')`);
      assert.equal(await browser.evaluate(`document.querySelector('input[type="search"]').value`), 'source freshness');
      await browser.evaluate('history.forward()');
      await browser.observed(`new URLSearchParams(location.hash.split('?')[1]).get('guide')==='indexing.library'&&document.querySelector('article')`);
      await browser.evaluate('window.unmountHelp();document.body.replaceChildren();window.mountOfflineApp();');
      await browser.observed(`document.querySelector('article')?.textContent.includes('Index library')`);
      assert.equal(await browser.evaluate(`document.querySelector('input[type="search"]').value`), 'source freshness');
      assert.equal(await browser.evaluate('window.unexpectedNativeCalls'), 0);
    } finally {
      await browser.evaluate('window.unmountHelp?.()');
      server.closeAllConnections(); await new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
    }
  });

test('live project-free Workbench Help delivers the first query and opens its exact citation',
  { skip: !process.env.AIRK_HELP_TEST_ENTER_URL || !browserAvailable }, async () => {
    const entry = new URL(process.env.AIRK_HELP_TEST_ENTER_URL);
    assert.equal(entry.hostname, '127.0.0.1');
    await browser.call('Page.navigate', { url: entry.href });
    await browser.observed('document.querySelector(".service-help input[type=search]")');
    const origin = entry.origin;
    assert.equal(await browser.evaluate('window.location.origin'), origin);
    assert.equal(await browser.evaluate('window.location.pathname'), '/admin/spaces/service/manage/help');
    const guide = manifest.topics.find(topic => topic.id === noProject.topic);
    assert.ok(guide);
    await browser.evaluate(`{
      const input = document.querySelector(".service-help input[type=search]");
      input.value = ${JSON.stringify(noProject.question)};
      input.dispatchEvent(new Event("input", { bubbles: true }));
      input.form.requestSubmit();
    }`);
    const result = '.service-help [aria-label="Ranked guides"] ol button';
    await browser.observed(`[...document.querySelectorAll(${JSON.stringify(result)})].slice(0, 3)
      .some(button => button.textContent.trim() === ${JSON.stringify(guide.title)})`);
    await browser.evaluate(`[...document.querySelectorAll(${JSON.stringify(result)})]
      .find(button => button.textContent.trim() === ${JSON.stringify(guide.title)}).click()`);
    const section = `.service-help article [data-help-section="${noProject.anchor}"]`;
    await browser.observed(`document.querySelector(${JSON.stringify(section)})`);
    assert.equal(await browser.evaluate(`document.querySelector(${JSON.stringify(section)}).textContent`), noProject.heading);
    assert.ok((await browser.evaluate('document.querySelector(".service-help article").textContent')).includes(noProject.success));
    const observed = await browser.evaluate('JSON.parse(document.querySelector(".service-help details:last-child pre").textContent)');
    assert.deepEqual(observed.map(row => row.request), [{ question: noProject.question }, { topic: noProject.topic }]);
    const raw = observed.map(row => JSON.parse(row.response.envelope.result.result.content[0].text));
    assert.equal(raw[0].version, raw[1].version);
    assert.equal(raw[1].version, manifest.productVersion);
    assert.equal(raw[1].content, raw[0].documents.find(topic => topic.id === noProject.topic).text);
    assert.equal(await browser.evaluate('window.location.pathname'), '/admin/spaces/service/manage/help');
  });

test('compiled VS Code Management Help opens bundled guidance without reading the service',
  { skip: !browserAvailable }, async () => {
    const script = await readFile(new URL('../../vscode/out/workbenchHelpWebview.js', import.meta.url), 'utf8');
    const require = createRequire(new URL('../../vscode/package.json', import.meta.url));
    const { appearanceHeader } = require('./out/appearanceView.js');
    const packaged = JSON.parse(await readFile(new URL('../../vscode/out/help-manifest.json', import.meta.url), 'utf8'));
    assert.deepEqual(packaged, manifest);
    await browser.evaluate('window.unmountHelp?.();document.body.replaceChildren(Object.assign(document.createElement("main"), {id:"help"}));');
    const header = appearanceHeader('fixture');
    const [markup, init] = header.split('<script nonce="fixture">');
    await browser.evaluate(`window.helpPosts = [];
      document.body.insertAdjacentHTML('afterbegin', ${JSON.stringify(markup)});
      window.acquireVsCodeApi = () => ({ postMessage(message) { window.helpPosts.push(message); } });
      ${init.replace('</script>', '')}
      ${script}`);
    await browser.observed('window.helpPosts.includes("ready")');
    await browser.evaluate(`window.dispatchEvent(new MessageEvent("message", {data: {type:"manifest", manifest:${JSON.stringify(packaged)}}}));`);
    const expected = packaged.topics.find(topic => topic.id === noProject.topic);
    assert.ok(expected);
    await browser.observed('document.querySelector(".bundled-help input[type=search]")');
    await browser.evaluate(`{
      const input = document.querySelector(".bundled-help input[type=search]");
      input.value = ${JSON.stringify(noProject.question)};
      input.dispatchEvent(new Event("input",{bubbles:true}));
    }`);
    const matching = `[...document.querySelectorAll(".bundled-help li button")].find(button => button.textContent.trim() === ${JSON.stringify(expected.title)})`;
    await browser.observed(matching);
    await browser.evaluate(`${matching}.click()`);
    const section = `.bundled-help article [data-help-section="${noProject.anchor}"]`;
    await browser.observed(`document.querySelector(${JSON.stringify(section)})`);
    assert.equal(await browser.evaluate(`document.querySelector(${JSON.stringify(section)}).textContent`), noProject.heading);
    assert.ok((await browser.evaluate('document.querySelector(".bundled-help article").textContent')).includes(noProject.success));
    assert.deepEqual(await browser.evaluate('window.helpPosts'), [{ type: 'appearance.ready' }, 'ready']);
  });
