// SPDX-License-Identifier: Apache-2.0
// Serve the production Browser Admin bundle against a disposable loopback fixture.
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';
import { browserSkip, browserHarness } from '../../ui/test/browserHarness.mjs';
import { captureFixturePage } from '../../../scripts/ui-review/capture-fixture.mjs';
import { person } from './person.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const [script, style] = await Promise.all([
  build({ absWorkingDir: root, entryPoints: ['src/main.tsx'], bundle: true, write: false,
    platform: 'browser', format: 'esm', jsx: 'automatic', jsxImportSource: 'preact' }),
  build({ absWorkingDir: root, entryPoints: ['src/browser.css'], bundle: true, write: false }),
]).then(results => results.map(result => result.outputFiles[0].contents));
const digest = bytes => 'sha256-' + createHash('sha256').update(bytes).digest('base64');
const html = (await readFile(new URL('../src/index.html', import.meta.url), 'utf8'))
  .replace('{{APP_CSS}}', '/admin/assets/fixture.css').replace('{{APP_CSS_SRI}}', digest(style))
  .replace('{{APP_JS}}', '/admin/assets/fixture.js').replace('{{APP_JS_SRI}}', digest(script));

const serviceRoot = '/admin/spaces/service/manage/';
const route = serviceRoot + 'overview';
const project = 'prj_' + '62'.repeat(16);
const namespace = '31'.repeat(16);
const binding = 'a6'.repeat(32);
const nextBinding = 'b7'.repeat(32);
const cursor = 'd2'.repeat(32);
const secondPage = Promise.withResolvers();
const vectorSample = Promise.withResolvers();
const indexId = 'idx_' + '54'.repeat(16);
const folder = 'C:/Projects/Coastal Atlas';
const health = { status: 'health', observation: { instance: '21'.repeat(16), version: '1.9.0' } };
const error = { class: 'unavailable', code: 'service_health_unavailable', retryable: false };
const usageError = { class: 'unavailable', code: 'usage_read_failed', retryable: true, retry_after_ms: 4000 };
const csv = 'calls,folder\r\n18,"Coastal Atlas"\r\n';
const usage = {
  status: 'partial',
  report: { start_unix_ms: 1796256000000, end_unix_ms_exclusive: 1796860800000, calls: 18,
    operations: { search: { calls: 18, successful: 17, failed: 1 } }, clients: { codex: 18 }, outside_scope_or_window: 2,
    eligible_evidence_calls: 17, missing_baseline_calls: 1, mismatched_baseline_calls: 0, excluded_from_estimation_calls: 1,
    provider_token_usage_observed: false },
  health: { complete_history: false, dropped_observations: 1, retained_days: 6 },
  future_native: { preserved: ['a new public field'] },
};

const supplemental = [{
  day: Date.UTC(2026, 11, 8) / 86_400_000,
  summaries: [
    {
      stratum: { client: 'codex', content_kind: 'code', provenance: 'client_reported',
        baseline_kind: 'observed_alternative', session_model_revision_sha256: 'a'.repeat(64) },
      measurements: 1, context_pairs: 1, returned_utf8_bytes: '400', baseline_utf8_bytes: '80',
      sessions: { sessions: 1, requests: '2', input_measured_sessions: 1, input_tokens: '120',
        output_measured_sessions: 1, output_tokens: '12' },
    },
    {
      stratum: { client: 'claude_code', content_kind: 'markdown', provenance: 'user_supplied' },
      measurements: 1, sessions: { sessions: 2, requests: '3', input_measured_sessions: 1, input_tokens: '60',
        output_measured_sessions: 0, output_tokens: '0' },
    },
  ],
}];

