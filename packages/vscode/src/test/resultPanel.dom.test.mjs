// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import Module, { createRequire } from 'node:module';
import test from 'node:test';
import { captureFixturePage } from '../../../../scripts/ui-review/capture-fixture.mjs';
import { browserAvailable, browserHarness } from '../../../ui/test/browserHarness.mjs';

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
    { skip: !browserAvailable }, async t => {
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
                const html = resultPanelHtml(nonce, '/resultPanelWebview.js').replace('</head>', bridge + '</head>');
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
            await browser.observed('window.posts?.includes("result.ready") || (typeof posts !== "undefined" && posts.includes("result.ready"))');
            const show = state => browser.evaluate('window.postMessage(' + JSON.stringify({ type: 'result.state', state }) + ',"*")');
            const observed = condition => browser.observed(condition);
            const directory = process.env.AIRK_HOST_RESULT_CAPTURES;
            const capture = async scene => {
                if (directory) for (const path of await captureFixturePage(browser, { origin, directory, scene })) t.diagnostic(path);
            };
            const title = 'Changed files';
            const pending = 'Reading indexed evidence…';
            await show({ phase: 'loading', title, pending });
            await observed('document.querySelector("#result [role=status]")?.textContent === ' + JSON.stringify(pending));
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
            assert.equal(await browser.evaluate('document.querySelector("#result details").open'), false);
            assert.equal(await browser.evaluate('document.querySelector("#result").innerText.includes(' + JSON.stringify(digest) + ')'), false);
            await capture('editor-impact-results');
            await browser.evaluate('document.querySelector("#result summary").click()');
            await observed('document.querySelector("#result details").open');
            assert.match(await browser.evaluate('document.querySelector("#result details pre").textContent'), new RegExp(digest));
            await browser.evaluate('[...document.querySelectorAll("#result details button")].find(button => button.textContent.includes("Copy")).click()');
            await observed('posts.includes("result.copy")');
            await observed('document.querySelector("#result details [role=status]").textContent.includes("copied")');
            await show({ phase: 'success', title: 'Review workflow guide', pending, technical, summary: {
                status: 'Review the reads below before running this guide.',
                facts: [{ label: 'Scope', value: 'Coastal Atlas' }, { label: 'Folder filter', value: 'src' }],
                workflow: { plan: { steps: [{ tool: 'symbols', args: { name: 'Queue' } }, { tool: 'references', args: { name: 'Queue' } }] } },
            } });
            await observed('document.querySelector("#result tbody")?.innerText.includes("Find references · Queue")');
            assert.equal(await browser.evaluate('document.querySelector("#result details").open'), false);
            await capture('editor-workflow-review');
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
