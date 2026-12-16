// SPDX-License-Identifier: Apache-2.0
// Actual API, envelope, Outcome and component callbacks; no DOM qualification.
import assert from 'node:assert/strict';
import test from 'node:test';
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const here = dirname(fileURLToPath(import.meta.url));
const sourceDir = resolve(here, '../src');
const repo = resolve(here, '../../..');
const recoveryCases = JSON.parse(await readFile(resolve(repo, 'fixtures/split/i3/recovery_reviews.json'), 'utf8'));
const nativeCases = JSON.parse(await readFile(resolve(repo, 'fixtures/split/i3/native_outcomes.json'), 'utf8'));
function receiptCase(name) {
  const found = nativeCases.recovery_receipts?.find(row => row.name === name);
  assert.ok(found, `independent native receipt case ${name}`);
  return found;
}
const token = '5f'.repeat(16);
const indexId = `idx_${'01'.repeat(16)}`;
const operationId = '02'.repeat(16);
// The Sources tab is closed, so only a click reads the policy here.
const policyProps = { indexId, open: false, reload: 0, onRead() {} };
// Prepare-first browser admission requires retaining the opaque acknowledgment
// before submit. This callback harness supplies that actual browser dependency.
const preparationStorage = new Map();
globalThis.window = { sessionStorage: { getItem: key => preparationStorage.get(key) ?? null,
  setItem: (key, value) => preparationStorage.set(key, value), removeItem: key => preparationStorage.delete(key) } };

const bundled = await build({
  stdin: { contents: `export * from './api'; export * from './envelope'; export { Outcome } from './render';
    export { ApplyCatalog, ReviewHint } from './catalogChange'; export { ApplySetup } from './addFolder';
    export { MakeSearchable, PolicyPanel } from './indexPage';`,
    resolveDir: sourceDir, sourcefile: 'r04-observation.ts' },
  bundle: true, write: false, format: 'esm', platform: 'node', target: 'node24',
  jsx: 'automatic', jsxImportSource: 'preact',
  plugins: [{ name: 'r04-observation', setup(plugin) {
    plugin.onResolve({ filter: /^preact\/hooks$/ }, () => ({ path: 'hooks', namespace: 'r04-hooks' }));
    plugin.onLoad({ filter: /.*/, namespace: 'r04-hooks' }, () => ({ contents: `
      const host=()=>globalThis.__airkR04Hooks;
      export function useState(initial){const h=host(),i=h.cursor++; if(!(i in h.slots))h.slots[i]=typeof initial==='function'?initial():initial;
        return[h.slots[i],next=>{h.slots[i]=typeof next==='function'?next(h.slots[i]):next;h.schedule?.();}];}
      export function useRef(initial){const h=host(),i=h.cursor++;return h.slots[i]??=( {current:initial} );}
      function effect(make,deps){const h=host(),i=h.cursor++,previous=h.effects.get(i);
        if(!previous||!deps||!previous.deps||deps.length!==previous.deps.length||deps.some((d,n)=>!Object.is(d,previous.deps[n])))
          h.pendingEffects.push(()=>{previous?.cleanup?.();h.effects.set(i,{deps,cleanup:make()});});}
      export function useEffect(make,deps){effect(make,deps);}
      export function useLayoutEffect(make,deps){effect(make,deps);}
      export function useMemo(make){host().cursor++;return make();}
      export function useCallback(callback){host().cursor++;return callback;}
      // Root callback observations are visible; real provider transitions have DOM coverage.
      export function useContext(){host().cursor++;return true;}
    ` }));
    plugin.onResolve({ filter: /^\.\/session$/ }, args => /(?:api\.ts|catalogChange\.tsx|addFolder\.tsx|indexPage\.tsx)$/.test(args.importer)
      ? { path: 'session', namespace: 'r04-session' } : undefined);
    plugin.onLoad({ filter: /.*/, namespace: 'r04-session' }, () => ({ contents: `
      export function currentSession(){return globalThis.__airkR04Session;}
      export function dropSession(){globalThis.__airkR04Session=null;}
    ` }));
    for (const [file, names] of [['catalogChange', 'ApplyCatalog'], ['addFolder', 'ApplySetup'], ['indexPage', 'MakeSearchable, PolicyPanel']])
      plugin.onLoad({ filter: new RegExp(`${file}\\.tsx$`) }, async args => ({
        contents: `${await readFile(args.path, 'utf8')}\nexport { ${names} };`, loader: 'tsx', resolveDir: dirname(args.path),
      }));
  } }],
});
const actual = await import(`data:text/javascript;base64,${Buffer.from(bundled.outputFiles[0].text).toString('base64')}`);

function failed(code, { handle = false, native = { status: 'retained-native', future: { detail: ['complete', code] } }, status = 503 } = {}) {
  return { status, body: { schema: 'airk-admin/1', ok: false,
    error: { code, class: status === 409 ? 'refused' : 'unavailable', retryable: false, native },
    ...(handle ? { review: token } : {}) } };
}
function succeeded(operation, result, review = undefined) {
  return { status: 200, body: { schema: 'airk-admin/1', ok: true, operation, result, ...(review ? { review } : {}) } };
}
function observed(reply) { return actual.parseEnvelope(reply.status, JSON.stringify(reply.body)); }
const browserView = serviceInstance => ({ kind: 'browser', space: 'service', serviceInstance });
function host(session = browserView('fixture-only')) {
  const hooks = { cursor: 0, slots: [], effects: new Map(), pendingEffects: [] };
  globalThis.__airkR04Hooks = hooks;
  globalThis.__airkR04Session = session;
  const calls = [];
  const replies = [];
  let component = null, props = {}, tree = null, closed = false, scheduled = false;
  const render = (nextComponent, nextProps = {}) => {
    component = nextComponent; props = nextProps;
    hooks.cursor = 0; globalThis.__airkR04Hooks = hooks;
    tree = component(props);
    // Only the exported component runs here; nested VNodes do not mount. Its
    // real subscription and cleanup effects commit after rendering, allowing
    // pending replies to notify a successor without invoking nested auto reads.
    const effects = hooks.pendingEffects.splice(0);
    for (const effect of effects) effect();
    return tree;
  };
  const originalFetch = globalThis.fetch;
  globalThis.fetch = async (url, init) => {
    const operation = String(url).split('/').at(-1);
    const body = JSON.parse(init.body);
    calls.push({ operation, body });
    const reply = replies.shift();
    assert.ok(reply, `unexpected native call ${operation}`);
    assert.equal(operation, reply.operation);
    if (reply.wait) await reply.wait;
    return { status: reply.status, text: async () => JSON.stringify(reply.body) };
  };
  return {
    hooks, calls,
    queue(operation, reply) { replies.push({ operation, ...reply }); },
    render,
    automaticRenders() {
      hooks.schedule = () => {
        if (scheduled || closed) return;
        scheduled = true;
        queueMicrotask(() => {
          scheduled = false;
          if (!closed && component) render(component, props);
        });
      };
    },
    latestTree() { return tree; },
    async idle() {
      const deadline = Date.now() + 5000;
      do {
        await new Promise(resolve => setImmediate(resolve));
        if (!hooks.slots.some(slot => slot?.phase === 'pending')) return;
      } while (Date.now() < deadline);
      assert.fail('actual callback did not finish under observation deadline');
    },
    close() {
      closed = true;
      for (const effect of hooks.effects.values()) effect.cleanup?.();
      hooks.effects.clear();
      globalThis.fetch = originalFetch; delete globalThis.__airkR04Hooks; delete globalThis.__airkR04Session;
    },
  };
}
function nodes(value) {
  if (value == null || typeof value === 'boolean') return [];
  if (Array.isArray(value)) return value.flatMap(nodes);
  if (typeof value !== 'object') return [value];
  return [value, ...nodes(value.props?.children)];
}
function text(value) {
  return nodes(value).map(node => typeof node === 'string' || typeof node === 'number' ? String(node)
    : node.type?.name === 'Text' ? node.props.value : '').join(' ');
}
function resultText(tree) {
  return nodes(tree).filter(node => node?.props?.role === 'alert' || node?.props?.role === 'status')
    .map(text).join(' ');
}
function withoutReview(body) {
  const copy = { ...body };
  delete copy.review;
  return copy;
}
function technical(tree) {
  const disclosure = nodes(tree).find(node => node?.type === 'details');
  assert.equal(disclosure.props.open, undefined);
  assert.equal(nodes(disclosure).find(node => node?.type === 'summary').props.children, 'Details');
  return JSON.parse(nodes(disclosure).find(node => node?.type === 'pre').props.children);
}
function button(tree, label) {
  const found = nodes(tree).find(node => node?.type === 'button' && text(node.props.children).trim() === label);
  assert.ok(found, `actual button ${label}`);
  return found;
}
function done(operation, result) { return { phase: 'done', operation, result, at: 0 }; }
function click(tree, label) {
  const control = button(tree, label);
  assert.notEqual(control.props.disabled, true, `${label} is available`);
  control.props.onClick();
}