test('Overview keeps observed states and full public replies in the real Browser Admin shell',
  { skip: browserSkip, timeout: 60_000 }, async t => {
    let populated = false;
    let vector = false;
    let service = 'startup';
    const startup = Promise.withResolvers();
    let usageMode = 'ready';
    const delayedUsage = Promise.withResolvers();
    let settleHealth;
    const waiting = new Promise(resolve => { settleHealth = resolve; });
    const requests = [];
    const server = createServer(async (request, response) => {
      if ([route, serviceRoot + 'usage', serviceRoot + 'search', serviceRoot + 'help', serviceRoot + 'missing'].includes(new URL(request.url, 'http://127.0.0.1').pathname)) return response.writeHead(200, { 'Content-Type': 'text/html' }).end(html);
      if (request.url === '/admin/assets/fixture.js') return response.writeHead(200, { 'Content-Type': 'text/javascript' }).end(script);
      if (request.url === '/admin/assets/fixture.css') return response.writeHead(200, { 'Content-Type': 'text/css' }).end(style);
      const prefix = '/admin/api/v1/call/';
      if (!request.url.startsWith(prefix)) return response.writeHead(404).end();
      const operation = request.url.slice(prefix.length);
      const chunks = [];
      for await (const chunk of request) chunks.push(chunk);
      const input = JSON.parse(Buffer.concat(chunks).toString());
      requests.push({ operation, input });
      let result;
      if (operation === 'service.health') {
        if (service === 'startup') await startup.promise;
        if (service === 'unreachable') return response.writeHead(503).end();
        if (service === 'expired') {
          return response.writeHead(401, { 'Content-Type': 'application/json' })
            .end(JSON.stringify({ schema: 'airk-admin/1', operation, ok: false,
              error: { class: 'unauthenticated', code: 'admin_session_invalid', retryable: false } }));
        }
        if (service === 'waiting') {
          await waiting;
          return response.writeHead(503, { 'Content-Type': 'application/json' })
            .end(JSON.stringify({ schema: 'airk-admin/1', operation, ok: false, error }));
        }
        result = health;
      } else if (operation === 'indexes.list') {
        if (input.projects.after === cursor) {
          await secondPage.promise;
          result = { status: 'projects', page: { revision: 1, after: null, projects: [
            { registration: { binding: nextBinding, root: 'C:/Projects/Tide Almanac', collection: 'Tide Almanac' }, paused: true },
          ] } };
        } else result = { status: 'projects', page: { revision: 1, after: populated ? cursor : null, projects: populated
          ? [{ registration: { binding, root: folder, collection: 'coastal-atlas' }, paused: false }] : [] } };
      } else if (operation === 'catalog.page') {
        const kind = input.catalog_page.request.kind;
        const items = !populated ? [] : kind === 'projects'
          ? [{ kind: 'project', value: { id: project, name: 'Coastal Atlas workspace' } }]
          : kind === 'memberships' ? [{ kind: 'membership', value: { project_id: project, index_id: indexId } }]
          : [{ kind: 'index', value: { id: indexId, name: 'Coastal Atlas', backing: { binding, root: folder } } }];
        result = { status: 'catalog_page', page: { namespace, revision: 1, continuation: null, items } };
      } else if (operation === 'indexes.progress') {
        if (vector) await vectorSample.promise;
        result = { status: 'progress', project: binding, project_paused: false, queued_jobs: [],
          observation: vector ? { job: { kind: 'vectors', state: 'running' }, progress: { phase: 'preparing',
            completed_semantic_units: 480, committed_changes: 0, captured_files: 0 } } : null,
          ...(vector ? { vector_counts: { vector_completed_files: 9, vector_selected_files: 32 } } : {}) };
      } else if (operation === 'usage.document') {
        const read = input.usage_document.read;
        if (read === 'policy') {
          result = { status: 'usage_document', document: { mode: 'aggregates_only', aggregate_retention_days: 90,
            diagnostic_retention_hours: 24, max_collection_bytes: 1048576, max_data_root_bytes: 2097152 } };
        } else if (read.settings) {
          result = { status: 'usage_document', document: read.settings.view === 'roots'
            ? { primary_root: folder, configured: { archive: folder + '/Archive' }, indexed: {}, generation: 0, pending_index: false }
            : { policy: { exclusions: [{ suffix: '.generated' }], inclusions: [{ path: 'reference.md' }] }, pending_reindex: true } };
        } else if (read.report?.format === 'csv') {
          result = { status: 'usage_document', document: csv };
        } else if (usageMode === 'waiting') {
          await delayedUsage.promise;
          return response.writeHead(503, { 'Content-Type': 'application/json' })
            .end(JSON.stringify({ schema: 'airk-admin/1', operation, ok: false, error: usageError }));
        } else {
          const document = usageMode === 'ready' ? usage : usageMode.startsWith('additional') ? {
            ...usage, supplemental,
            health: { ...usage.health, complete_history: usageMode === 'additional' },
          } : {
            status: usageMode,
            report: {
              start_unix_ms: usage.report.start_unix_ms,
              end_unix_ms_exclusive: usage.report.end_unix_ms_exclusive,
              calls: 0, operations: {}, clients: {},
            },
            health: { complete_history: true },
          };
          result = { status: 'usage_document', document };
        }
      } else if (operation === 'service.workers') {
        result = { status: 'workers', observations: input.workers.projects.map(project => ({
          project, identity: null, automatic_start_blocked: false, restarting: false,
        })) };
      } else {
        return response.writeHead(404).end();
      }
      return response.writeHead(200, { 'Content-Type': 'application/json' })
        .end(JSON.stringify({ schema: 'airk-admin/1', operation, ok: true, result }));
    });
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    const origin = 'http://127.0.0.1:' + server.address().port;
    let browser;
    try {
      browser = await browserHarness();
      const seen = value => browser.observed('document.querySelector(".admin-overview")?.innerText.includes(' + JSON.stringify(value) + ')');
      const button = label => '[...document.querySelectorAll(".admin-overview button")].find(button => button.textContent.trim() === ' + JSON.stringify(label) + ')';
      const user = person(browser);
      const click = label => user.press(button(label));
      await browser.call('Page.navigate', { url: origin + route });
      const capture = async (scene, focus) => {
        const directory = process.env.AIRK_UI_REVIEW_DIRECTORY;
        const selected = process.env.AIRK_UI_REVIEW_SCENES?.split(',');
        if (!directory || selected && !selected.includes(scene)) return;
        if (focus) await browser.evaluate(focus + '.scrollIntoView({ block: "start" })');
        const paths = await captureFixturePage(browser, { origin, directory, scene });
        if (focus) await browser.evaluate('document.querySelector("main").scrollTop = 0');
        assert.equal(paths.length, 4);
        paths.forEach(path => t.diagnostic(path));
      };
      const navigation = id => 'document.querySelector(' + JSON.stringify('#console-navigation button[aria-label="' + id + '"]') + ')';
      await t.test('startup keeps Overview and Help in the rail while checking the session', async () => {
        await browser.observed('document.querySelector(".admin-session-gate h1")?.textContent === "Opening AIRK Management"');
        assert.equal(await browser.evaluate(navigation('Overview') + '.disabled'), false);
        assert.equal(await browser.evaluate(navigation('Help') + '.disabled'), false);
        assert.equal(await browser.evaluate(navigation('Indexes and sources') + '.disabled'), true);
        try { await capture('session-opening'); }
        finally {
          service = 'healthy';
          startup.resolve();
        }
      });
      await t.test('empty index list follows a successful observation', async () => {
        await seen('No registered indexes');
        await seen('The service is running');
        assert.ok(requests.some(row => row.operation === 'indexes.list' && row.input.projects.after === null));
        assert.equal(await browser.evaluate('document.body.innerText.includes("Add an index to follow its activity.")'), true);
        assert.equal(await browser.evaluate('!!' + button('Open Indexes and sources')), false);
        assert.equal(await browser.evaluate(button('Add a folder') + '.classList.contains("secondary")'), false);
        assert.equal(await browser.evaluate(button('Refresh') + '.classList.contains("secondary")'), true);
        await capture('overview-empty');
      });
      await t.test('named folders replace binding fields', async () => {
        populated = true;
        await click('Refresh');
        await seen('Coastal Atlas');
        await seen('No job is running or waiting');
        const content = await browser.evaluate('document.querySelector(".admin-overview").innerText');
        assert.ok(content.includes(folder));
        assert.ok(!content.includes(binding) && !content.includes(indexId));
        await capture('overview-ready');
      });
      await t.test('Load more keeps the selected folder while page two is held, then appends it', async () => {
        const selection = 'document.querySelector(".admin-overview select")';
        await click('Load more indexes');
        await seen('Checking indexes');
        try {
          assert.equal(await browser.evaluate(selection + '.value'), binding);
          assert.equal(await browser.evaluate(selection + '.options.length'), 1);
          const read = requests.find(row => row.operation === 'indexes.list' && row.input.projects.after === cursor);
          assert.equal(read?.input.projects.revision, 1);
        } finally { secondPage.resolve(); }
        await seen('Tide Almanac');
        assert.deepEqual(await browser.evaluate('[...' + selection + '.options].map(option => option.value)'), [binding, nextBinding]);
        assert.equal(await browser.evaluate(selection + '.value'), binding);
        await capture('overview-paged');
      });
      await t.test('a held vector progress read gives way to counts and keeps semantic units in Details', async () => {
        vector = true;
        await user.press(button('Check progress'));
        try {
          await seen('Reading progress…');
          assert.equal(await browser.evaluate('document.querySelector(".progress-panel").innerText.includes("Vectors:")'), false);
        } finally { vectorSample.resolve(); }
        await seen('Vectors: 9 of 32 files');
        const summary = 'document.querySelector(".progress-panel")';
        assert.equal(await browser.evaluate(summary + '.innerText.includes("0 of 0 captured files")'), false);
        assert.equal(await browser.evaluate(summary + '.innerText.includes("Semantic units")'), false);
        await capture('index-vectors');
        await user.press('[...document.querySelectorAll(".progress-panel summary")].find(node => node.textContent === "Progress details")');
        await seen('Semantic units: 480');
        vector = false;
      });
      await t.test('service recheck retains the prior dated observation', async () => {
        service = 'waiting';
        await click('Refresh');
        await seen('Checking the service');
        await seen('Last seen running');
        assert.equal(await browser.evaluate(button('Refresh') + '.disabled'), true);
        await capture('overview-checking');
      });
      await t.test('failure is announced without the raw error identifier', async () => {
        settleHealth();
        await browser.observed('!!document.querySelector(".admin-overview [role=alert]")');
        await seen('Couldn’t check whether the service is running.');
        assert.equal(await browser.evaluate('document.querySelector(".admin-overview [role=alert]").innerText.includes("original request")'), false);
        assert.equal(await browser.evaluate('document.querySelector(".admin-overview").innerText.includes(' + JSON.stringify(error.code) + ')'), false);
        assert.equal(await browser.evaluate(button('Refresh') + '.disabled'), false);
        assert.equal(await browser.evaluate(navigation('Open Workbench') + '.disabled'), false);
        await capture('overview-service-unavailable');
      });
      await t.test('Details start closed and preserve the whole public response', async () => {
        const disclosure = 'document.querySelector(".admin-overview .airk-technical-details")';
        await browser.observed(disclosure);
        assert.equal(await browser.evaluate(disclosure + '.open'), false);
        assert.equal(await browser.evaluate(disclosure + '.querySelector("summary").textContent'), 'Details');
        await browser.evaluate(disclosure + '.querySelector("summary").click()');
        const record = await browser.evaluate('JSON.parse(' + disclosure + '.querySelector("pre").textContent)');
        assert.equal(record.input, 'health');
        assert.deepEqual(record.output.envelope.error, error);
        assert.equal(record.output.status, 503);
        await browser.evaluate('Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async () => { throw new Error("clipboard blocked"); } } })');
        await user.press('[...' + disclosure + '.querySelectorAll("button")].find(node => node.textContent === "Copy JSON")');
        await user.see(disclosure + '.innerText.includes("Use your copy shortcut on the selected text.")');
        assert.deepEqual(await browser.evaluate('JSON.parse(window.getSelection().toString())'), record);
        await capture('overview-service-technical-details');
      });
      await t.test('Only Service and recovery offers worker checks and sends the chosen worker bindings', async () => {
        const disclosure = '[...document.querySelectorAll("main summary")].find(node => node.textContent === "Check index workers")';
        assert.equal(await browser.evaluate('Boolean(' + disclosure + ')'), false);
        const reads = () => requests.filter(row => row.operation === 'service.workers').map(row => row.input);
        assert.deepEqual(reads(), []);
        service = 'healthy';
        await user.press(navigation('Service and recovery'));
        await user.press(disclosure);
        const control = label => '[...document.querySelectorAll("main button")].find(node => node.textContent === ' + JSON.stringify(label) + ')';
        await user.press('[...document.querySelectorAll("main label")].find(node => node.textContent.includes("Coastal Atlas") && node.querySelector("input[type=checkbox]"))');
        await user.press(control('Check index workers'));
        await user.see('document.querySelector("main").innerText.includes("No worker observed")');
        assert.deepEqual(reads(), [{ workers: { projects: [binding] } }]);
        await user.press(control('Select all shown'));
        await user.press(control('Check index workers'));
        await user.see('document.querySelectorAll("table[aria-label=\'Observed workers\'] tbody tr").length === 2');
        assert.deepEqual(reads().map(read => [...read.workers.projects].sort()), [[binding], [binding, nextBinding]]);
        await capture('service-workers');
      });

      service = 'healthy';
      await t.test('Usage shows the selected folder, period and partial recording coverage', async usageTest => {
        await browser.call('Page.navigate', { url: origin + serviceRoot + 'usage' });
        const view = 'document.querySelector(".admin-usage")';
        const seen = value => browser.observed(view + '?.innerText.includes(' + JSON.stringify(value) + ')');
        await seen('Choose an index and date range');
        await capture('usage-choose-index');
        const index = view + '.querySelector("select")';
        await browser.evaluate(`(() => { const select = ${index}; select.value = "${binding}"; select.dispatchEvent(new Event("change", { bubbles: true })); })()`);
        const show = '[...document.querySelectorAll(".admin-usage button")].find(button => button.textContent === "Show usage")';
        await browser.observed('!' + show + '.disabled');
        await browser.evaluate(show + '.click()');
        await seen('Some days or calls are missing');
        await seen('Measured activity');
        await seen('Estimated context savings');
        await seen('1 · Codex');
        await seen('Window starts (UTC)');
        await seen('Window ends before (UTC)');
        for (const instant of [usage.report.start_unix_ms, usage.report.end_unix_ms_exclusive]) {
          const formatted = await browser.evaluate('new Date(' + instant + ').toLocaleString(undefined, {timeZone:"UTC"})');
          assert.equal(await browser.evaluate(view + '.innerText.includes(' + JSON.stringify(formatted) + ')'), true);
        }
        assert.equal(await browser.evaluate(index + '.selectedOptions[0].textContent'), 'Coastal Atlas · ' + folder);
        assert.equal(await browser.evaluate(view + '.innerText.includes(' + JSON.stringify(binding) + ')'), false);
        const disclosure = '[...document.querySelectorAll(".admin-usage .airk-technical-details")].find(node => node.textContent.includes("future_native"))';
        assert.equal(await browser.evaluate(disclosure + '.open'), false);
        const retained = await browser.evaluate('JSON.parse(' + disclosure + '.querySelector("pre").textContent)');
        assert.deepEqual(retained.input, { usage_document: { project: binding, read: { report: { days: 7, format: 'json' } } } });
        assert.deepEqual(retained.output.envelope.result.document, usage);
        await browser.evaluate(disclosure + '.querySelector("summary").click()');
        await capture('usage-report-technical-details', disclosure + '.querySelector("summary")');
        await browser.evaluate(disclosure + '.querySelector("summary").click()');
        await capture('usage-partial');

        const changeTab = label => browser.evaluate(`[...document.querySelectorAll('.admin-page-tabs button')].find(node => node.textContent === ${JSON.stringify(label)}).click()`);
        await changeTab('Breakdown');
        await seen('Calls by client');
        await capture('usage-breakdown');
        await changeTab('Recording');
        await seen('Daily totals kept for');
        await capture('usage-recording');
        await changeTab('Summary');

        await browser.evaluate(`document.querySelector('.admin-usage details.panel > summary').click();
          (() => {
            const format = [...document.querySelectorAll('.admin-usage select')].find(select => [...select.options].some(option => option.value === 'csv'));
            format.value = 'csv';
            format.dispatchEvent(new Event('change', { bubbles: true }));
            Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: async value => { window.copiedReport = value; } } });
          })()`);
        await browser.evaluate('[...document.querySelectorAll(".admin-usage button")].find(button => button.textContent === "Prepare export").click()');
        await seen('CSV report ready to export');
        const exported = 'document.querySelector(".admin-usage details.panel .airk-technical-details")';
        assert.equal(await browser.evaluate(exported + '.open'), false);
        const exportPanel = 'document.querySelector(".admin-usage details.panel")';
        const exportActions = '[...' + exportPanel + '.querySelectorAll(".actions button")].map(button => button.textContent)';
        assert.deepEqual(await browser.evaluate(exportActions), ['Copy CSV', 'Download CSV']);
        await browser.evaluate('[...document.querySelectorAll(".admin-usage button")].find(button => button.textContent === "Copy CSV").click()');
        await browser.observed('typeof window.copiedReport === "string"');
        assert.equal(await browser.evaluate('window.copiedReport'), csv);
        await seen('Copied');
        await capture('usage-copied', 'document.querySelector(".admin-usage details.panel p[role=status]")');
        const copyReport = '[...document.querySelectorAll(".admin-usage button")].find(button => button.textContent === "Copy CSV")';
        await browser.evaluate('navigator.clipboard.writeText = async () => { throw new Error("clipboard blocked"); }');
        await user.press(copyReport);
        await seen('Use your copy shortcut on the selected text or download it.');
        const fallback = 'document.querySelector(\'textarea[aria-label="Report text"]\')';
        const selectedText = await browser.evaluate('[' + fallback + '.value, ' + fallback + '.selectionStart, ' + fallback + '.selectionEnd]');
        assert.deepEqual(selectedText, [csv.replaceAll('\r\n', '\n'), 0, csv.replaceAll('\r\n', '\n').length]);
        assert.equal(await browser.evaluate('[...document.querySelectorAll(".admin-usage button")].find(button => button.textContent === "Download CSV").disabled'), false);
        await capture('usage-copy-failed', 'document.querySelector(".admin-usage details.panel p[role=alert]")');

        await usageTest.test('Usage renders the selected index settings through shared Management', async () => {
          const settingsButton = '[...document.querySelectorAll(".admin-usage button")].find(button => button.textContent === "Read settings")';
          await browser.evaluate(settingsButton + '.click()');
          await seen('Source folders for Coastal Atlas');
          const facts = '[...document.querySelectorAll(".admin-usage details.panel .summary dt")].map(label => [label.textContent, label.nextElementSibling.textContent])';
          assert.deepEqual(await browser.evaluate(facts), [
            ['Primary folder', folder], ['Additional folders configured', folder + '/Archive'],
            ['Additional folders indexed', 'None'], ['Indexed version', '0'], ['Folder changes waiting to be indexed', 'No'],
          ]);
          const settingsReceipt = '[...document.querySelectorAll(".admin-usage details.panel .airk-technical-details")].at(-1)';
          assert.equal(await browser.evaluate(settingsReceipt + '.open'), false);
          assert.deepEqual(await browser.evaluate('JSON.parse(' + settingsReceipt + '.querySelector("pre").textContent).input'),
            { usage_document: { project: binding, read: { settings: { view: 'roots' } } } });
          const setting = '[...document.querySelectorAll(".admin-usage select")].find(select => [...select.options].some(option => option.value === "vector_selection"))';
          await browser.evaluate('(() => {const select = ' + setting + '; select.value = "vector_selection"; select.dispatchEvent(new Event("change", { bubbles: true }));})()');
          assert.equal(await browser.evaluate(view + '.innerText.includes("Additional folders configured")'), false);
          await browser.evaluate(settingsButton + '.click()');
          const rows = 'document.querySelector(\'.admin-usage table[aria-label="Configured matching rules"] tbody\')';
          await browser.observed(rows + '?.rows.length === 2');
          assert.deepEqual(await browser.evaluate('[...(' + rows + ').rows].map(row => [...row.cells].map(cell => cell.innerText))'), [
            ['File ending: .generated', 'Exclude from meaning-based search'],
            ['Path: reference.md', 'Include in meaning-based search'],
          ]);
          assert.equal(await browser.evaluate(index + '.value'), binding);
          assert.equal(await browser.evaluate(view + '.innerText.includes(' + JSON.stringify(binding) + ')'), false);
          await capture('usage-index-settings', rows);
        });

        await browser.evaluate('document.querySelector(".admin-usage details.panel > summary").click()');

        usageMode = 'waiting';
        await browser.evaluate(show + '.click()');
        await seen('Reading usage report');
        await seen('Showing the previous report');
        await capture('usage-report-loading');
        delayedUsage.resolve();
        await browser.observed(view + '?.querySelector("[role=alert]")');
        assert.equal(await browser.evaluate(index + '.value'), binding);
        assert.equal(await browser.evaluate(view + '.innerText.includes(' + JSON.stringify(usageError.code) + ')'), false);
        await seen('Showing the previous report');
        await capture('usage-report-read-failed');

        for (const [mode, message] of [
          ['empty', 'no calls were recorded in this window.'],
          ['disabled', 'Recording is off for this index'],
        ]) {
          usageMode = mode;
          await browser.evaluate(show + '.click()');
          await seen(message);
          await capture('usage-' + mode);
        }
      });

      await t.test('Usage lists each returned daily measurement group with the native coverage and totals', async () => {
        usageMode = 'additional';
        await browser.call('Page.navigate', { url: origin + serviceRoot + 'usage' });
        const frame = 'document.querySelector(".admin-usage")';
        const select = frame + '?.querySelector("select")';
        await browser.observed(select + '?.options.length > 1');
        await browser.evaluate(`(() => {
          const select = ${select};
          select.value = "${binding}";
          select.dispatchEvent(new Event("change", { bubbles: true }));
        })()`);
        const run = '[...document.querySelectorAll(".admin-usage button")].find(button => button.textContent === "Show usage")';
        await browser.observed(run + ' && !(' + run + ').disabled');
        await browser.evaluate(run + '.click()');
        const table = 'document.querySelector(\'[aria-label="Additional usage measurements"]\')';
        await browser.observed(table + '?.querySelectorAll("tbody tr").length === 2');
        assert.deepEqual(await browser.evaluate('[...' + table + '.tHead.rows[0].cells].map(cell => cell.textContent)'),
          ['Day (UTC)', 'Client', 'Content', 'Source', 'Measurements']);
        assert.deepEqual(await browser.evaluate(`[...${table}.tBodies[0].rows].map(row =>
          [...row.cells].slice(0, 4).map(cell => cell.textContent))`),
          [['2026-12-08', 'Codex', 'Code', 'Client report'], ['2026-12-08', 'Claude Code', 'Markdown', 'User supplied']]);
        const data = table + '.tBodies[0].rows';
        const metrics = row => browser.evaluate(`[...${data}[${row}].cells[4].querySelectorAll(":scope > div > div")].map(node => node.textContent)`);
        assert.deepEqual(await metrics(0), [
          '1 measurement', 'Versus an observed alternative', 'Returned context: 400 bytes · Baseline: 80 bytes',
          'Supplied sessions: 1 · Client requests: 2', 'Input tokens: 120', 'Output tokens: 12',
        ]);
        assert.deepEqual(await metrics(1), [
          '1 measurement', 'Supplied sessions: 2 · Client requests: 3',
          'Input tokens: 60 (1 of 2 sessions)', 'Output tokens: Not reported',
        ]);
        assert.equal(await browser.evaluate(table + '.closest("section").querySelector("p").textContent'),
          '2 measurement groups. These measurements are reported separately from recorded AIRK calls.');
        assert.equal(await browser.evaluate(table + '.innerText.includes("' + 'a'.repeat(64) + '")'), false);
        await capture('usage-additional-measurements', table + '.closest("section")');

        usageMode = 'additional-partial';
        await browser.evaluate(run + '.click()');
        await browser.observed(frame + '?.innerText.includes("Some days or calls are missing") && ' + table);
        assert.equal(await browser.evaluate(table + '.tBodies[0].rows.length'), 2);
        const details = '[...document.querySelectorAll(".admin-usage .airk-technical-details")].find(node => node.textContent.includes("returned_utf8_bytes"))';
        assert.equal(await browser.evaluate(details + '.open'), false);
        const original = await browser.evaluate('JSON.parse(' + details + '.querySelector("pre").textContent)');
        assert.deepEqual(original.output.envelope.result.document.supplemental, supplemental);
        await capture('usage-additional-measurements-partial', table + '.closest("section")');
      });

      await t.test('Search and evidence offers an explicit Workbench project', async () => {
        await browser.call('Page.navigate', { url: origin + serviceRoot + 'search' });
        await browser.observed('document.querySelector("main h1")?.textContent === "Search and evidence"');
        await browser.observed('document.querySelector(".admin-projects")?.innerText.includes("Coastal Atlas workspace")');
        assert.equal(await browser.evaluate('document.querySelector(".admin-projects a").getAttribute("href")'), '/admin/spaces/' + project + '/workbench/search');
        await capture('search-project-selection');
      });

      await t.test('installation-wide Review hands off through a named project without requesting scope', async () => {
        await browser.call('Page.navigate', { url: origin + serviceRoot + 'search#review/changes' });
        await browser.observed('document.querySelector("main h1")?.textContent === "Review"');
        await browser.evaluate('window.beforeAdminReload = true');
        const start = requests.length;
        await browser.call('Page.reload');
        await browser.observed('!window.beforeAdminReload && document.querySelector("main h1")?.textContent === "Review"');
        await browser.observed('document.querySelector(".admin-projects")?.innerText.includes("Coastal Atlas workspace")');
        const link = await browser.evaluate('document.querySelector(".admin-projects a").getAttribute("href")');
        assert.equal(link, '/admin/spaces/' + project + '/workbench/search#review/changes');
        assert.equal(await browser.evaluate('location.hash'), '#review/changes');
        assert.deepEqual(requests.slice(start).map(row => row.operation), ['service.health', 'catalog.page']);
        assert.equal(await browser.evaluate('document.querySelector("main").innerText.includes(' + JSON.stringify(project) + ')'), false);
        await capture('review-project-selection');
      });
      await t.test('the Usage guide loads directly and stays selected through refresh', async () => {
        const guide = serviceRoot + 'help#help?guide=usage-report&library=installed';
        await browser.call('Page.navigate', { url: origin + guide });
        const content = 'document.querySelector("main").innerText';
        await user.see(content + '.includes("How do I see how much AIRK was used?")');
        assert.equal(await browser.evaluate(content + '.includes("?guide=")'), false);
        await browser.call('Page.reload');
        await user.see(content + '.includes("How do I see how much AIRK was used?")');
        assert.equal(await browser.evaluate('location.pathname + location.search + location.hash'), guide);
        await capture('help-guide');
      });

      await t.test('an unreachable service offers a retry without treating the session as expired', async () => {
        service = 'unreachable';
        const start = requests.length;
        await browser.call('Page.navigate', { url: origin + route });
        await browser.observed('document.querySelector(".admin-session-gate h1")?.textContent === "Cannot reach AIRK Service"');
        assert.deepEqual(requests.slice(start).map(({ operation }) => operation), ['service.health']);
        assert.equal(await browser.evaluate(navigation('Help') + '.disabled'), false);
        assert.equal(await browser.evaluate(navigation('Indexes and sources') + '.disabled'), true);
        await capture('session-service-unreachable');
        service = 'healthy';
        await browser.evaluate('[...document.querySelectorAll(".admin-session-gate button")].find(button => button.textContent === "Check again").click()');
        await browser.observed('document.querySelector(".admin-overview")?.innerText.includes("The service is running")');
        assert.equal(await browser.evaluate('location.pathname'), route);
        await user.see('[...document.querySelectorAll(".overview-checklist li")].some(row => row.innerText.includes("belongs to a project") && row.querySelector("strong")?.textContent === "Done")');
      });

      await t.test('an expired session offers a local reopening instruction and offline Help', async () => {
        service = 'expired';
        const start = requests.length;
        await browser.call('Page.navigate', { url: origin + route });
        await browser.observed('document.querySelector(".admin-session-gate h1")?.textContent === "Your session expired"');
        const gate = 'document.querySelector(".admin-session-gate")';
        const help = '[...document.querySelectorAll(".admin-session-gate button")].find(node => node.textContent === "Read offline Help")';
        assert.equal(await browser.evaluate(gate + '.querySelector("code").textContent'), 'airk open');
        assert.match(await browser.evaluate(gate + '.innerText'), /AIRK: Open Management in Browser/);
        assert.equal(await browser.evaluate(help + '.textContent'), 'Read offline Help');
        assert.equal(await browser.evaluate('!!document.querySelector(".airk-technical-details")'), false);
        assert.equal(await browser.evaluate(navigation('Overview') + '.getAttribute("aria-current")'), 'page');
        assert.equal(await browser.evaluate(navigation('Help') + '.disabled'), false);
        assert.equal(await browser.evaluate(navigation('Jobs and logs') + '.disabled'), true);
        assert.deepEqual(requests.slice(start), [{ operation: 'service.health', input: 'health' }]);
        await capture('session-expired');
        await browser.evaluate(help + '.click()');
        await browser.observed('location.pathname.endsWith("/help") && !document.querySelector(".admin-session-actions")');
        assert.equal(await browser.evaluate(navigation('Help') + '.getAttribute("aria-current")'), 'page');
        assert.equal(await browser.evaluate('!!document.querySelector(".airk-technical-details")'), false);
        await capture('session-offline-help');
        await browser.evaluate(navigation('Overview') + '.click()');
        await browser.observed('location.pathname.endsWith("/overview") && !!document.querySelector(".admin-session-actions")');
        assert.deepEqual(requests.slice(start), [{ operation: 'service.health', input: 'health' }]);
      });

      await t.test('an authenticated Overview drops a refused session and offline Help returns to Overview', async () => {
        service = 'healthy';
        await browser.call('Page.navigate', { url: origin + route });
        await browser.observed('document.querySelector(".admin-overview")?.innerText.includes("The service is running")');
        service = 'expired';
        const start = requests.length;
        await click('Refresh');
        await browser.observed('document.querySelector(".admin-session-gate h1")?.textContent === "Your session expired"');
        assert.equal(await browser.evaluate('location.pathname'), route);
        assert.equal(await browser.evaluate(navigation('Overview') + '.getAttribute("aria-current")'), 'page');
        assert.equal(await browser.evaluate(navigation('Jobs and logs') + '.disabled'), true);
        await user.press('[...document.querySelectorAll(".admin-session-gate button")].find(node => node.textContent === "Read offline Help")');
        const returnToManagement = '[...document.querySelectorAll("main nav button")].find(button => button.textContent.trim() === "Management")';
        await browser.observed('location.pathname.endsWith("/help") && ' + returnToManagement);
        await browser.evaluate(returnToManagement + '.click()');
        await browser.observed('location.pathname.endsWith("/overview") && !!document.querySelector(".admin-session-gate")');
        assert.equal(requests.slice(start).filter(row => row.operation === 'service.health').length, 1);
        service = 'healthy';
      });

      await t.test('an unavailable bookmark keeps navigation and returns through Overview', async () => {
        await browser.call('Page.navigate', { url: origin + serviceRoot + 'missing' });
        await browser.observed('document.querySelector(".admin-session-gate h1")?.textContent === "Page unavailable"');
        await capture('session-invalid-page');
        service = 'healthy';
        await browser.evaluate(navigation('Overview') + '.click()');
        await seen('The service is running');
        assert.equal(await browser.evaluate(navigation('Overview') + '.getAttribute("aria-current")'), 'page');
      });

      await t.test('startup failure preserves the recovery navigation', async () => {
        const init = await browser.call('Page.addScriptToEvaluateOnNewDocument', {
          source: 'if (location.search === "?fixture-recovery") history.replaceState = () => { throw Error("fixture"); };',
        });
        try {
          await browser.call('Page.navigate', { url: origin + route + '?fixture-recovery' });
          await browser.observed('document.querySelector(".admin-session-gate h1")?.textContent === "Could not open this page"');
          assert.equal(await browser.evaluate(navigation('Help') + '.disabled'), false);
          await capture('session-startup-error');
          await browser.evaluate('[...document.querySelectorAll(".admin-session-gate button")].find(button => button.textContent === "Check again").click()');
          await seen('The service is running');
        } finally {
          await browser.call('Page.removeScriptToEvaluateOnNewDocument', { identifier: init.identifier });
        }
      });
    } finally {
      startup.resolve();
      settleHealth();
      delayedUsage.resolve();
      try { await browser?.close(); } finally {
        server.closeAllConnections();
        await new Promise(resolve => server.close(resolve));
      }
    }
  });
