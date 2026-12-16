// SPDX-License-Identifier: Apache-2.0
// Decision 155: what is a change of a project, and which requests go out again.
import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const bundle = await build({ entryPoints: [fileURLToPath(new URL('../src/projectScope.ts', import.meta.url))], bundle: true, write: false, platform: 'node', format: 'esm' });
const { adoptProject, holdProject, onCurrentProject, projectChanges, projectScopeKey } = await import('data:text/javascript;base64,' + Buffer.from(bundle.outputFiles[0].contents).toString('base64'));

const id = 'prj_1';
const member = (name, roots = [{ id: name + '-root', path: '/' + name, missing: false }], state = 'catalogued') => ({ id: 'idx_' + name, name, state, roots });
const at = (revision, change = {}) => ({ id, name: 'Demo', namespace: 'n', revision, state: 'known', truncated: false,
  members: [member('one'), member('two')], scope: [{ index: 'idx_one', folder: 'one-root', kind: 'subtree', path: '' }, { index: 'idx_two', folder: 'two-root', kind: 'subtree', path: '' }], ...change });
const refusal = code => Object.assign(Error(code), { code });
/** Holds a project whose next read gives `next`, and counts those reads. */
function onView(next) {
  const held = at(7), reads = { count: 0 };
  const release = holdProject(held, async () => { reads.count++; return typeof next === 'string' ? next : adoptProject(held, next); });
  return { held, reads, release };
}

test('names, their order and the revision are no change of the folders, and everything that decides a read is', () => {
  const same = at(9, { name: 'Renamed', members: [{ ...member('two'), name: 'Other name' }, member('one')], scope: [...at(9).scope].reverse() });
  assert.equal(projectScopeKey(at(7)), projectScopeKey(same));
  for (const change of [{ namespace: 'm' }, { members: [member('one')] }, { members: [member('one'), member('two', undefined, 'missing')] },
    { members: [member('one'), member('two', [{ id: 'two-root', path: '/elsewhere', missing: false }])] },
    { members: [member('one'), member('two', [{ id: 'two-root', path: '/two', missing: true }])] },
    { scope: [at(7).scope[0], { ...at(7).scope[1], path: 'docs' }] }]) {
    assert.notEqual(projectScopeKey(at(7)), projectScopeKey(at(8, change)), JSON.stringify(change));
  }
  assert.equal(projectChanges(at(7), at(8, { members: [member('one', [{ id: 'one-root', path: '/moved', missing: false }]), member('three')],
    scope: [at(7).scope[0]] })), 'Added: three. Removed: two. Changed: one.');
});

test('a read goes out once more at the new revision, and the project on view keeps its identity', async () => {
  const { held, reads, release } = onView(at(9, { name: 'Renamed' })), asked = [];
  const run = async revision => { asked.push(revision); if (revision === 7) throw refusal('catalog_revision_changed'); return 'found'; };
  assert.deepEqual(await Promise.all([onCurrentProject(id, 7, run), onCurrentProject(id, 7, run)]), ['found', 'found']);
  assert.deepEqual(asked, [7, 7, 9, 9]);
  assert.equal(held.revision, 9);
  assert.equal(held.name, 'Renamed');
  // A request that was built before the change still names the same folders.
  assert.equal(await onCurrentProject(id, 7, async revision => revision), 9);
  release();
  assert.ok(reads.count >= 1);
});

test('a write is never repeated, and says that nothing was saved', async () => {
  const { release } = onView(at(9));
  let sent = 0;
  await assert.rejects(onCurrentProject(id, 7, async () => { sent++; throw refusal('scoped_read_unavailable'); }, 'write'),
    error => error.noSave === true && /^Nothing was saved, .* Try again\.$/.test(error.message));
  assert.equal(sent, 1);
  release();
});

test('what cannot go out again says why and what to do, and shows no code', async () => {
  for (const [next, found, words] of [[at(7), 'unchanged', /did not change\. Try again\./], [at(9, { members: [member('one')] }), 'changed', /changed\. Search again\./],
    ['gone', 'gone', /no longer in AIRK\. Choose another project\./], ['unconfirmed', 'unconfirmed', /could not confirm .* Try again\./]]) {
    const { release } = onView(next);
    let sent = 0;
    await assert.rejects(onCurrentProject(id, 7, async () => { sent++; throw refusal('scoped_read_unavailable'); }), error => {
      assert.equal(error.found, found);
      assert.match(error.message, words);
      assert.doesNotMatch(error.message, /_/);
      return true;
    });
    assert.equal(sent, 1, found);
    release();
  }
});

test('an item outside an unchanged project keeps that refusal, and nothing is repeated', async () => {
  const { release } = onView(at(7));
  let sent = 0;
  await assert.rejects(onCurrentProject(id, 7, async () => { sent++; throw refusal('scope_refused'); }),
    error => error.code === 'scope_refused' && error.message === 'This item is outside the folders of this project. Choose a source inside them.');
  assert.equal(sent, 1);
  release();
});

test('a second refusal is shown, and another kind of failure is never repeated', async () => {
  const { release } = onView(at(9));
  let sent = 0;
  await assert.rejects(onCurrentProject(id, 7, async () => { sent++; throw refusal('catalog_revision_changed'); }), error => error.found === 'repeated' && /Wait until/.test(error.message));
  assert.equal(sent, 2);
  await assert.rejects(onCurrentProject(id, 9, async () => { sent++; throw refusal('index_unavailable'); }), { message: 'index_unavailable' });
  assert.equal(sent, 3);
  release();
});

test('a request of a scope that the page no longer has is not sent', async () => {
  const { release } = onView(at(9));
  let sent = 0;
  await assert.rejects(onCurrentProject(id, 5, async () => { sent++; }), error => error.found === 'changed');
  assert.equal(sent, 0);
  release();
});