test('actual API preserves unknown503/native409 evidence, and failure recovery never becomes an apply review', async () => {
  const f = host();
  try {
    const parsedUnknown = [];
    for (const code of recoveryCases.unknown_codes) {
      const reply = failed(code, { handle: true });
      f.queue('catalog.policy_resume', reply);
      const result = await actual.call('catalog.policy_resume', { catalog_policy_resume: { index_id: indexId, operation_id: operationId } });
      assert.equal(result.kind, 'failed');
      assert.deepEqual(result.envelope, reply.body, code);
      assert.equal(actual.reviewOf(result), null, 'failure handle never authorizes generic apply');
      parsedUnknown.push([code, result]);
    }
    assert.equal(typeof actual.recoveryOf, 'function', 'dedicated receipt-only recovery accessor');
    assert.equal(typeof actual.isUnknownOutcome, 'function', 'shared-fixture-tested semantic predicate');
    for (const [code, result] of parsedUnknown) {
      assert.equal(actual.recoveryOf(result), token, code);
      assert.equal(actual.isUnknownOutcome(result), true, code);
    }
    for (const change of [
      reply => { delete reply.body.review; },
      reply => { reply.body.review = 'short'; },
      reply => { reply.body.review = 'AB'.repeat(16); },
      reply => { reply.body.error.retryable = true; },
      reply => { reply.body.error.class = 'refused'; },
      reply => { reply.status = 409; },
    ]) {
      const reply = failed('catalog_apply_outcome_unknown', { handle: true });
      change(reply);
      assert.equal(actual.recoveryOf(observed(reply)), null, 'invalid/missing failure handle is never promoted');
    }
    for (const code of recoveryCases.not_unknown_codes) {
      const result = observed(failed(code, { handle: true, status: 409 }));
      assert.equal(actual.recoveryOf(result), null, code);
      assert.equal(actual.isUnknownOutcome(result), false, code);
    }
    const capacity = observed(failed('admin_review_capacity', { status: 409 }));
    assert.equal(capacity.kind, 'failed');
    assert.equal(actual.reviewOf(capacity), null);
    assert.equal(actual.recoveryOf(capacity), null);
    const success = observed(succeeded('catalog.preview', { retained: 'complete' }, token));
    assert.equal(actual.reviewOf(success), token);
    assert.equal(actual.recoveryOf(success), null);
  } finally { f.close(); }
});

test('Admin Jobs preserves a supplied retry delay and the complete native refusal', async () => {
  const f = host();
  try {
    const reply = failed('registry_busy', { status: 409, native: { status: 'failure', code: 'registry_busy' } });
    reply.body.error.retryable = true;
    reply.body.error.retry_after_ms = 275;
    const input = { logs: { limit: 32 } };
    f.queue('logs.recent', reply);
    const result = await actual.call('logs.recent', input);
    assert.deepEqual(f.calls, [{ operation: 'logs.recent', body: input }]);
    assert.equal(result.kind, 'failed');
    assert.deepEqual(result.envelope, reply.body);
    const outcome = actual.Outcome({ state: { ...done('logs.recent', result), publicInput: input } });
    assert.match(resultText(outcome), /AIRK is already handling other work/);
    assert.match(resultText(outcome), /Wait at least 1 second/);
    assert.doesNotMatch(resultText(outcome), /registry_busy|logs\.recent|275 ms/);
    assert.deepEqual(technical(outcome), {
      operation: 'logs.recent', observedAt: new Date(0).toISOString(), input,
      response: { kind: 'failed', status: reply.status, envelope: reply.body },
    });
  } finally { f.close(); }
});

test('Admin project log reads preserve every Rust-emitted request and result', async () => {
  const fixture = JSON.parse(await readFile(resolve(repo, 'fixtures/split/i3/scoped_logs.json'), 'utf8'));
  assert.equal(fixture.schema, 'airk.split.admin.scoped-logs/1');
  const space = `prj_${'06'.repeat(16)}`;
  const operation = 'logs.project_recent';
  const f = host({ ...browserView('fixture-only'), space });
  try {
    for (const [index, entry] of fixture.cases.entries()) {
      f.queue(operation, { status: entry.status, body: entry.envelope });
      const result = await actual.callProject(space, operation, entry.body);
      assert.deepEqual(f.calls[index], { operation, body: entry.body }, entry.name);
      assert.deepEqual(result, { kind: entry.envelope.ok ? 'ok' : 'failed',
        status: entry.status, envelope: entry.envelope }, entry.name);
      if (entry.name === 'registry_busy') {
        const outcome = actual.Outcome({ state: { ...done(operation, result), publicInput: entry.body } });
        assert.match(resultText(outcome), /Wait at least 1 second/);
        assert.doesNotMatch(resultText(outcome), /registry_busy|logs\.project_recent|100 ms/);
        assert.deepEqual(technical(outcome), {
          operation, observedAt: new Date(0).toISOString(), input: entry.body,
          response: { kind: 'failed', status: entry.status, envelope: entry.envelope },
        });
      }
    }
  } finally { f.close(); }
});

