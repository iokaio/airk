// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { setTimeout as wait } from 'node:timers/promises';
import { browserSkip } from '../../ui/test/browserHarness.mjs';
import { held, shellPage } from './shellPageTest.mjs';

const options = { skip: browserSkip, timeout: 35_000 };
const completion = 'Refresh finished.';

test('Admin confirms only the successful job returned by Refresh now', options, async t => {
  let reading = held();
  let number = 0;
  const page = await shellPage(t, { ask: (operation, body) => {
    if (operation === 'jobs.enqueue') return jobReply(String(++number).repeat(64), body.enqueue.project, 'pending');
    if (operation === 'jobs.get') return reading.ask();
  } });
  const binding = page.state.folders[0].binding;
  await page.row('Exporter', 'Refresh now');
  await page.gone(completion);
  const status = "document.querySelector('.card .card-row [role=status]')";
  const previous = await page.browser.evaluate(`window.oldRefreshStatus = ${status}; !!window.oldRefreshStatus && !window.oldRefreshStatus.textContent`);
  await requested(reading, 'the first job');
  assert.deepEqual(page.sent('jobs.get'), [{ job: { id: '1'.repeat(64) } }]);
  assert.doesNotMatch(await page.read(), /Refresh finished/);
  reading.release(jobReply('1'.repeat(64), binding, 'succeeded'));
  await page.see(completion);
  assert.match(await page.read(), /Refresh finished\./);
  assert.ok(previous, 'The empty status region was present before success');
  assert.equal(await page.browser.evaluate(`window.oldRefreshStatus === ${status}`), true);

  reading = held();
  await page.row('Exporter', 'Refresh now');
  await page.gone(completion);
  await requested(reading, 'the failed job');
  reading.release(jobReply('2'.repeat(64), binding, 'failed'));
  await page.user.see("!document.querySelector('.card [aria-busy=true]')");
  assert.doesNotMatch(await page.read(), /Refresh finished/);

  reading = held();
  await page.row('Exporter', 'Refresh now');
  await requested(reading, 'the third job');
  reading.release(jobReply('9'.repeat(64), binding, 'succeeded'));
  await page.user.see("!document.querySelector('.card [aria-busy=true]')");
  assert.doesNotMatch(await page.read(), /Refresh finished/);
  assert.equal(page.sent('jobs.enqueue').length, 3);
});

const jobReply = (id, project, state) => ({ status: 'job', job: { id, project, kind: 'index', state } });
const exporterCard = `[...document.querySelectorAll('.card')].find(card => card.querySelector('h3')?.innerText.startsWith('Exporter'))`;
const refreshButton = `[...(${exporterCard})?.querySelectorAll('button') ?? []].find(button => button.textContent.trim() === 'Refresh now')`;
async function requested(gate, label) {
  const cancel = new AbortController();
  try {
    await Promise.race([
      gate.arrived,
      wait(5_000, null, { signal: cancel.signal }).then(() => assert.fail(`Admin did not send jobs.get for ${label}`)),
    ]);
  } finally { cancel.abort(); }
}

const nextTurn = browser => browser.evaluate('new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)))');
async function reload(page, words) {
  await page.browser.evaluate("dispatchEvent(new Event('blur')); dispatchEvent(new Event('focus')); true");
  await page.see(words);
}

for (const change of ['restart between looks', 'restart during a look', 'change of binding']) {
  test(`Admin can refresh again after ${change}`, options, async t => {
    const old = held(), next = held(), first = '1'.repeat(64), second = '2'.repeat(64);
    let enqueued = 0, replacedBinding;
    const page = await shellPage(t, { ask: (operation, body) => {
      if (operation === 'jobs.enqueue') return jobReply(++enqueued === 1 ? first : second, body.enqueue.project, 'pending');
      if (operation === 'jobs.get') return (body.job.id === first ? old : next).ask();
      if (replacedBinding && (body?.progress?.project === replacedBinding || body?.watch?.project === replacedBinding)) {
        return { error: { code: 'project_not_found', class: 'refused', retryable: false } };
      }
    } });
    t.after(() => { old.release(); next.release(); });
    const folder = page.state.folders[0], initialBinding = folder.binding;
    await page.row('Exporter', 'Refresh now');
    await requested(old, 'the old job');
    if (change === 'restart between looks') {
      old.release(jobReply(first, initialBinding, 'running'));
      await nextTurn(page.browser);
    }

    if (change === 'change of binding') {
      replacedBinding = initialBinding;
      folder.binding = 'a5'.repeat(32);
      folder.path = 'D:\\work\\exporter-moved';
    } else page.state.instance = 'a6'.repeat(16);
    page.state.revision++;
    folder.files++;
    await reload(page, change === 'change of binding' ? 'exporter-moved' : '215 files');
    await page.user.see(`Boolean(${refreshButton})`);
    assert.equal(await page.browser.evaluate(`(${refreshButton}).disabled`), false, 'the previous identity still holds Refresh now busy');
    old.release(jobReply(first, initialBinding, 'succeeded'));
    await nextTurn(page.browser);
    assert.doesNotMatch(await page.read(), /Refresh finished/);
    await page.row('Exporter', 'Refresh now');
    await requested(next, 'the new job');
    assert.equal(page.sent('jobs.enqueue').at(-1).enqueue.project, folder.binding);
    assert.deepEqual(page.sent('jobs.get'), [{ job: { id: first } }, { job: { id: second } }]);
    next.release(jobReply(second, folder.binding, 'succeeded'));
    await page.see(completion);
  });
}

test('Admin clears a previous completion when another job becomes active', options, async t => {
  const reading = held(), id = '6'.repeat(64);
  const page = await shellPage(t, { ask: (operation, body) => {
    if (operation === 'jobs.enqueue') return jobReply(id, body.enqueue.project, 'pending');
    if (operation === 'jobs.get') return reading.ask();
  } });
  t.after(() => reading.release());
  const folder = page.state.folders[0];
  await page.row('Exporter', 'Refresh now');
  await requested(reading, 'the completed job');
  reading.release(jobReply(id, folder.binding, 'succeeded'));
  await page.see(completion);
  folder.health = 'indexing';
  await reload(page, 'AIRK is indexing saved changes');
  await page.user.see(`(${exporterCard})?.querySelector('h3').innerText.includes('Indexing')`);
  assert.doesNotMatch(await page.read(), /Refresh finished/);
  folder.health = 'partial';
  await reload(page, 'Saved changes are not indexed yet');
  assert.doesNotMatch(await page.read(), /Refresh finished/);
});
