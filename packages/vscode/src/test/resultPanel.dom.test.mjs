// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import Module, { createRequire } from 'node:module';
import test from 'node:test';
import { captureFixturePage } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { browserSkip, browserHarness } from '../../../ui/test/browserHarness.mjs';

const require = createRequire(import.meta.url);
const nonce = 'airk-test-result-panel';
const load = Module._load;
Module._load = (name, ...args) => name === 'vscode' ? {} : load.call(Module, name, ...args);
let resultPanelHtml;
try {
    ({ resultPanelHtml } = require('../../out/management/impact/resultPanel.js'));
} finally {
    Module._load = load;
}

test('editor result panel presents loading, empty, success, error and closed technical details',
    { skip: browserSkip }, async t => {
        const asset = await readFile(new URL('../../out/resultPanelWebview.js', import.meta.url));
        const bridge = '<script nonce="' + nonce + '">'
            + 'const posts=[];let appearance="dark";window.acquireVsCodeApi=()=>({postMessage(value){'
            + 'posts.push(value);if(value.type==="appearance.set")appearance=value.mode;'
            + 'if(value.type?.startsWith("appearance."))queueMicrotask(()=>window.postMessage({type:"appearance.state",mode:appearance},"*"));'
            + 'if(value==="result.copy")queueMicrotask(()=>window.postMessage({type:"result.copy.reply",ok:true},"*"));'
            + '}});</script>';
        const server = createServer((request, response) => {
            if (request.url === '/resultPanelWebview.js') {
                response.writeHead(200, { 'Content-Type': 'application/javascript' }).end(asset);
            } else {
                const location = request.url === '/workflow'
                    ? { surface: 'workbench', page: 'Records', heading: 'Workflow guide' }
                    : request.url === '/activity' ? { surface: 'workbench', page: 'Activity' }
                    : request.url === '/agents' ? { surface: 'management', page: 'agents' }
                    : { surface: 'management', page: 'impact' };
                const html = resultPanelHtml(nonce, '/resultPanelWebview.js', location).replace('</head>', bridge + '</head>');
                response.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' }).end(html);
            }
        });
        server.listen(0, '127.0.0.1');
        await once(server, 'listening');
        const origin = 'http://127.0.0.1:' + server.address().port;
        let browser;
        try {
            browser = await browserHarness();
            await browser.call('Page.navigate', { url: origin });
            const ready = () => browser.observed('window.posts?.includes("result.ready") || (typeof posts !== "undefined" && posts.includes("result.ready"))');
            await ready();
            const show = async state => {
                // The static rail can render before the result listener attaches on a new route.
                await ready();
                await browser.evaluate('window.postMessage(' + JSON.stringify({ type: 'result.state', state }) + ',"*")');
            };
            const observed = condition => browser.observed(condition);
            const directory = process.env.AIRK_HOST_RESULT_CAPTURES;
            const selectedScene = process.env.AIRK_HOST_RESULT_CAPTURE_SCENE;
            const capture = async scene => {
                try {
                    await browser.call('Emulation.setDeviceMetricsOverride', { width: 600, height: 800, deviceScaleFactor: 1, mobile: false });
                    const collisions = await browser.evaluate(`new Promise(done => requestAnimationFrame(() => {
                        const buttons = [...document.querySelectorAll('#result-navigation button')];
                        const rail = document.querySelector('#result-navigation').getBoundingClientRect();
                        const labels = buttons.map(button => {
                            const range = document.createRange();
                            range.selectNodeContents(button);
                            return range.getBoundingClientRect();
                        });
                        done(buttons.flatMap((button, index) => {
                            const label = labels[index];
                            const bounds = button.getBoundingClientRect();
                            const previous = buttons[index - 1]?.getBoundingClientRect();
                            return label.left < rail.left || label.right > rail.right || label.width <= 0
                                || (previous && bounds.top < previous.bottom) ? [button.textContent] : [];
                        }));
                    }))`);
                    assert.deepEqual(collisions, [], scene + ' has separate, fully visible navigation labels at 600 px');
                    assert.equal(await browser.evaluate('document.querySelector("[data-destination=main]").getBoundingClientRect().width > 0'), true);
                } finally {
                    await browser.call('Emulation.clearDeviceMetricsOverride');
                }
                if (directory && (!selectedScene || scene === selectedScene)) {
                    for (const path of await captureFixturePage(browser, { origin, directory, scene })) t.diagnostic(path);
                }
            };
            const navigation = async (section, back) => {
                await observed('document.querySelector("nav [aria-current=page]")?.textContent === ' + JSON.stringify(section));
                assert.equal(await browser.evaluate('document.querySelector("[role=toolbar] button[data-destination=main]").textContent'), back);
            };
            const title = 'Changed files';
            await navigation('Impact and activity', 'Back to Management');
            assert.equal(await browser.evaluate('document.querySelector("button[data-destination=help]").textContent'), 'Help');
            await browser.evaluate('document.querySelector("button[data-destination=help]").click()');
            await observed('posts.some(post => post.type === "result.navigate" && post.destination === "help")');
            await browser.evaluate('document.querySelector("button[data-destination=main]").click()');
            await observed('posts.some(post => post.type === "result.navigate" && post.destination === "main")');
            const pending = 'Reading indexed evidence…';
            await show({ phase: 'loading', title, pending });
            await observed('document.querySelector("#result [role=status]")?.textContent === ' + JSON.stringify(pending));
            await navigation('Impact and activity', 'Back to Management');
            await capture('editor-impact-loading');
            await show({ phase: 'empty', title, pending, status: 'No changed files were observed.' });
            await observed('document.querySelector("#result")?.innerText.includes("No changed files were observed.")');
            await capture('editor-impact-empty');
            const digest = 'idx_' + 'ac'.repeat(16);
            const technical = { filename: 'airk-evidence.json', value: { index_id: digest, observed: 2 } };
            await show({ phase: 'success', title, pending, technical, summary: {
                status: 'Changed files and available evidence are listed below.',
                facts: [{ label: 'Changed files shown', value: 2 }, { label: 'Tests run', value: 0 }],
                tables: [{ label: 'Changed files', columns: ['Path', 'Change', 'Test candidate'], rows: [
                    ['src/payout.rs', 'Modified', ''], ['tests/payout.rs', 'Modified', 'Candidate'],
                ] }],
            } });
            await observed('document.querySelectorAll("#result tbody tr").length === 2');
            for (const state of [null, { phase: 'unknown', title, pending },
                { phase: 'success', title, pending, summary: { status: 'Invalid result', tables: [{ label: 'broken', columns: ['Path'], rows: [null] }] } },
                { phase: 'error', title, pending, dispatch: 'read', diagnostic: 'not a diagnostic' }]) {
                await show(state);
            }
            await browser.evaluate('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))');
            assert.equal(await browser.evaluate('document.querySelectorAll("#result tbody tr").length'), 2);
            assert.equal(await browser.evaluate('document.querySelector("#result").innerText.includes("Invalid result")'), false);
            assert.equal(await browser.evaluate('document.querySelector("#result details").open'), false);
            assert.equal(await browser.evaluate('document.querySelector("#result").innerText.includes(' + JSON.stringify(digest) + ')'), false);
            await capture('editor-impact-results');
            await browser.evaluate('document.querySelector("#result summary").click()');
            await observed('document.querySelector("#result details").open');
            assert.match(await browser.evaluate('document.querySelector("#result details pre").textContent'), new RegExp(digest));
            await browser.evaluate('[...document.querySelectorAll("#result details button")].find(button => button.textContent.includes("Copy")).click()');
            await observed('posts.includes("result.copy")');
            await observed('document.querySelector("#result details [role=status]").textContent.includes("copied")');
            await browser.call('Page.navigate', { url: origin + '/workflow' });
            await navigation('Records', 'Back to Workbench');
            await show({ phase: 'success', title: 'Review workflow guide', pending, technical, summary: {
                status: 'Review the reads below before running this guide.',
                facts: [{ label: 'Scope', value: 'Coastal Atlas' }, { label: 'Folder filter', value: 'src' }],
                workflow: { plan: { steps: [{ tool: 'symbols', args: { name: 'Queue' } }, { tool: 'references', args: { name: 'Queue' } }] } },
            } });
            await observed('document.querySelector("#result tbody")?.innerText.includes("Find references · Queue")');
            assert.equal(await browser.evaluate('document.querySelector("#result details").open'), false);
            await capture('editor-workflow-review');
            // The middle step read three places, so the service reports it three times.
            await show({ phase: 'success', title: 'Workflow run', pending, technical, summary: {
                status: 'The service ran the reviewed guide.',
                workflow: { plan: { steps: [{ id: 'find', tool: 'search', args: { query: 'tide' } }, { id: 'lines', tool: 'read_file', args: {} }, { id: 'refs', tool: 'references', args: { name: 'Tide' } }] },
                    reports: [['find', 'complete'], ['lines', 'complete'], ['lines', 'complete'], ['lines', 'failed'], ['refs', 'skipped']].map(([id, status]) => ({ id, status })) },
            } });
            await observed('document.querySelectorAll("#result tbody tr").length === 3');
            assert.deepEqual(await browser.evaluate('[...document.querySelectorAll("#result tbody tr")].map(row => row.lastElementChild.innerText.trim())'),
                ['Completed', 'Completed 2 of 3 reads', 'Did not run']);
            await capture('editor-workflow-run');
            await browser.call('Page.navigate', { url: origin + '/activity' });
            await navigation('Activity', 'Back to Workbench');
            await show({ phase: 'success', title: 'Recorded session activity', pending, technical, summary: {
                status: '2 recorded events. 1 event withheld. 1 coverage notice.',
                tables: [{ label: 'Run activity', columns: ['Observed', 'Client', 'Activity', 'Details'], rows: [
                    ['2026-12-11 03:42 UTC', 'Codex', 'Source read', 'src/payout.rs:17'],
                    ['2026-12-11 03:43 UTC', 'Codex', 'Output checked', 'tests/settlement-output.txt:4 · Failed'],
                ] }, { label: 'Events not included', columns: ['Event', 'Reason'], rows: [
                    ['Event 7', 'Outside the selected folders'],
                ] }, { label: 'Coverage notices', columns: ['Observation', 'Affected items'], rows: [
                    ['Recording reached its size limit.', '3 · individual details were not recorded'],
                ] }],
            } });
            await observed('document.querySelectorAll("#result tbody tr").length === 4');
            await capture('editor-activity-results');
            await browser.call('Page.navigate', { url: origin + '/agents' });
            await navigation('Agents', 'Back to Management');
            assert.equal(await browser.evaluate('document.querySelector("main h1").textContent'), 'Agent connect and repair');
            await show({ phase: 'success', title: 'Agent connection repair', pending, technical, summary: {
                status: 'Repaired 1 agent connection (Codex). Removed 2 retired connections. Restart running agents to reconnect.',
                facts: [{ label: 'Unresolved checks', value: 0 }],
                tables: [{ label: 'Reviewed connections', columns: ['Client', 'Connection', 'Configuration file', 'Observation'],
                    rows: [['Codex', 'airk-project', 'Coastal Atlas/.codex/config.toml', 'Connection current'],
                        ['Codex', 'airk-old', 'Coastal Atlas/.codex/config.toml', 'Retired connection removed'],
                        ['Codex', 'airk-retired', 'Coastal Atlas/.codex/config.toml', 'Retired connection removed']] }],
            } });
            await observed('document.querySelector("#result tbody")?.innerText.includes("Connection current")');
            await capture('editor-agents-result');
            await show({ phase: 'success', title: 'Agent connection repair', pending, technical, summary: {
                status: 'Repaired 1 agent connection (Codex). Agent connection review is incomplete. Review the remaining connections.',
                facts: [{ label: 'Unresolved checks', value: 1 }],
                tables: [{ label: 'Reviewed connections', columns: ['Client', 'Connection', 'Configuration file', 'Observation'],
                    rows: [['Codex', 'airk-project', 'Coastal Atlas/.codex/config.toml', 'Connection current'],
                        ['Claude Code', 'airk-project', 'Coastal Atlas/.mcp.json', 'Review needed']] },
                { label: 'Follow-up checks', columns: ['Connection', 'Configuration file', 'Outcome', 'Next step'],
                    rows: [['airk-project', 'Coastal Atlas/.mcp.json', 'Repair could not be completed',
                        'Open Agents to review this configuration, then reconnect if needed.']] }],
            } });
            await observed('document.querySelector("#result").innerText.includes("Repair could not be completed")');
            await capture('editor-agents-followup');
            await browser.call('Page.navigate', { url: origin });
            await navigation('Impact and activity', 'Back to Management');
            await show({ phase: 'error', title, pending, diagnostic: { code: 'window_scope_not_granted' }, dispatch: 'read', technical });
            await observed('document.querySelector("#result [role=alert]")?.textContent.includes("selected folders")');
            assert.doesNotMatch(await browser.evaluate('document.querySelector("#result").innerText'), /window_scope_not_granted|idx_/);
            assert.equal(await browser.evaluate('document.querySelector("#result details").open'), false);
            await capture('editor-impact-error');
        } finally {
            try { await browser?.close(); }
            finally { await new Promise((resolve, reject) => server.close(error => error ? reject(error) : resolve())); }
        }
    });