test('Outcome treats an unrecognised receipt state as unconfirmed before calling any success projection', () => {
  const operation = 'catalog.apply';
  const reply = succeeded(operation, { count: 2 });
  reply.body.request = { state: 'finishing', nonce: token };
  const tree = actual.Outcome({
    state: done(operation, observed(reply)),
    description: { title: 'Apply change', pending: 'Applying…', success() { assert.fail('unrecognised receipt state reached success'); } },
  });
  assert.match(resultText(tree), /Change could not be confirmed/);
  assert.doesNotMatch(resultText(tree), /finishing|completed/i);
  assert.deepEqual(technical(tree).response, { kind: 'ok', status: reply.status, envelope: reply.body });
});

test('Outcome retains the bounded transport diagnostic only in Details', () => {
  const result = { kind: 'transport', status: 502, message: 'HTTP 502 without an admin envelope.' };
  const tree = actual.Outcome({ state: done('logs.recent', result) });
  assert.doesNotMatch(resultText(tree), /502|admin envelope/);
  assert.deepEqual(technical(tree).response, result);
});

test('actual Outcome explains unknown recovery without completed progress and retains complete native evidence', () => {
  const f = host();
  try {
    const reply = failed('catalog_apply_outcome_unknown', { handle: true });
    const tree = actual.Outcome({ state: done('catalog.policy_resume', observed(reply)) });
    assert.match(resultText(tree), /Change could not be confirmed/);
    assert.match(resultText(tree), /Check the original request/, 'actionable unknown guidance');
    assert.doesNotMatch(resultText(tree), /Request .*completed|Completed\.|catalog_apply_outcome_unknown/);
    assert.deepEqual(technical(tree).response, { kind: 'failed', status: reply.status, envelope: withoutReview(reply.body) });
    assert.deepEqual(technical(tree).omittedFields, ['response.envelope.review']);
    const disclosure = nodes(tree).find(node => node?.type === 'details');
    assert.match(text(disclosure), /Session review tokens are excluded/);
    assert.ok(!text(disclosure).includes(token));
  } finally { f.close(); }
});

for (const [name, component, props, operation, label] of [
  ['catalog', 'ApplyCatalog', { token, staged: { request: { independent: true }, previewDigest: '03'.repeat(32) }, confirm: null, label: 'Apply', onReviewAgain() {}, onHeld() {}, onApplied() { assert.fail('unknown catalog apply progressed'); } }, 'catalog.apply', 'Apply'],
  ['setup', 'ApplySetup', { token, draft: {}, onRefresh() {}, onActivity() {}, onReviewAgain() {}, onCancel() {} }, 'catalog.index_setup_apply', 'Add folder'],
]) {
  test(`actual ${name} apply exposes original receipt for every typed unknown and never treats it accepted`, async () => {
    for (const code of recoveryCases.unknown_codes) {
      const f = host();
      try {
        f.queue(operation, failed(code));
        let tree = f.render(actual[component], props);
        click(tree, label);
        await f.idle();
        tree = f.render(actual[component], props);
        const receiptOperation = name === 'setup' ? 'catalog.index_setup_receipt' : 'catalog.receipt';
        f.queue(receiptOperation, succeeded(receiptOperation, { complete: 'receipt' }));
        const controls = name === 'setup'
          ? actual.Outcome(nodes(tree).find(node => node?.type === actual.Outcome && node.props.state.phase === 'done').props)
          : tree;
        click(controls, 'Check original request');
        await f.idle();
        assert.equal(f.calls.length, 2, code);
        assert.equal(f.calls[1].operation, receiptOperation);
        assert.equal(f.calls[1].body.review, token, 'original reviewed identity');
        assert.doesNotMatch(text(tree), /was accepted/);
      } finally { f.close(); }
    }
  });
}

test('setup Apply displays definitive refusal reasons', async () => {
  for (const [code, reason, native] of [
    ['index_name_conflict', /An existing index already uses this name/,
      { status: 'catalog_index_name_conflict', code: 'index_name_conflict', index_id: indexId }],
    ['index_setup_already_registered', /storage folder already belongs to an index/],
    ['catalog_revision_changed', /A project or an index was changed after this review, so nothing was added/],
    ['index_setup_storage_occupied', /already holds other files/],
  ]) {
    const f = host();
    try {
      const props = { token, draft: {}, onRefresh() {}, onActivity() {}, onReviewAgain() {} };
      f.queue('catalog.index_setup_apply', failed(code, { status: 409, native }));
      click(f.render(actual.ApplySetup, props), 'Add folder');
      await f.idle();
      const tree = f.render(actual.ApplySetup, props);
      assert.match(text(tree), reason);
      assert.doesNotMatch(text(tree), /Check original request|was accepted/);
      assert.equal(f.calls.length, 1);
    } finally { f.close(); }
  }
});

for (const row of recoveryCases.applicability.filter(row => row.receipt !== null)) {
  test(`actual ${row.operation} unknown offers only ${row.receipt} using its recovery handle`, async () => {
    const f = host();
    try {
      const component = actual.PolicyPanel;
      const props = policyProps;
      let tree = f.render(component, props);
      tree = await observePolicy(f, props, operationId);
      f.queue(row.operation, failed('catalog_apply_outcome_unknown', { handle: true }));
      click(tree, 'Resume policy change');
      await f.idle();
      tree = f.render(component, props);
      f.queue(row.receipt, succeeded(row.receipt, { independent: 'receipt' }));
      click(tree, 'Check original request');
      await f.idle();
      assert.deepEqual(f.calls.map(call => call.operation), [row.operation, row.receipt]);
      assert.equal(f.calls[1].body.review, token);
      assert.equal(actual.reviewOf(observed(failed('catalog_apply_outcome_unknown', { handle: true }))), null);
    } finally { f.close(); }
  });
}

for (const stage of ['create', 'member']) {
  test(`actual Make this folder searchable stops at typed unknown ${stage} apply and keeps its original receipt`, async () => {
    for (const code of recoveryCases.unknown_codes) {
      const f = host();
      try {
        const props = { index: { id: indexId, name: 'Docs' }, memberCount: 0,
          onChanged() { assert.fail('unknown Make this folder searchable progressed'); } };
        const page = items => ({ status: 'catalog_page', page: { revision: 3, items, continuation: null } });
        const projectId = `prj_${'09'.repeat(16)}`;
        f.queue('catalog.page', succeeded('catalog.page', page([{ kind: 'source', value: {
          id: `src_${'08'.repeat(16)}`, index_id: indexId, enabled: true,
        } }])));
        f.queue('catalog.page', succeeded('catalog.page', page(stage === 'create' ? [] : [{ kind: 'project', value: {
          id: projectId, name: 'Docs', scope_revision: 1,
        } }])));
        if (stage === 'member') {
          f.queue('catalog.page', succeeded('catalog.page', page([])));
          f.queue('catalog.detail', succeeded('catalog.detail', { status: 'catalog_detail', detail: {
            revision: 3, item: { kind: 'project', value: { id: projectId, name: 'Docs', scope_revision: 1 } },
          } }));
        }
        f.queue('catalog.preview', succeeded('catalog.preview', nativeCases.review.response, token));
        f.queue('catalog.apply', failed(code));
        click(f.render(actual.MakeSearchable, props), 'Make this folder searchable');
        await f.idle();
        const tree = f.render(actual.MakeSearchable, props);
        assert.equal(f.calls.at(-1).operation, 'catalog.apply', 'never advance after unknown');
        assert.doesNotMatch(text(tree), /The Workbench and your agents can search this folder in the project/);
        f.queue('catalog.receipt', succeeded('catalog.receipt', { retained: 'complete receipt' }));
        click(tree, 'Check original request');
        await f.idle();
        assert.equal(f.calls.at(-1).operation, 'catalog.receipt');
        assert.equal(f.calls.at(-1).body.review, token);
      } finally { f.close(); }
    }
  });
}

