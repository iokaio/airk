// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { promisify } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { withoutEntry } from './browser-signin.mjs';

const execute = promisify(execFile);

export class HarnessFailure extends Error {}
export class MissingInput extends Error {}

export function recordBrowserCleanupFailure(receipts, cause) {
  const failure = {
    code: cause.code ?? 'browser_cleanup_failed',
    holders: cause.holders ?? [],
    detail: withoutEntry(cause.message),
  };
  for (const receipt of receipts) {
    if (receipt.verdict === 'PASS') receipt.verdict = 'HARNESS_FAIL';
    receipt.problems.push(failure.detail);
  }
  return failure;
}

export class BrowserDeadline extends HarnessFailure {
  constructor(step, timeout, elapsed, options) {
    super('browser_step_deadline: ' + step + ' exceeded its browser deadline (limit ' +
      Math.round(timeout) + ' ms, elapsed ' + Math.round(elapsed) + ' ms)', options);
    this.name = 'BrowserDeadline';
    this.code = 'browser_step_deadline';
    this.step = step;
    this.elapsed_ms = Math.round(elapsed);
    this.timeout_ms = timeout;
  }
}

export async function browserStep(step, action, timeout = 10_000) {
  const start = performance.now();
  let timer;
  try {
    const deadline = new Promise((_, reject) => {
      timer = setTimeout(() => reject(new BrowserDeadline(step, timeout, performance.now() - start)), timeout);
    });
    return await Promise.race([action(), deadline]);
  } catch (cause) {
    if (cause?.name === 'TimeoutError') throw new BrowserDeadline(step, timeout, performance.now() - start, {cause});
    throw cause;
  } finally {
    clearTimeout(timer);
  }
}

export async function command(image, args, cwd, timeout = 45000) {
  const started = performance.now();
  try {
    const { stdout, stderr } = await execute(image, args, { cwd, windowsHide: true, timeout, maxBuffer: 24 * 1024 * 1024 });
    return { code: 0, stdout, stderr, elapsed_ms: Math.round(performance.now() - started) };
  } catch ({ code, killed, stdout = '', stderr = '' }) {
    if (typeof code !== 'number' && !killed) throw new HarnessFailure('Could not execute ' + image + ' (' + code + ')');
    return { code: code ?? 'deadline', stdout, stderr, elapsed_ms: Math.round(performance.now() - started) };
  }
}

export async function technicalDetails(scope) {
  const details = scope.locator('details.airk-technical-details:visible');
  await details.waitFor({state: 'visible'});
  if (await details.getAttribute('open') === null) await details.locator(':scope > summary').click();
  const json = details.locator(':scope > pre');
  await json.waitFor({state: 'visible'});
  return JSON.parse(await json.innerText());
}

export function body(value) {
  assert.ok(!value?.isError, 'Native read reported an error');
  if (value?.structuredContent) {
    if (value.content?.[0]?.type === 'text') assert.deepEqual(value.structuredContent, JSON.parse(value.content[0].text));
    return value.structuredContent;
  }
  if (value?.content?.[0]?.type === 'text') return JSON.parse(value.content[0].text);
  return value;
}

export function catalogRows(document, kind) {
  return (document.pages ?? [document]).flatMap(({page}) => {
    assert.ok(page?.items, 'Native catalog page missing');
    return page.items.filter(item => item.kind === kind).map(item => item.value);
  });
}

export async function poll(check, label, timeout = 30000) {
  const started = performance.now();
  for (;;) {
    const remaining = timeout - (performance.now() - started);
    if (remaining <= 0) throw new BrowserDeadline(label, timeout, performance.now() - started);
    let result;
    try { result = await browserStep(label, check, remaining); }
    catch (error) {
      if (!(error instanceof BrowserDeadline)) throw error;
      throw new BrowserDeadline(label, timeout, performance.now() - started, {cause:error});
    }
    if (result && performance.now() - started <= timeout) return result;
    await delay(Math.min(400, Math.max(0, timeout - (performance.now() - started))));
  }
}

export function caseIO(input, receipt) {
  const directory = join(input.run, receipt.id);
  const paths = receipt.evidence;
  let cliFailures = 0;
  const action = suiteAction => receipt.commands.push(suiteAction);
  const record = async (name, value) => {
    const file = join(directory, name + '.json');
    await writeFile(file, withoutEntry(JSON.stringify(value, null, 2)), { flag: 'wx' });
    paths.push(name + '.json');
    return file;
  };
  async function run(image, args, { cwd = input.munarium, timeout, name } = {}) {
    const result = await command(image, args, cwd, timeout);
    action({ image, args, cwd, exit: result.code, elapsed_ms: result.elapsed_ms });
    if (name) await record(name, {stdout: result.stdout, stderr: result.stderr});
    return result;
  }
  async function cli(args, { name, negative = false, ...options } = {}) {
    const cliArgs = [...args, '--output', 'json'];
    const result = await run(input.airk, cliArgs, options);
    let payload, parseError;
    try { payload = JSON.parse(result.stdout || result.stderr); }
    catch { parseError = Error('Installed CLI did not return the expected JSON for ' + args.slice(0, 2).join(' ')); }
    if (name) await record(name, parseError ? result : payload);
    if (parseError || (!negative && result.code !== 0)) {
      await record('cli-failure-' + ++cliFailures, {args:cliArgs,...result,payload});
      if (parseError) throw parseError;
      assert.equal(result.code, 0, 'Installed CLI refused ' + args.slice(0, 2).join(' ') + ' (' + (payload?.code ?? result.code) + ')');
    }
    return payload;
  }
  const compare = async (mode, ...files) => {
    const result = await run(input.python, [join(input.root, 'scripts/integrated-suite/compare-reads.py'), mode, ...files], {name: 'comparison-' + receipt.commands.length});
    assert.equal(result.code, 0, withoutEntry(result.stderr.trim() || 'Native comparison failed'));
  };
  return {directory, paths, action, record, cli, run, compare};
}

export async function withScoring(c, action) {
  const original = await c.cli(['scoring', 'status'], {name: 'original-scoring'});
  assert.equal(typeof original.search_enabled, 'boolean');
  try {
    if (!original.search_enabled) await c.cli(['scoring', 'on']);
    return await action();
  } finally {
    if (!original.search_enabled) {
      await c.restore(async () => {
        await c.cli(['scoring', 'off']);
        assert.equal((await c.cli(['scoring', 'status'])).search_enabled, false);
      });
    }
  }
}

export function i3(page, operation, request, project) {
  return page.evaluate(async ({operation, request, project}) => {
    const prefix = project ? '/admin/api/v1/spaces/' + project + '/call/' : '/admin/api/v1/call/';
    const response = await fetch(prefix + operation, {
      method: 'POST', credentials: 'same-origin', redirect: 'error',
      headers: {'Content-Type': 'application/json', 'X-AIRK-Request': '1'},
      body: JSON.stringify(request), signal: AbortSignal.timeout(25000),
    });
    return {status: response.status, body: await response.json()};
  }, { operation, request, project });
}

export function exact(page, role, name) {
  return page.getByRole(role, {name, exact: true}).first();
}

export async function visit(page, origin, path) {
  await page.goto(origin + path, { waitUntil: 'domcontentloaded' });
  await page.locator('h1').first().waitFor({state: 'visible'});
}
