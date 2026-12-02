// SPDX-License-Identifier: Apache-2.0
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const http = require('node:http');
const https = require('node:https');
const crypto = require('node:crypto');
const { spawn, execFile } = require('node:child_process');
const { promisify } = require('node:util');
const execute = promisify(execFile);
const args = process.argv.slice(2);
function option(name) { const index = args.indexOf(name); if (index < 0 || !args[index + 1]) throw new Error(`Missing ${name}`); return path.resolve(args[index + 1]); }
const root = option('--repo');
const run = option('--run-root');
const editor = option('--editor');
const airk = option('--airk');
const airkctl = option('--airkctl');
const report = option('--report');
const control = path.join(run, 'service-control');
const workspace = path.join(run, 'workspace');
const profile = path.join(run, 'editor-profile');
const extensions = path.join(run, 'editor-extensions');
const driver = path.join(run, 'driver');
const cache = path.join(run, 'cache');
let service, editorProcess, server, serviceLog, editorLog, completed = false;
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
const until = async (action, label, timeout = 60_000) => { const deadline = Date.now() + timeout; let last; while (Date.now() < deadline) { try { const value = await action(); if (value) return value; } catch (error) { last = error; } await sleep(100); } throw new Error(`Timed out: ${label}${last ? ` (${last})` : ''}`); };
const sha = bytes => crypto.createHash('sha256').update(bytes).digest('hex');
const app = Buffer.from(`(()=>{const vscode=acquireVsCodeApi();window.addEventListener('message',event=>{const value=event.data;if(value?.type==='start')vscode.postMessage({type:'api.call'});if(value?.type==='api.result'){document.getElementById('probe').dataset.api='observed';vscode.postMessage({type:'api.observed',result:value.result});}if(value?.type==='window.event'){document.getElementById('probe').dataset.event=value.event?.kind||'unknown';vscode.postMessage({type:'event.observed',event:value.event});}});vscode.postMessage({type:'ready'});})();\n`);
const css = Buffer.from(`#probe{font:14px var(--vscode-font-family);color:var(--vscode-foreground);padding:16px}\n`);
const fixtureManifest = JSON.stringify({ schema: 'airk.workbench-ui-manifest/1', bundle: 'phase0-synthetic-proof', files: { 'app.js': { sha256: sha(app), bytes: app.length }, 'app.css': { sha256: sha(css), bytes: css.length } } });
function tlsGet(url) { return new Promise((resolve, reject) => { const request = https.get(url, { rejectUnauthorized: false, timeout: 10_000 }, response => { const chunks = []; response.on('data', chunk => chunks.push(chunk)); response.on('end', () => resolve({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) })); }); request.on('timeout', () => request.destroy(new Error('TLS request timeout'))); request.on('error', reject); }); }
async function closeChild(child, label, graceful) {
  if (!child || child.exitCode !== null || child.signalCode !== null) return { absent: true };
  if (graceful) graceful();
  const result = await Promise.race([new Promise(resolve => child.once('exit', (code, signal) => resolve({ code, signal }))), sleep(8000).then(() => undefined)]);
  if (!result) { child.kill('SIGKILL'); await new Promise(resolve => child.once('exit', (code, signal) => resolve({ code, signal, forced: true }))); return { forced: true }; }
  return result;
}
async function main() {
  const started = Date.now();
  await fs.mkdir(run, { recursive: true });
  for (const directory of [workspace, profile, extensions, driver, cache]) await fs.mkdir(directory, { recursive: true });
  await fs.writeFile(path.join(workspace, 'probe.txt'), 'Isolated Workbench webview delivery fixture.\n');
  server = http.createServer((request, response) => {
    const pathname = new URL(request.url, 'http://127.0.0.1').pathname;
    if (pathname === '/manifest.json') { response.writeHead(200, { 'content-type': 'application/json' }); response.end(fixtureManifest); return; }
    if (pathname === '/app.js') { response.writeHead(200, { 'content-type': 'text/javascript' }); response.end(app); return; }
    if (pathname === '/app.css') { response.writeHead(200, { 'content-type': 'text/css' }); response.end(css); return; }
    response.writeHead(404); response.end();
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const bundlePort = server.address().port;
  serviceLog = await fs.open(path.join(run, 'airk-service.log'), 'w');
  service = spawn(airk, ['__airk_role', 'service-foreground', '--runtime-dir', control], { cwd: root, env: process.env, windowsHide: true, stdio: ['ignore', 'ignore', serviceLog.fd] });
  const serviceHealth = await until(async () => { if (service.exitCode !== null) throw new Error(`AIRK service exited ${service.exitCode}`); const result = await execute(airkctl, ['service', 'health', '--runtime-dir', control, '--output', 'json'], { cwd: root, timeout: 10_000 }); return JSON.parse(result.stdout); }, 'isolated AIRK health', 90_000);
  let endpoint = null, endpointFailure = null, adminEvidence = null;
  try {
    endpoint = JSON.parse((await execute(airkctl, ['--output', 'json', '--service-runtime-dir', control, 'agents', 'endpoint'], { cwd: root, timeout: 10_000 })).stdout);
    const persisted = JSON.parse(await fs.readFile(path.join(control, 'http-1', 'endpoint.json'), 'utf8'));
    assert.deepEqual(Object.fromEntries(Object.entries(endpoint).filter(([key]) => key !== 'manual')), persisted);
    const adminIndex = await tlsGet(new URL('/admin/', endpoint.url));
    assert.equal(adminIndex.status, 200);
    const adminManifest = await tlsGet(new URL('/admin/assets/manifest.json', endpoint.url));
    const sourceManifest = JSON.parse(await fs.readFile(path.join(root, 'crates/airk-cli/admin-assets/manifest.json'), 'utf8'));
    const assetUrls = [...adminIndex.body.toString('utf8').matchAll(/(?:src|href)="(\/admin\/assets\/[^\"]+)"/g)].map(match => match[1]);
    const assetChecks = [];
    for (const assetUrl of assetUrls) {
      const asset = await tlsGet(new URL(assetUrl, endpoint.url)); const name = path.basename(assetUrl); const expected = sourceManifest.files[name];
      assert.equal(asset.status, 200); assert.ok(expected); assert.equal(sha(asset.body), expected.sha256); assetChecks.push({ name, bytes: asset.body.length, sha256: expected.sha256 });
    }
    adminEvidence = { shell_status: adminIndex.status, manifest_status: adminManifest.status, manifest_available: adminManifest.status === 200, assets: assetChecks };
  } catch (error) {
    endpointFailure = String(error.stderr || error.message || error).slice(0, 4096);
  }
  const versionResult = JSON.parse((await execute(airkctl, ['version', '--output', 'json'], { cwd: root, timeout: 10_000 })).stdout);
  const version = versionResult.version;
  await fs.writeFile(path.join(driver, 'package.json'), JSON.stringify({ name: 'airk-workbench-spike-driver', displayName: 'AIRK Workbench spike driver', publisher: 'local-test', version: '0.0.1', engines: { vscode: '^1.140.0' }, main: './extension.js' }));
  await fs.writeFile(path.join(driver, 'extension.js'), 'exports.activate=()=>{};\n');
  const marker = path.join(run, 'api-observed.json');
  const resultPath = path.join(run, 'webview-result.json');
  const test = `const fs=require('node:fs/promises'),path=require('node:path');
const {openWorkbenchSpike}=require(${JSON.stringify(path.join(root, 'packages/vscode/out/workbenchSpike/view.js'))});
exports.run=async()=>{let host;try{host=await openWorkbenchSpike({airkctlPath:${JSON.stringify(airkctl)},controlPath:${JSON.stringify(control)},version:${JSON.stringify(version)},manifestUrl:${JSON.stringify(`http://127.0.0.1:${bundlePort}/manifest.json`)},cacheRoot:${JSON.stringify(cache)},eventDeadlineMs:45000,onObservation:async(kind,value)=>{if(kind==='api'){await fs.writeFile(${JSON.stringify(marker)},JSON.stringify(value));host.endHelperForProbe();}}});const result=await host.observation();await fs.writeFile(${JSON.stringify(resultPath)},JSON.stringify(result,null,2));}finally{host?.dispose();}};`;
  await fs.writeFile(path.join(driver, 'test.js'), test);
  await fs.mkdir(path.join(profile, 'User'), { recursive: true });
  await fs.writeFile(path.join(profile, 'User', 'settings.json'), JSON.stringify({ 'security.workspace.trust.enabled': false, 'extensions.autoCheckUpdates': false, 'extensions.autoUpdate': false, 'update.mode': 'none', 'workbench.startupEditor': 'none' }));
  editorLog = await fs.open(path.join(run, 'editor.log'), 'w');
  editorProcess = spawn(editor, ['--new-window', '--user-data-dir', profile, '--extensions-dir', extensions, '--shared-data-dir', path.join(run, 'editor-shared'), '--extensionDevelopmentPath=' + driver, '--extensionTestsPath=' + path.join(driver, 'test.js'), '--skip-welcome', '--skip-release-notes', '--disable-updates', '--disable-telemetry', '--disable-gpu', workspace], { cwd: root, env: process.env, windowsHide: true, stdio: ['ignore', editorLog.fd, editorLog.fd] });
  await until(async () => { if (editorProcess.exitCode !== null) throw new Error(`VS Code exited ${editorProcess.exitCode} before the API marker`); return fs.access(marker).then(() => true, () => false); }, 'webview ApiPort marker', 90_000);
  await until(() => fs.access(resultPath).then(() => true, () => false), 'window helper event observation', 60_000);
  const webview = JSON.parse(await fs.readFile(resultPath, 'utf8'));
  const shutdown = await execute(airkctl, ['service', 'shutdown', '--runtime-dir', control, '--output', 'json'], { cwd: root, timeout: 30_000 });
  await new Promise((resolve, reject) => { if (service.exitCode !== null) resolve(); else { const timer = setTimeout(() => reject(new Error('Service shutdown deadline exceeded')), 30_000); service.once('exit', () => { clearTimeout(timer); resolve(); }); } });
  assert.equal(webview.event.kind, 'session_lost');
  assert.ok(webview.api.observation || webview.api.runtime, JSON.stringify(webview.api));
  assert.match(webview.csp, /connect-src 'none'/); assert.match(webview.csp, /script-src .*'nonce-/);
  const editorExit = await Promise.race([new Promise(resolve => editorProcess.once('exit', (code, signal) => resolve({ code, signal }))), sleep(30_000).then(() => undefined)]);
  if (!editorExit) throw new Error('Private VS Code did not exit after extension tests');
  assert.equal(editorExit.code, 0, JSON.stringify(editorExit));
  completed = true;
  const output = { schema: 'airk.workbench-webview-spike/1', base: '20b558490889dd34b9359aa2889cf8567e4d971e', elapsed_ms: Date.now() - started, isolated_profile: profile,
    native: { health: serviceHealth, endpoint: endpoint, shutdown: JSON.parse(shutdown.stdout), service_process_closed: service.exitCode === 0 },
    real_admin_assets: adminEvidence, real_admin_unavailable: endpointFailure,
    fixture_bundle: { server_origin: `http://127.0.0.1:${bundlePort}`, manifest: JSON.parse(fixtureManifest) }, webview, editor_process: editorExit, status: 'passed' };
  await fs.writeFile(report, JSON.stringify(output, null, 2) + '\n'); console.log(JSON.stringify({ tests: 1, passed: 1, report }));
}
main().catch(async error => { await fs.writeFile(report, JSON.stringify({ schema: 'airk.workbench-webview-spike/1', status: 'failed', error: String(error), stack: error.stack }, null, 2) + '\n').catch(() => {}); console.error(error.stack || error); process.exitCode = 1; }).finally(async () => {
  if (!completed) await closeChild(editorProcess, 'editor', () => editorProcess?.kill()).catch(() => {});
  if (service && service.exitCode === null) await closeChild(service, 'service', () => {});
  await new Promise(resolve => server?.close(resolve) ?? resolve());
  await serviceLog?.close().catch(() => {}); await editorLog?.close().catch(() => {});
});