test('actual accepted/completed controls preserve success progression and ordinary review tokens', async () => {
  for (const name of ['job_accepted', 'catalog_completed']) {
    const native = nativeCases.cases.find(row => row.name === name).response;
    const f = host();
    try {
      let added = 0;
      const props = { token, draft: {}, onAdded() { added++; }, onReviewAgain() {} };
      const reply = name === 'catalog_completed' ? succeeded('catalog.index_setup_apply', {
        status: 'catalog_index_setup_applied', index_id: indexId, receipt: { stage: 'ready' },
      }) : succeeded('catalog.index_setup_apply', native);
      reply.body.request = { nonce: token, state: name === 'job_accepted' ? 'accepted' : 'completed' };
      f.queue('catalog.index_setup_apply', reply);
      click(f.render(actual.ApplySetup, props), 'Add folder');
      await f.idle();
      const tree = f.render(actual.ApplySetup, props);
      if (name === 'catalog_completed') {
        assert.equal(tree.type.name, 'FolderAdded', 'a finished receipt replaces the review');
        assert.equal(tree.props.indexId, indexId);
        assert.equal(added, 1);
        continue;
      }
      const visible = actual.Outcome(nodes(tree).find(node => node?.type === actual.Outcome && node.props.state.phase === 'done').props);
      assert.match(text(visible), /Folder request accepted/);
      assert.ok(button(tree, 'Check original request'));
      assert.equal(added, 0);
    } finally { f.close(); }
  }
});

test('actual expired policy receipt guidance never replays the generating mutation', async () => {
  for (const component of [actual.PolicyPanel]) {
    const f = host();
    try {
      // useCall occupies state/ref pairs: status, generated mutation, receipt.
      f.hooks.slots[4] = done('receipt', observed(failed('admin_review_unknown', { status: 409 })));
      const tree = f.render(component, policyProps);
      const hints = nodes(tree).filter(node => node?.type?.name === 'ReviewHint');
      for (const hint of hints) {
        const rendered = hint.type(hint.props);
        for (const control of nodes(rendered).filter(node => node?.type === 'button')) control.props.onClick();
      }
      await f.idle();
      assert.ok(f.calls.every(call => call.operation !== 'catalog.policy_resume'), 'expired receipt is not permission to regenerate');
      assert.doesNotMatch(hints.map(hint => text(hint.type(hint.props))).join(' '), /run the review again/i);
      const receiptOutcomes = nodes(tree).filter(node => node?.type?.name === 'Outcome'
        && node.props.state?.phase === 'done' && node.props.state.result?.envelope?.error?.code === 'admin_review_unknown');
      assert.ok(receiptOutcomes.length > 0, 'expired receipt remains visible');
      assert.doesNotMatch(receiptOutcomes.map(node => text(node.type(node.props))).join(' '), /run the review again/i, 'receipt-only Outcome never recommends mutation review/replay');
    } finally { f.close(); }
  }
});

test('native unknown/busy controls use the reviewed source evidence roster', () => {
  assert.ok(nativeCases.cases.some(row => row.name === 'catalog_unknown'));
  assert.ok(nativeCases.cases.some(row => /busy/.test(row.name)));
  for (const row of nativeCases.cases) {
    assert.ok(row.response && typeof row.response.status === 'string', row.name);
  }
});

test('custody policy recovery keeps submitted intent after form edits and cannot mint a new key while unresolved', async () => {
  const f = host();
  try {
    const known = receiptCase('policy_known_accepted');
    const missing = receiptCase('policy_receipt_missing');
    assert.equal(known.expect.resolved, true);
    assert.equal(missing.expect.resolved, false);
    const props = policyProps;
    const original = known.request.catalog_policy_resume.operation_id;
    const replacement = '09'.repeat(16);
    let tree = f.render(actual.PolicyPanel, props);
    tree = await observePolicy(f, props, original);
    f.queue('catalog.policy_resume', failed('catalog_apply_outcome_unknown', { handle: true }));
    click(tree, 'Resume policy change');
    button(tree, 'Resume policy change').props.onClick(); // The same captured callback before rerender.
    await f.idle();
    assert.equal(f.calls.filter(call => call.operation === 'catalog.policy_resume').length, 1, 'reserve submitted intent synchronously before awaiting');
    assert.deepEqual(f.calls[0].body, known.request, 'the original method comes from the independently typed native case');
    tree = f.render(actual.PolicyPanel, props);
    tree = await observePolicy(f, props, replacement);
    assert.equal(button(tree, 'Resume policy change').props.disabled, true, 'new generating mutation stays locked');
    for (const result of [missing.expect.native,
      { ...known.expect.native, expired: true },
      { ...known.expect.native, operation_id: replacement },
    ]) {
      f.queue('catalog.policy_resume_receipt', succeeded('catalog.policy_resume_receipt', result));
      click(tree, 'Check original request');
      await f.idle();
      assert.deepEqual(f.calls.at(-1).body, { method: { catalog_policy_resume_receipt: {
        index_id: indexId, operation_id: original,
      } }, review: token }, 'receipt is bound to submitted A, never edited B');
      tree = f.render(actual.PolicyPanel, props);
      assert.equal(button(tree, 'Resume policy change').props.disabled, true, 'null/expired/mismatched receipt is not resolution');
    }
    f.queue(known.operation, succeeded(known.operation, known.expect.native));
    click(tree, 'Check original request');
    await f.idle();
    tree = f.render(actual.PolicyPanel, props);
    assert.notEqual(button(tree, 'Resume policy change').props.disabled, true, 'immutable matching acceptance acknowledges the original request');
    assert.equal(f.calls.filter(call => call.operation === 'catalog.policy_resume').length, 1, 'known acknowledgment never auto-replays');
    f.queue('catalog.policy_resume', failed('admin_review_capacity', { status: 409 }));
    click(tree, 'Resume policy change');
    await f.idle();
    assert.deepEqual(f.calls.at(-1).body, { catalog_policy_resume: { index_id: indexId, operation_id: replacement } }, 'only a new explicit action may submit edited B');
    tree = f.render(actual.PolicyPanel, props);
    const capacityOutcome = nodes(tree).find(node => node?.type?.name === 'Outcome'
      && node.props.state?.result?.envelope?.error?.code === 'admin_review_capacity');
    assert.ok(capacityOutcome, 'capacity refusal remains visible');
    const capacityText = resultText(capacityOutcome.type(capacityOutcome.props));
    assert.match(capacityText, /not sent|no (new )?operation/i);
    assert.match(capacityText, /receipt/i);
    assert.doesNotMatch(capacityText, /new session|log.?out|sign.?out/i, 'custody is not discarded as a retry shortcut');
    f.queue(known.operation, succeeded(known.operation, known.expect.native));
    click(tree, 'Check original request');
    await f.idle();
    assert.deepEqual(f.calls.at(-1).body, { method: { catalog_policy_resume_receipt: {
      index_id: indexId, operation_id: original,
    } }, review: token }, 'capacity refusal does not discard the previous held receipt');
    assert.deepEqual(f.calls.map(call => call.operation), ['catalog.policy_resume',
      'catalog.policy_resume_receipt', 'catalog.policy_resume_receipt', 'catalog.policy_resume_receipt', 'catalog.policy_resume_receipt', 'catalog.policy_resume', 'catalog.policy_resume_receipt']);
  } finally { f.close(); }
});

