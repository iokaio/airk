// SPDX-License-Identifier: Apache-2.0
// Full Management shell over a disposable native bridge with synthetic read replies.
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { browserAvailable, browserHarness } from '../../ui/test/browserHarness.mjs';
import { startAdminReviewFixture } from './componentReviewFixture.mjs';

const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
const root = fileURLToPath(new URL('../', import.meta.url));
const index = 'idx_' + '23'.repeat(16);
const project = 'prj_' + '34'.repeat(16);
const namespace = '12'.repeat(16);
const scope = '56'.repeat(32);
const binding = '78'.repeat(32);
const source = 'src_' + '45'.repeat(16);
const contentHash = '67'.repeat(32);
const file = 'src/session.ts';
const checkFile = 'tests/session.test.ts';
const documentPath = 'guides/session.md';
const catalog = {
  projects: [{ kind: 'project', value: { id: project, name: 'Coastal Atlas' } }],
  indexes: [{ kind: 'index', value: { id: index, name: 'Coastal Atlas sources', source_import: 'complete',
    backing: { binding, root: 'C:/Projects/Coastal Atlas' } } }],
  memberships: [{ kind: 'membership', value: { project_id: project, index_id: index, scope: [{ source_root_id: source }] } }],
};

function nativeBridge() {
  const success = (operation, result) => ({ kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', operation, ok: true, result } });
  const publication = { collection: 'atlas', token: 'airk-r1:' + '11'.repeat(16) + ':1:' + '22'.repeat(32) };
  const selection = { owner: 'admin', scope_identity: scope, catalog_revision: 3 };
  const scope_observation = { selection, members: [{ index_id: index }] };
  const citation = { path: file, start_line: 12, end_line: 15, content_hash: contentHash };
  const evidence = { hits: [{ citation: { ...citation, path: checkFile, start_line: 3 }, text: 'refreshSession()' }] };
  return async (operation, request) => {
    if (operation === 'catalog.page') return success(operation, {
      status: 'catalog_page', page: { namespace, revision: 3, continuation: null, items: catalog[request.catalog_page.request.kind] ?? [] },
    });
    if (operation === 'search.select_scope') return success(operation, {
      status: 'admin_scope_granted', catalog_revision: 3, scope_identity: scope,
    });
    if (operation === 'service.health') return success(operation, {
      status: 'health', observation: { instance: '12'.repeat(16), version: '1.9.0' },
    });
    if (operation === 'indexes.list') return success(operation, { status: 'projects', page: { revision: 1, after: null, projects: [] } });
    if (operation !== 'search.call') return success(operation, {});
    const { tool, arguments: args } = request.tools_call;
    if (window.holdNextRead) {
      window.holdNextRead = false;
      await new Promise(resolve => { window.completeRead = resolve; });
    }
    if (window.refuseNextRead) {
      window.refuseNextRead = false;
      return { kind: 'failed', status: 503, envelope: { schema: 'airk-admin/1', operation, ok: false,
        error: { class: 'unavailable', code: 'fixture_read_unavailable', retryable: true } } };
    }
    const defaultResult = { scope_observation, publication, extra_fixture_evidence: { preserved: true } };
    const facts = (path, name, signature, line) => ({
      files: [{ path, content_hash: contentHash }],
      items: [{ file: 0, kind: 'definition', lines: [line, line], name, signature }],
    });
    if (tool === 'file_info') {
      const savedFile = { ...defaultResult, indexed_lines: 32, source_bytes: 1280,
        content_hash: contentHash, source: { root: 'C:/Projects/Coastal Atlas', relative_path: args.path } };
      return success(operation, { status: 'tool_result', result: { structuredContent: {
        ...defaultResult, schema: 'airk.combined-read/1', selection: { selection, index_ids: [index], project_ids: [project] },
        publication_vector: { authority: '89'.repeat(32), members: [{ index_id: index, state: 'published', publication }] },
        members: [{ index_id: index, outcome: 'complete', result: { content: [], structuredContent: savedFile } }],
      } } });
    }
    const readings = {
      search: () => ({ hits: args.query === 'absent phrase' ? [] : [{ citation, text: 'The session refreshes once after credentials change.' }],
        freshness: { state: 'idle', live_source_verified: true, observed_unix_ms: 1796659200000 },
        coverage: { state: args.query === 'session refresh' ? 'partial' : 'complete' },
        ...(args.query === 'session refresh' && {
          truncated: true, stop: { reason: 'count_limit' }, completeness: ['partial'],
          warnings: ['Some indexed passages are outside this page.'],
          assessment: { state: 'unverified' },
        }) }),
      code_facts: () => facts(file, 'refreshSession', 'function refreshSession()', 12),
      symbols: () => facts(args.path_prefix ?? file, 'refreshSession', 'function refreshSession()', 12),
      outline: () => facts(file, 'refreshSession', 'function refreshSession()', 12),
      document_facts: () => facts(documentPath, 'Session cancellation', 'Cancel an expired session before reopening it.', 4),
      references: () => ({ evidence: args.name === 'NoMatches' ? { hits: [] } : evidence }),
      list_files: () => ({ paths: [checkFile] }),
    };
    const reading = readings[tool];
    if (!reading) throw new Error('Unexpected fixture read ' + tool);
    return success(operation, { status: 'tool_result', result: { structuredContent: { ...defaultResult, ...reading() } } });
  };
}

const bundle = await build({
  absWorkingDir: root, write: false, bundle: true, format: 'iife', platform: 'browser',
  jsx: 'automatic', jsxImportSource: 'preact',
  stdin: { resolveDir: root, sourcefile: 'admin-context-test.tsx', contents: `
    import { h, render } from 'preact';
    import { App } from './src/app';
    import { adoptNativeSession } from './src/session';
    import { bindAppearanceControl, browserAppearancePreference } from '../ui/src/appearance';
    import { createNativeSessionLifetime } from '../ui/src/nativeSessionLifetime';

    const makeBridge = ${nativeBridge.toString()};
    const input = ${JSON.stringify({ index, project, namespace, scope, contentHash, file, checkFile, documentPath, catalog })};
    const { index, project, namespace, scope, contentHash, file, checkFile, documentPath, catalog } = input;
    const globalDocument = window.document;
    const call = makeBridge();
    window.openFixtureConnection = () => adoptNativeSession(createNativeSessionLifetime({
      kind: 'native', serviceInstance: '12'.repeat(16), isCurrent: () => true, call, close: async () => {},
    }));
    bindAppearanceControl(globalDocument.body, browserAppearancePreference(window));
    render(h(App, { initialGate: { kind: 'none' } }), globalDocument.getElementById('app'));
  ` },
});

test('generic Management keeps its actual navigation in scoped Search, Review and Evidence states',
  { skip: !browserAvailable, timeout: 120_000 }, async t => {
    const browser = await browserHarness();
    let fixture;
    try {
      fixture = await startAdminReviewFixture(browser);
      await browser.evaluate(bundle.outputFiles[0].text);
      const evaluate = script => browser.evaluate(script);
      const main = 'document.querySelector("main")';
      const visible = selector => '[...document.querySelectorAll(' + JSON.stringify(selector) + ')].find(node => node.getClientRects().length > 0)';
      const nav = label => 'document.querySelector(' + JSON.stringify('#console-navigation button[aria-label="' + label + '"]') + ')';
      const action = text => '[...document.querySelectorAll("button")].find(node => node.getClientRects().length && node.textContent.trim() === ' + JSON.stringify(text) + ')';
      const seen = text => browser.observed(main + '?.innerText.includes(' + JSON.stringify(text) + ')');
      const select = async label => {
        await evaluate(nav(label) + '.click()');
        await browser.observed(nav(label) + '?.getAttribute("aria-current") === "page"');
      };
      const field = async (label, value) => {
        await evaluate(`(() => {
          const target = [...document.querySelectorAll('form label')].find(node => node.getClientRects().length &&
            node.textContent.trim().startsWith(${JSON.stringify(label)})).querySelector('input, textarea');
          target.value = ${JSON.stringify(value)};
          target.dispatchEvent(new Event('input', { bubbles: true }));
        })()`);
      };
      const capture = async (scene, focus) => {
        assert.equal(await evaluate('!!' + visible('header.wk-title-bar')), true);
        assert.equal(await evaluate('!!' + visible('#console-navigation')), true);
        assert.equal(await evaluate(nav('Overview') + '.disabled'), false);
        const selected = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
        if (!directory || selected && !selected.includes(scene)) return;
        if (focus) await evaluate(focus + '.scrollIntoView({ block: "start" })');
        const images = await captureFixturePage(browser, { origin: fixture.origin, directory, scene });
        if (focus) await evaluate(main + '.scrollTop = 0');
        images.forEach(path => t.diagnostic(path));
      };
      const apply = async () => {
        await evaluate(`(() => {
          const summary = [...document.querySelectorAll('main summary')].find(node => node.textContent === 'Choose sources');
          if (!summary.parentElement.open) summary.click();
        })()`);
        await seen('Coastal Atlas');
        await evaluate(`(() => {
          const label = [...document.querySelectorAll('fieldset label')].find(node => node.textContent === 'Coastal Atlas');
          const choice = label.querySelector('input');
          if (!choice.checked) choice.click();
        })()`);
        await browser.observed(action('Use selected sources') + '?.disabled === false');
        await evaluate(action('Use selected sources') + '.click()');
        await seen('Applied scope: Coastal Atlas');
      };
      const submit = async () => {
        const button = visible('main form button[type="submit"]');
        await browser.observed(button + '?.disabled === false');
        await evaluate(button + '.click()');
      };
      const hold = async () => {
        await evaluate('window.completeRead = null; window.holdNextRead = true;');
        await submit();
        await browser.observed('typeof window.completeRead === "function"');
      };
      const release = () => evaluate('window.completeRead()');
      const showDetails = async (selector, scene, focus) => {
        const details = visible(selector + ' .airk-technical-details');
        assert.equal(await evaluate(details + '.open'), false);
        await evaluate(details + '.querySelector("summary").click()');
        await browser.observed(details + '?.open');
        await capture(scene, focus);
        await evaluate(details + '.querySelector("summary").click()');
      };

      await seen('Open AIRK Management');
      await capture('bridge-session-not-connected');
      await evaluate('window.openFixtureConnection(); void 0');
      await browser.observed(nav('Search') + '?.disabled === false');
      await select('Search');
      await seen('Choose named sources');
      await capture('bridge-search-choose-sources');
      await apply();
      await seen('Search the selected sources');
      await capture('bridge-search-ready');
      await field('Query', 'session refresh');
      await hold();
      await seen('Searching…');
      await capture('bridge-search-loading');
      await release();
      await seen('Partly searched (result limit reached)');
      await capture('bridge-search-partial');
      await showDetails('[aria-label="Search results"]', 'bridge-search-technical-details', visible('[aria-label="Search results"]'));
      await evaluate(action('Evidence tools') + '.click()');
      await browser.observed('!!' + visible('[aria-label="Evidence tools hub"]'));
      await capture('bridge-evidence-tool-list');
      await evaluate(action('Query') + '.click()');
      await field('Query', 'absent phrase');
      await submit();
      await seen('No matches in the files searched.');
      await capture('bridge-search-empty');
      await field('Query', 'credentials change');
      await submit();
      await seen('The session refreshes once after credentials change.');
      await capture('bridge-search-success');
      await evaluate('window.location.hash = "#code/symbols"');
      await browser.observed(nav('Code') + '?.getAttribute("aria-current") === "page"');
      const previousRead = '[...document.querySelectorAll("main summary")].find(node => node.textContent === "Previous source read")';
      await browser.observed('!!' + previousRead);
      assert.equal(await evaluate(previousRead + '.parentElement.open'), false);
      await evaluate(previousRead + '.click()');
      await seen('Results for credentials change');
      await evaluate(action('Query') + '.click()');
      await evaluate('window.refuseNextRead = true');
      await submit();
      await browser.observed('!!' + visible('main [role="alert"]'));
      await capture('bridge-search-error');
      await apply();

      const tools = [
        ['code/symbols', 'Code', 'Identifier or symbol name', 'refreshSession', '1 result shown.'],
        ['code/references', 'Code', 'Identifier or symbol name', 'NoMatches', 'No text references matched in the files searched.'],
        ['code/outline', 'Code', 'Indexed relative source path', file, '1 result shown.'],
        ['docs/facts', 'Documents', 'Text contains', 'cancellation', '1 result shown.'],
        ['evidence/inspector', 'Evidence', 'Indexed relative source path', file, '32 indexed lines'],
        ['evidence/checker', 'Evidence', 'Report or citations', file + ':12', 'Unchecked'],
        ['review/changes', 'Review', 'Changed paths or patch', [file, checkFile].join('\n'), 'Showing 1–2 of 2 supplied files.'],
        ['review/impact', 'Review', 'Changed paths or patch', [file, checkFile].join('\n'), 'Candidate'],
        ['review/tests', 'Review', 'Changed paths or patch', [file, checkFile].join('\n'), 'Not run'],
      ];
      for (const [route, group, label, input, outcome] of tools) {
        await t.test(route + ' stays in the selected destination', async () => {
          const scene = 'bridge-' + route.replace('/', '-');
          const review = group === 'Review';
          const result = '[aria-label="' + (review ? 'Review results' : 'Guided evidence results') + '"]';
          await evaluate('window.location.hash = ' + JSON.stringify('#' + route));
          await browser.observed(nav(group) + '?.getAttribute("aria-current") === "page"');
          await browser.observed('!!' + visible('main form button[type="submit"]'));
          if (review) assert.equal(await evaluate('!!' + visible('.admin-review [role="alert"]')), false);
          assert.equal(await evaluate('!!' + previousRead), false);
          await capture(scene + '-ready');
          await field(label, input);
          await hold();
          await seen(review ? 'Reviewing the selected files' : 'Reading indexed evidence');
          const whileReading = await evaluate(main + '.innerText');
          assert.match(whileReading, /Applied scope: Coastal Atlas/);
          assert.doesNotMatch(whileReading, /Choose and apply (?:sources|an index)/);
          await capture(scene + '-loading');
          await release();
          await browser.observed(visible(result) + '?.innerText.includes(' + JSON.stringify(outcome) + ')');
          await capture(scene + (route === 'code/references' ? '-empty' : '-success'));
          await showDetails(result, scene + '-technical-details');
          if (review) {
            await field(label, file);
            await seen('Showing an earlier review');
            await capture(scene + '-earlier-result');
            await field(label, input);
          }
          if (route === 'code/references') {
            await field(label, 'refreshSession');
            await submit();
            await browser.observed(visible(result) + '?.innerText.includes("1 result shown.")');
            await capture(scene + '-success');
          }
          if (route === 'evidence/checker') {
            const editor = await evaluate(`(() => {
              const label = ${visible('.airk-citation-editor')};
              const area = label.querySelector('textarea').getBoundingClientRect();
              return [label.firstElementChild.getBoundingClientRect().bottom <= area.top,
                area.width / label.closest('form').getBoundingClientRect().width, label.querySelector('code').textContent];
            })()`);
            assert.equal(editor[0], true);
            assert.ok(editor[1] >= 0.95);
            assert.equal(editor[2], 'guides/tides.md:12');
          }
          await evaluate('window.refuseNextRead = true');
          await submit();
          await browser.observed('!!' + visible('main [role="alert"]'));
          await capture(scene + '-error', visible('main [role="alert"]'));
          await apply();
        });
      }

      await select('Overview');
      await seen('The service is running');
      await evaluate(action('Close connection') + '.click()');
      await seen('You signed out');
      await capture('bridge-session-signed-out');
      await select('Help');
      assert.equal(await evaluate('!!document.querySelector(".airk-technical-details")'), false);
      await select('Overview');
      await seen('You signed out');
    } finally {
      try { await browser.close(); } finally { await fixture?.close(); }
    }
  });