test('custody Make this folder searchable cannot generate fresh preview identities while original unknown remains unresolved', async () => {
  // The service answers a late registry reply as a refusal.
  const late = failed('registry_response_unknown_retry_with_key', { status: 409 });
  for (const [stage, unconfirmed] of ['create', 'member'].flatMap(stage => [failed('catalog_apply_outcome_unknown'), late].map(reply => [stage, reply]))) {
    const f = host();
    try {
      let refreshed = 0;
      const props = { index: { id: indexId, name: 'Docs' }, memberCount: 0, onChanged() { refreshed++; } };
      const page = items => ({ status: 'catalog_page', page: { revision: 3, items, continuation: null } });
      const projectId = `prj_${'09'.repeat(16)}`;
      f.queue('catalog.page', succeeded('catalog.page', page([{ kind: 'source', value: {
        id: `src_${'08'.repeat(16)}`, index_id: indexId, enabled: true, canonical_path: 'C:/Projects/Field Notes',
      } }])));
      f.queue('catalog.page', succeeded('catalog.page', page(stage === 'create' ? [] : [{ kind: 'project', value: {
        id: projectId, name: 'Docs', scope_revision: 1,
      } }])));
      if (stage === 'member') {
        f.queue('catalog.page', succeeded('catalog.page', page([])));
        f.queue('catalog.detail', succeeded('catalog.detail', { status: 'catalog_detail', detail: {
          revision: 3, item: { kind: 'project', value: { id: projectId, name: 'Docs', scope_revision: 1 } },
        } }));
      }
      f.queue('catalog.preview', succeeded('catalog.preview', nativeCases.review.response, token));
      f.queue('catalog.apply', unconfirmed);
      click(f.render(actual.MakeSearchable, props), 'Make this folder searchable');
      await f.idle();
      let tree = f.render(actual.MakeSearchable, props);
      assert.equal(button(tree, 'Make this folder searchable').props.disabled, true, 'do not restart the auto-apply chain');
      const progress = nodes(tree).find(node => node?.type === 'ul' && node.props.role === 'status');
      assert.match(text(progress), /1 folder found/);
      const selectedFolders = nodes(progress).find(node => node?.props?.['aria-label'] === 'Folders to search');
      assert.equal(text(selectedFolders).trim(), 'C:/Projects/Field Notes');
      assert.doesNotMatch(text(progress), /catalog revision|prj_|src_/);
      const technical = nodes(tree).find(node => node?.type?.name === 'MoreDetails');
      assert.equal(technical.props.open, undefined);
      if (stage === 'member') assert.match(text(progress), /Using the empty project "Docs" from an earlier attempt/);
      assert.equal(refreshed, 0);
      const label = 'Check original request';
      const known = nativeCases.cases.find(row => row.name === 'catalog_completed').expect.native.receipt;
      for (const result of [
        { status: 'catalog_receipt', receipt: null },
        { status: 'catalog_receipt', receipt: { ...known, request_digest: '07'.repeat(32) } },
      ]) {
        f.queue('catalog.receipt', succeeded('catalog.receipt', result));
        click(tree, label);
        await f.idle();
        tree = f.render(actual.MakeSearchable, props);
        assert.equal(button(tree, 'Make this folder searchable').props.disabled, true, 'absent/mismatched receipt is not permission to regenerate');
        assert.equal(refreshed, 0);
      }
      f.queue('catalog.receipt', succeeded('catalog.receipt', { status: 'catalog_receipt', receipt: known }));
      click(tree, label);
      await f.idle();
      tree = f.render(actual.MakeSearchable, props);
      assert.equal(f.calls.filter(call => call.operation === 'catalog.preview').length, 1, 'receipt never auto-reviews');
      assert.equal(f.calls.filter(call => call.operation === 'catalog.apply').length, 1, 'receipt never auto-applies');
      if (stage === 'create') {
        assert.notEqual(button(tree, 'Make this folder searchable').props.disabled, true, 'known CREATE acknowledgment allows an explicit reread/review');
        assert.equal(refreshed, 0);
        f.queue('catalog.page', succeeded('catalog.page', page([])));
        click(tree, 'Make this folder searchable');
        await f.idle();
        assert.equal(f.calls.at(-1).operation, 'catalog.page', 'only explicit Go starts the next observation');
      } else {
        assert.equal(refreshed, 1, 'known MEMBERSHIP acknowledgment refreshes the actual library');
        assert.match(text(tree), /The Workbench and your agents can search this folder in the project/);
        const go = nodes(tree).find(node => node?.type === 'button' && text(node.props.children).trim() === 'Make this folder searchable');
        assert.ok(!go || go.props.disabled === true, 'finished membership cannot start another set before refresh');
      }
    } finally { f.close(); }
  }
});

test('review-boundary a known refusal publishes a render after releasing synchronous admission', async () => {
  const f = host();
  try {
    const props = policyProps;
    let tree = f.render(actual.PolicyPanel, props);
    tree = await observePolicy(f, props, operationId);
    f.automaticRenders();
    f.queue('catalog.policy_resume', failed('admin_review_capacity', { status: 409 }));
    click(tree, 'Resume policy change');
    await f.idle();
    // No manual render or user interaction: observe the tree published by the
    // real useCall setter before/after its caller's await continuation.
    assert.notEqual(button(f.latestTree(), 'Resume policy change').props.disabled, true,
      'known no-effect refusal must release pending presentation as well as the admission ref');
    assert.equal(f.calls.length, 1);
  } finally { f.close(); }
});

test('review-boundary a new held request never presents a previous receipt as its own', async () => {
  const f = host();
  try {
    const known = receiptCase('policy_known_accepted');
    const original = known.request.catalog_policy_resume.operation_id;
    const next = '09'.repeat(16);
    const props = policyProps;
    let tree = f.render(actual.PolicyPanel, props);
    tree = await observePolicy(f, props, original);
    f.queue('catalog.policy_resume', failed('catalog_apply_outcome_unknown', { handle: true }));
    click(tree, 'Resume policy change');
    await f.idle();
    tree = f.render(actual.PolicyPanel, props);
    f.queue(known.operation, succeeded(known.operation, known.expect.native));
    click(tree, 'Check original request');
    await f.idle();
    tree = f.render(actual.PolicyPanel, props);
    const visibleReceipt = current => nodes(current).filter(node => node?.type?.name === 'Outcome'
      && node.props.state?.phase === 'done' && node.props.state.operation === known.operation);
    assert.equal(visibleReceipt(tree).length, 1, 'legitimate A receipt survives its immutable held-state acknowledgment clone');
    tree = await observePolicy(f, props, next);
    const unknownB = failed('catalog_apply_outcome_unknown', { handle: true });
    unknownB.body.review = '6e'.repeat(16);
    f.queue('catalog.policy_resume', unknownB);
    click(tree, 'Resume policy change');
    await f.idle();
    tree = f.render(actual.PolicyPanel, props);
    assert.doesNotMatch(resultText(tree), new RegExp(next), 'the opaque request identity stays out of the ordinary view');
    assert.deepEqual(f.calls.at(-1).body, { catalog_policy_resume: { index_id: indexId, operation_id: next } });
    assert.equal(visibleReceipt(tree).length, 0, 'A receipt is not rendered beneath the B receipt caption');
    assert.equal(f.calls.filter(call => call.operation === 'catalog.policy_resume').length, 2);
  } finally { f.close(); }
});

test('review-boundary generated callbacks require the same live session before dispatch and after reply', async () => {
  const f = host();
  try {
    const props = policyProps;
    let tree = f.render(actual.PolicyPanel, props);
    tree = await observePolicy(f, props, operationId);
    const stale = button(tree, 'Resume policy change').props.onClick;
    globalThis.__airkR04Session = browserView('replacement-B');
    f.queue('catalog.policy_resume', failed('admin_review_capacity', { status: 409 }));
    stale();
    await f.idle();
    assert.equal(f.calls.length, 0, 'A callback cannot submit an A intent using the new B session');
  } finally { f.close(); }

  const g = host();
  try {
    const props = policyProps;
    let release;
    const wait = new Promise(resolve => { release = resolve; });
    let tree = g.render(actual.PolicyPanel, props);
    tree = await observePolicy(g, props, operationId);
    g.queue('catalog.policy_resume', { ...failed('catalog_apply_outcome_unknown', { handle: true }), wait });
    click(tree, 'Resume policy change');
    assert.equal(g.calls.length, 1, 'A was sent before the session changed');
    globalThis.__airkR04Session = browserView('replacement-B');
    release();
    await g.idle();
    tree = g.render(actual.PolicyPanel, props);
    assert.equal(button(tree, 'Check original request').props.disabled, true,
      'a late A response cannot establish held receipt custody in B before the keyed parent commits');
    assert.doesNotMatch(text(tree), /Original source policy request/);
  } finally { g.close(); }
});

// A fresh hook host discards all component state/refs, as a keyed remount does.
// Reuse the exact session object: a new default host session would hide this
// custody boundary. These are actual callbacks, not DOM lifecycle qualification.
async function observePolicy(host, props, operationId, { application = null, state = 'failed' } = {}) {
  host.queue('catalog.policy_status', succeeded('catalog.policy_status',
    { status: 'catalog_policy_status', index_id: props.indexId, snapshot: { operation_id: operationId, application },
      job: { state } }));
  const rendered = host.render(actual.PolicyPanel, props);
  click(rendered, 'Check source policy');
  await host.idle();
  const read = host.calls.pop();
  assert.deepEqual(read, { operation: 'catalog.policy_status', body: { catalog_policy_status: { index_id: props.indexId } } });
  return host.render(actual.PolicyPanel, props);
}
test('source policy resume is available only for unfinished work in a retryable phase', async () => {
  const f = host();
  try {
    const props = policyProps;
    const operationId = '59'.repeat(16);
    for (const [state, application, available] of [
      ['failed', null, true], ['canceled', null, true], ['running', null, false],
      ['succeeded', { physical_cleanup_pending: true }, true],
      ['succeeded', { physical_cleanup_pending: false }, false],
      ['failed', { physical_cleanup_pending: false }, false],
    ]) {
      const tree = await observePolicy(f, props, operationId, { state, application });
      const choice = nodes(tree).find(node => node?.type === 'button' && text(node.props.children).trim() === 'Resume policy change');
      assert.equal(choice !== undefined, available, state + ' with ' + JSON.stringify(application));
      if (choice) assert.equal(choice.props.disabled, false);
    }
  } finally { f.close(); }
});
function generatingControl(tree) {
  return button(tree, 'Resume policy change');
}
function invokeGenerating(tree) {
  const control = generatingControl(tree);
  assert.ok(control);
  control.props.onClick();
}
for (const kind of ['policy']) test(`R17 actual ${kind} component recovers original preparation only; READY cannot unlock or resubmit`, async () => {
  const f = host(browserView(kind));
  try {
    const operation = 'catalog.policy_resume';
    const known = receiptCase('policy_known_accepted');
    const method = known.request.catalog_policy_resume;
    const component = actual.PolicyPanel, props = policyProps;
    let tree = f.render(component, props); tree = await observePolicy(f, props, method.operation_id);
    const preparation = { preparation: token, receipt_operation: known.operation };
    f.queue(operation, succeeded(operation, preparation));
    f.queue(operation, failed('service_request_outcome_unknown', { handle: true }));
    invokeGenerating(tree); await f.idle(); tree = f.render(component, props);
    assert.equal(generatingControl(tree).props.disabled, true);
    tree = await observePolicy(f, props, '09'.repeat(16));
    const label = 'Check original request';
    f.queue(operation, succeeded(operation, preparation)); click(tree, label); await f.idle();
    tree = f.render(component, props); assert.equal(generatingControl(tree).props.disabled, true, 'READY is not a completed mutation');
    f.queue(operation, succeeded(operation, known.expect.native));
    f.queue(operation, succeeded(operation, { acknowledged: token }));
    click(tree, label); await f.idle(); tree = f.render(component, props);
    assert.notEqual(generatingControl(tree).props.disabled, true, 'native-known original outcome resolves custody');
    assert.deepEqual(f.calls, [
      { operation, body: known.request }, { operation, body: { prepared: token } },
      { operation, body: { recover: token } }, { operation, body: { recover: token } }, { operation, body: { acknowledged: token } },
    ]);
    assert.ok(nodes(tree).some(node => JSON.stringify(node?.props?.state?.result?.envelope?.result) === JSON.stringify(known.expect.native)), 'complete positive native receipt remains visible');
  } finally { f.close(); }
});
test('R17 actual Outcome distinguishes retained READY storage refusal from unknown submitted effects', async () => {
  const f = host(browserView('storage-refusal'));
  const storage = window.sessionStorage, originalSet = storage.setItem;
  try {
    storage.setItem = () => { throw Error('quota'); };
    const operation = 'catalog.policy_resume', acknowledgment = succeeded(operation, { preparation: token, receipt_operation: 'catalog.policy_resume_receipt' });
    f.queue(operation, acknowledgment);
    const result = await actual.call(operation, receiptCase('policy_known_accepted').request);
    assert.equal(f.calls.length, 1, 'the generated mutation was never submitted');
    assert.equal(actual.isUnknownOutcome(result), true, 'retained preparation still blocks regeneration');
    const tree = actual.Outcome({ state: done(operation, result) });
    assert.match(resultText(tree), /This attempt was not submitted/);
    assert.match(resultText(tree), /earlier unresolved request/);
    assert.doesNotMatch(resultText(tree), /Change could not be confirmed|5f5f5f5f|catalog\.policy_resume/);
    assert.deepEqual(technical(tree).preparation, actual.parseEnvelope(200, JSON.stringify(acknowledgment.body)),
      'complete native preparation acknowledgment is retained in the collapsed disclosure');
  } finally { storage.setItem = originalSet; f.close(); }
});
async function waitForCalls(f, count) {
  const deadline = Date.now() + 5000;
  while (f.calls.length < count && Date.now() < deadline) await new Promise(resolve => setImmediate(resolve));
  assert.equal(f.calls.length, count, 'observed native admission under deadline');
}

for (const kind of ['policy']) {
  for (const phase of ['unknown', 'pending']) {
    test(`remount ${kind} ${phase} retains original intent and receipt in the same session`, async () => {
      const session = browserView('shared-remount-session');
      let f = host(session);
      let release;
      try {
        const known = receiptCase('policy_known_accepted');
        const method = known.request.catalog_policy_resume;
        const operation = 'catalog.policy_resume';
        const component = actual.PolicyPanel;
        const props = policyProps;
        const replacement = '09'.repeat(16);
        let tree = f.render(component, props);
        tree = await observePolicy(f, props, method.operation_id);
        const wait = phase === 'pending' ? new Promise(resolve => { release = resolve; }) : undefined;
        f.queue(operation, { ...failed('catalog_apply_outcome_unknown', { handle: true }), wait });
        invokeGenerating(tree);
        assert.equal(f.calls.length, 1);
        assert.deepEqual(f.calls[0].body, known.request);
        if (phase === 'unknown') await f.idle();
        const originalHost = f;
        f.close();
        f = host(session);
        tree = f.render(component, props);
        tree = await observePolicy(f, props, replacement);
        assert.equal(generatingControl(tree).props.disabled, true, 'remount cannot discard pending/unknown admission');
        invokeGenerating(tree); // Exercise the guard even without the disabled UI.
        assert.equal(f.calls.length, 0, 'edited successor intent cannot mint a new request');
        if (release) {
          release();
          await originalHost.idle();
          tree = f.render(component, props);
        }
        const label = 'Check original request';
        f.queue(known.operation, succeeded(known.operation, known.expect.native));
        click(tree, label);
        await f.idle();
        const receiptMethod = { catalog_policy_resume_receipt: { index_id: indexId, operation_id: method.operation_id } };
        assert.deepEqual(f.calls, [{ operation: known.operation, body: { method: receiptMethod, review: token } }],
          'the successor reads original A with its original handle, never edited B');
        tree = f.render(component, props);
        assert.notEqual(generatingControl(tree).props.disabled, true, 'matching immutable receipt resolves original custody');
        f.close();
        f = host(browserView('separate-session'));
        tree = f.render(component, props);
        tree = await observePolicy(f, props, replacement);
        assert.notEqual(generatingControl(tree).props.disabled, true, 'another session has independent admission');
        assert.equal(button(tree, label).props.disabled, true, 'another session cannot read A through the old handle');
        assert.equal(f.calls.length, 0);
      } finally { release?.(); f.close(); }
    });
  }
}

function queueReadableApply(f, stage, applyReply) {
  const page = items => ({ status: 'catalog_page', page: { revision: 3, items, continuation: null } });
  const projectId = `prj_${'09'.repeat(16)}`;
  f.queue('catalog.page', succeeded('catalog.page', page([{ kind: 'source', value: {
    id: `src_${'08'.repeat(16)}`, index_id: indexId, enabled: true,
  } }])));
  f.queue('catalog.page', succeeded('catalog.page', page(stage === 'create' ? [] : [{ kind: 'project', value: {
    id: projectId, name: 'Docs', scope_revision: 1,
  } }])));
  if (stage === 'member') {
    f.queue('catalog.page', succeeded('catalog.page', page([])));
    f.queue('catalog.detail', succeeded('catalog.detail', { status: 'catalog_detail', detail: {
      revision: 3, item: { kind: 'project', value: { id: projectId, name: 'Docs', scope_revision: 1 } },
    } }));
  }
  f.queue('catalog.preview', succeeded('catalog.preview', nativeCases.review.response, token));
  f.queue('catalog.apply', applyReply);
}

for (const stage of ['create', 'member']) {
  for (const phase of ['unknown', 'pending']) {
    test(`remount Make this folder searchable ${stage} ${phase} retains reviewed identity and blocks a new preview`, async () => {
      const session = browserView('shared-readable-remount');
      let f = host(session);
      let release;
      try {
        const props = { index: { id: indexId, name: 'Docs' }, memberCount: 0,
          onChanged() { assert.fail('unresolved remount must not report readable'); } };
        const wait = phase === 'pending' ? new Promise(resolve => { release = resolve; }) : undefined;
        queueReadableApply(f, stage, { ...failed('catalog_apply_outcome_unknown'), wait });
        click(f.render(actual.MakeSearchable, props), 'Make this folder searchable');
        await waitForCalls(f, stage === 'create' ? 4 : 6);
        assert.equal(f.calls.at(-1).operation, 'catalog.apply');
        assert.equal(f.calls.at(-1).body.review, token);
        if (phase === 'unknown') await f.idle();
        const originalHost = f;
        f.close();
        f = host(session);
        const renamed = { ...props, index: { ...props.index, name: 'Edited name after remount' } };
        let tree = f.render(actual.MakeSearchable, renamed);
        assert.equal(button(tree, 'Make this folder searchable').props.disabled, true, 'same index remount cannot discard pending/unknown chain');
        button(tree, 'Make this folder searchable').props.onClick();
        assert.equal(f.calls.length, 0, 'changed name does not start catalog reads or mint another preview');
        if (release) {
          release();
          await originalHost.idle();
          tree = f.render(actual.MakeSearchable, renamed);
        }
        const label = 'Check original request';
        f.queue('catalog.receipt', succeeded('catalog.receipt', { status: 'catalog_receipt', receipt: null }));
        click(tree, label);
        await f.idle();
        assert.deepEqual(f.calls, [{ operation: 'catalog.receipt', body: { method: { catalog_receipt: {} }, review: token } }],
          'remount retains original apply review, not a newly generated identity');
        tree = f.render(actual.MakeSearchable, renamed);
        assert.equal(button(tree, 'Make this folder searchable').props.disabled, true, 'missing original receipt leaves remounted chain locked');
        f.close();
        f = host(browserView('separate-readable-session'));
        tree = f.render(actual.MakeSearchable, renamed);
        assert.notEqual(button(tree, 'Make this folder searchable').props.disabled, true, 'new session has independent admission');
        assert.equal(nodes(tree).some(node => node?.type === 'button' && text(node.props.children).trim() === label), false,
          'new session cannot inherit the old receipt handle');
        assert.equal(f.calls.length, 0);
      } finally { release?.(); f.close(); }
    });
  }
}

for (const kind of ['policy', 'readable']) {
  test(`remount subscription ${kind} publishes a pending predecessor reply to the mounted successor`, async () => {
    const session = browserView('subscription-remount-session');
    let f = host(session);
    let release;
    try {
      const component = kind === 'policy' ? actual.PolicyPanel : actual.MakeSearchable;
      const props = kind === 'readable' ? { index: { id: indexId, name: 'Docs' }, memberCount: 0,
        onChanged() { assert.fail('unknown predecessor cannot complete the workflow'); } } : policyProps;
      const wait = new Promise(resolve => { release = resolve; });
      let tree = f.render(component, props);
      if (kind === 'readable') {
        queueReadableApply(f, 'create', { ...failed('catalog_apply_outcome_unknown'), wait });
        click(tree, 'Make this folder searchable');
        await waitForCalls(f, 4);
      } else {
        tree = await observePolicy(f, props, operationId);
        f.queue('catalog.policy_resume',
          { ...failed('catalog_apply_outcome_unknown', { handle: true }), wait });
        invokeGenerating(tree);
        assert.equal(f.calls.length, 1);
      }
      const originalHost = f;
      f.close();
      f = host(session);
      f.automaticRenders();
      f.render(component, props);
      release();
      await originalHost.idle();
      await f.idle();
      // No explicit render after release: actual subscriptions must notify B.
      tree = f.latestTree();
      const label = 'Check original request';
      assert.notEqual(button(tree, label).props.disabled, true, 'the successor publishes the original recovery handle');
      const receiptOperation = kind === 'policy' ? 'catalog.policy_resume_receipt' : 'catalog.receipt';
      f.queue(receiptOperation, succeeded(receiptOperation, kind === 'readable'
        ? { status: 'catalog_receipt', receipt: null }
        : receiptCase('policy_receipt_missing').expect.native));
      click(tree, label);
      await f.idle();
      assert.equal(f.calls.length, 1, 'notification never starts a new generating mutation');
      assert.equal(f.calls[0].body.review, token);
      assert.equal(f.calls[0].operation, receiptOperation);
    } finally { release?.(); f.close(); }
  });
}

for (const kind of ['policy']) {
  test(`remount settled ${kind} custody is reclaimed after its final subscriber closes`, async () => {
    const session = browserView('settled-remount-session');
    let f = host(session);
    try {
      const known = receiptCase('policy_known_accepted');
      const method = known.request.catalog_policy_resume;
      const component = actual.PolicyPanel;
      const props = policyProps;
      let tree = f.render(component, props);
      tree = await observePolicy(f, props, method.operation_id);
      f.queue('catalog.policy_resume', failed('catalog_apply_outcome_unknown', { handle: true }));
      invokeGenerating(tree);
      await f.idle();
      tree = f.render(component, props);
      const label = 'Check original request';
      f.queue(known.operation, succeeded(known.operation, known.expect.native));
      click(tree, label);
      await f.idle();
      tree = f.render(component, props);
      assert.notEqual(generatingControl(tree).props.disabled, true, 'matching immutable receipt settles the held request');
      f.close();
      f = host(session);
      tree = f.render(component, props);
      tree = await observePolicy(f, props, '09'.repeat(16));
      assert.notEqual(generatingControl(tree).props.disabled, true);
      assert.equal(button(tree, label).props.disabled, true, 'settled handle is reclaimed after last subscriber cleanup');
      assert.doesNotMatch(text(tree), /Original source policy request/);
      assert.equal(f.calls.length, 0, 'cleanup/remount never replays the settled mutation');
    } finally { f.close(); }
  });
}

for (const kind of ['policy', 'readable']) {
  test(`receipt ordering ${kind} late missing result cannot replace the newer known acknowledgment`, async () => {
    const f = host();
    let release;
    try {
      const component = kind === 'policy' ? actual.PolicyPanel : actual.MakeSearchable;
      const props = kind === 'policy' ? policyProps : { index: { id: indexId, name: 'Docs' }, memberCount: 0,
        onChanged() { assert.fail('create receipt alone never completes Make this folder searchable'); } };
      let tree = f.render(component, props);
      const known = kind === 'policy' ? receiptCase('policy_known_accepted').expect.native
        : { status: 'catalog_receipt', receipt: nativeCases.cases.find(row => row.name === 'catalog_completed').expect.native.receipt };
      if (kind === 'policy') {
        tree = await observePolicy(f, props, receiptCase('policy_known_accepted').request.catalog_policy_resume.operation_id);
        f.queue('catalog.policy_resume', failed('catalog_apply_outcome_unknown', { handle: true }));
        invokeGenerating(tree, 'policy');
      } else {
        queueReadableApply(f, 'create', failed('catalog_apply_outcome_unknown'));
        click(tree, 'Make this folder searchable');
      }
      await f.idle();
      tree = f.render(component, props);
      const operation = kind === 'policy' ? 'catalog.policy_resume_receipt' : 'catalog.receipt';
      const label = 'Check original request';
      const missing = kind === 'policy' ? receiptCase('policy_receipt_missing').expect.native
        : { status: 'catalog_receipt', receipt: null };
      const wait = new Promise(resolve => { release = resolve; });
      f.queue(operation, { ...succeeded(operation, missing), wait });
      click(tree, label);
      f.queue(operation, succeeded(operation, known));
      click(tree, label);
      await f.idle();
      release();
      await f.idle();
      tree = f.render(component, props);
      if (kind === 'policy') {
        const visible = nodes(tree).filter(node => node?.type?.name === 'Outcome'
          && node.props.state?.phase === 'done' && node.props.state.operation === operation);
        assert.equal(visible.length, 1, 'one current receipt outcome');
        assert.deepEqual(visible[0].props.state.result.envelope.result, known,
          'the older missing result is returned only to its original caller');
      } else {
        const progress = nodes(tree).filter(node => node?.type === 'ul' && node.props.role === 'status').map(text).join(' ');
        assert.match(progress, /The project was created\. Choose Make this folder searchable to finish\./);
        assert.doesNotMatch(text(tree), /could not be confirmed|Check original request/);
      }
      const control = kind === 'policy' ? generatingControl(tree, 'policy') : button(tree, 'Make this folder searchable');
      assert.notEqual(control.props.disabled, true, 'late missing receipt cannot undo the newer immutable acknowledgment');
      assert.equal(f.calls.filter(call => call.operation === operation).length, 2);
      assert.equal(f.calls.filter(call => call.operation === (kind === 'policy' ? 'catalog.policy_resume' : 'catalog.preview')).length, 1,
        'out-of-order receipt completion never generates another mutation');
    } finally { release?.(); f.close(); }
  });
}
