// SPDX-License-Identifier: Apache-2.0
// The browser host of the Workbench: what it sends to the service, what it makes
// of each reply and what it keeps. The replies are the hand-written ones of
// evidenceFixture.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { answer, at, changed, cite, claims, context, ids, job, matches, paymentsGroup, progress, read, refusal, relationships, revisions, status, unresolved, without, workClaims } from './evidenceFixture.mjs';

const built = await build({ stdin: { contents: `export * from './evidenceHost'; export * from './workbenchKept'; export { openWorkbenchWith, takeWaitingOpening } from './workbenchOpening';`, resolveDir: fileURLToPath(new URL('../src/', import.meta.url)) },
  bundle: true, write: false, format: 'esm', platform: 'node' });
const { createBrowserEvidenceHost, createKeptViews, failureOf, forgetWorkbenchViews, openWorkbenchWith, takeWaitingOpening } =
  await import('data:text/javascript;base64,' + Buffer.from(built.outputFiles[0].contents).toString('base64'));

const failed = (error, httpStatus = 409) => ({ kind: 'failed', status: httpStatus, envelope: { schema: 'airk-admin/1', ok: false, error } });
const code = (name, more = {}) => failed({ code: name, class: 'refused', retryable: false, ...more });
const moved = code('catalog_revision_changed');
const lost = { kind: 'transport', status: null, message: '' };
const replied = result => ({ kind: 'ok', status: 200, envelope: { schema: 'airk-admin/1', ok: true, result } });
const signal = () => new AbortController().signal;
const storage = () => { const kept = new Map(); return { kept, getItem: key => kept.get(key) ?? null, setItem: (key, value) => { kept.set(key, value); }, removeItem: key => { kept.delete(key); } }; };
const ALL = ['exporter', 'specs', 'importer', 'work'];

/** `own(operation, body, count)` can answer a call. `count` numbers the calls of that operation from one. `waiting` runs during each wait. */
function browser(own = () => undefined, state = { folders: ALL, groups: [paymentsGroup] }, waiting = () => {}) {
  const calls = [], went = [], waits = [], lasting = storage(), page = { session: {} }, cleared = [];
  const send = async (operation, body, review) => {
    calls.push({ operation, body: structuredClone(body), ...(review === undefined ? {} : { review }) });
    const reply = await own(operation, body, calls.filter(call => call.operation === operation).length);
    if (reply) return reply;
    return { ...replied(answer(operation, review === undefined ? body : { method: body }, state)), ...(operation === 'catalog.preview' ? { review: 'review-token' } : {}) };
  };
  const host = createBrowserEvidenceHost({
    call: (operation, body) => send(operation, body), applyReviewed: (operation, body, review) => send(operation, body, review), reviewOf: reply => reply.review ?? null,
    session: () => page.session, go: path => went.push(path), lasting, kept: { load: () => null, save: () => {}, clear: () => cleared.push('views') },
    copy: async () => true, wait: async milliseconds => { waits.push(milliseconds); waiting(); }, shell: 'powershell',
  });
  return { host, calls, went, waits, lasting, page, state, cleared, of: operation => calls.filter(call => call.operation === operation) };
}

test('the fixture replies have the shapes that Rust writes', () => {
  const contract = name => JSON.parse(readFileSync(new URL(`../../../crates/airk-core/tests/fixtures/read_contract/${name}.json`, import.meta.url), 'utf8')).accept;
  const cases = type => contract('evidence').filter(entry => entry.type === type).map(entry => entry.value), keys = value => Object.keys(value).sort();
  // The accepted cases of Rust leave the two optional freshness fields out.
  const known = new Set([...cases('read_status').flatMap(keys), 'index_freshness', 'folders']), ours = status(['exporter', 'specs', 'importer']), member = keys(cases('read_status')[0].members[0]);
  assert.ok(keys(ours).every(key => known.has(key)) && ours.members.every(item => JSON.stringify(keys(item)) === JSON.stringify(member)));
  for (const scope of [ours.scope, status(['exporter']).scope]) assert.match(scope, /^(folder|group):\w/);
  const [lines] = cases('citation'), [cell] = cases('citation').filter(value => value.cells);
  assert.deepEqual([keys(cite('exporter', 'a', lines.location)), keys(cite('specs', 'a', cell.location, 'D18'))], [keys(lines), keys(cell)]);
  // A claim has the fields of Rust in each state of its target.
  const golden = Object.groupBy(contract('claims').filter(entry => entry.value.statement.kind === 'relation'), entry => entry.value.statement.target.state);
  const outside = without('importer', ASK('overview', { brief: false, limit: 12 })).reply.result.output.claims.find(claim => claim.section === 'dependencies');
  assert.deepEqual([Object.keys(golden).sort(), outside.statement.target, outside.gaps], [['outside_selection', 'resolved', 'unresolved'], golden.outside_selection[0].value.statement.target, golden.outside_selection[0].value.gaps]);
  const allowed = new Set([...contract('claims').flatMap(entry => keys(entry.value)), 'section', 'condition']);
  for (const claim of [...claims, ...workClaims, outside]) assert.ok(keys(claim).every(key => allowed.has(key)), JSON.stringify(keys(claim)));
});

const ASK = (op, input, more = {}) => ({ base: { kind: 'named', name: 'group:Payments' }, locations: {}, operation: { op, input }, ...more });
const MAP = (target, more = {}) => ASK('map', { subject: { kind: 'target', target }, focus: null, filters: {}, order: 'best', limit: 12, ...more });
const FIND = (query, more = {}) => ASK('search', { query, match: 'terms', kind: null, filters: {}, order: 'best', limit: 12, detail: false, ...more });
const FILE = (folder, path, more) => ASK('read', { folder, path, ...more });
const output = body => read(body).result.output, names = value => new RegExp(ids[value]);

/** The rules of `Relationship::validate` in airk-core. The map has no JSON golden, so they stand here by hand. */
const BASIS = { definition: 'observed', assignment: 'observed', call: 'observed', read: 'observed', import: 'observed', reference: 'observed', source_check: 'observed', documented_definition: 'documented', candidate: 'inferred', shared_field: 'inferred', missing: 'unknown' };
const ADMITS = { assignment: ['edit_site'], documented_definition: ['requirement'], source_check: ['test'], shared_field: ['possible_consumer'], candidate: ['edit_site', 'requirement', 'test', 'possible_consumer', 'compatibility'] };
function broken({ role, support, basis, subject, target, citations, target_citations: far, missing }) {
  const same = (one, other) => JSON.stringify(one) === JSON.stringify(other), settled = !['candidate', 'missing'].includes(support);
  if (basis !== BASIS[support] || !ADMITS[support]?.includes(role)) return 'support';
  if (citations.length === 0 || !citations.every(source => same(source.at, subject.at))) return 'own end';
  if (target.state === 'resolved') return settled && far.length > 0 && far.every(source => same(source.at, target.subject.at)) ? null : 'far end';
  return !settled && far.length === 0 && (target.state === 'unresolved' ? missing.length > 0 : missing.some(item => item.gap === 'outside_selection')) ? null : 'far end';
}
test('every relationship of the fixture is one that Rust can send', () => {
  const alone = output({ ...MAP('settlement_date'), base: { kind: 'named', name: 'folder:Exporter' } }), partial = without('importer', MAP('settlement_date')).reply.result.output;
  assert.deepEqual(alone.relationships.map(row => row.target.state), ['outside_selection', 'resolved']);
  for (const row of [...relationships, unresolved, ...alone.relationships, ...partial.relationships]) assert.equal(broken(row), null, `${row.role} ${row.support}`);
  const [site] = relationships;
  for (const [wrong, why] of [[{ target: unresolved.target }, 'far end'], [{ target_citations: [] }, 'far end'], [{ basis: 'inferred' }, 'support'], [{ citations: site.target_citations }, 'own end'], [{ role: 'test' }, 'support']]) assert.equal(broken({ ...site, ...wrong }), why);
  for (const { rules, relationships: rows } of [output(MAP('settlement_date')), partial]) {
    assert.deepEqual(rules.map(rule => rule.id), rules.map(rule => rule.id).toSorted());
    assert.ok(rows.every(row => rules.some(rule => rule.id === row.rule.id)));
  }
});

test('a reply without a folder names it nowhere, and a branch is answered by its folder alone', () => {
  for (const body of [MAP('settlement_date'), ASK('overview', { brief: false, limit: 12 }), FIND('settlement date')]) {
    const whole = output(body), { status: partial, result } = without('importer', body).reply;
    assert.match(JSON.stringify(whole) + JSON.stringify(status(['importer'])), names('importer'));
    assert.doesNotMatch(JSON.stringify([partial.members, partial.selection, partial.folders, result]), names('importer'));
    assert.deepEqual([partial.index_freshness, partial.coverage], ['unknown', 'partial']);
  }
  const tree = parent => answer('evidence.locations', { base: { kind: 'named', name: 'group:Payments' }, locations: {}, input: { ...(parent ? { parent } : {}), depth: 1, repositories_only: false, limit: 200 } }, { folders: ALL, groups: [paymentsGroup] }).reply;
  for (const [reply, members] of [[tree(), ['Exporter', 'Specs', 'Importer']], [tree({ folder: 'Exporter', path: 'src' }), ['Exporter']]]) {
    assert.deepEqual([reply.status.members.map(member => member.name), Object.keys(reply.status).filter(key => ['index_freshness', 'folders'].includes(key))], [members, []]);
  }
});

test('the fixture answers the question and the part of a file that were asked for', () => {
  const paths = body => output(body).results.map(row => row.path);
  assert.equal(paths(FIND('settlement date')).length, 6);
  assert.deepEqual([paths(FIND('PAY-1047')), paths(FIND('warehouse shelf')), paths(FIND('settlement date', { match: 'exact' })).length], [['Requirements.xlsx'], [], matches.filter(row => /settlement date/i.test(row.text)).length - 1]);
  const [site, , check] = relationships, order = more => output(MAP('settlement_date', more)).relationships.map(row => row.role);
  assert.deepEqual([order(), order({ focus: 'tests' }), order({ order: 'documents_first' })[0]], [relationships.map(row => row.role), ['test'], 'requirement']);
  assert.deepEqual([output(MAP('src/csv.rs:87')).relationships[0], output(MAP('test_csv_export.py:27')).relationships, output(MAP('another_name')).total], [site, [], { kind: 'unknown' }]);
  assert.equal(check.role, 'test');
  const code = output(FILE('Exporter', 'src/csv.rs', { lines: { start: 81, end: 82 } })), cells = range => output(FILE('Specs', 'Requirements.xlsx', { sheet: 'Definitions', range })).locations.map(item => item.cell);
  assert.deepEqual([code.lines, code.text], [{ start: 81, end: 82 }, 'pub fn write_payout_row(payout: &Payout, row: &mut Row) {\n    row.clear();']);
  assert.deepEqual([cells('A26:B28'), cells('B27:B27')], [['A26', 'B26', 'A27', 'B27'], ['B27']]);
  const state = { folders: ALL, groups: [paymentsGroup] }, refused = body => answer('evidence.read', body, state).error?.code;
  assert.deepEqual([refused(FILE('Exporter', 'src/csv.rs', { lines: { start: 400, end: 401 } })), refused(FILE('Specs', 'export.docx', { block: 9 }))], ['location_not_found', 'location_not_found']);
  // A narrow read says that it read a narrow place, not its whole folder.
  const narrow = { ...FILE('Exporter', 'src/csv.rs', {}), locations: { include: [{ at: { folder: 'Exporter', path: 'src' }, mode: 'subtree' }, { at: { folder: 'Specs', path: '.' }, mode: 'subtree' }] } };
  assert.deepEqual(read(narrow, state).status.selection, { include: [{ mode: 'subtree', at: at('exporter', 'src') }] });
});

test('the overview of a path is the one of its component, and a path that the folder does not publish is refused', () => {
  const state = { folders: ALL, groups: [paymentsGroup] }, folder = name => ({ kind: 'named', name: `folder:${name}` });
  const about = (name, path, more = {}) => {
    const { reply, error } = answer('evidence.read', { ...ASK('overview', { active_path: { folder: name, path }, brief: false, limit: 12 }), base: folder(name), ...more }, state);
    return error?.code ?? [reply.result.output.subject.name, ...reply.result.output.claims.map(claim => claim.statement.value)];
  };
  // Two real paths of one folder have two answers.
  assert.deepEqual([about('Work', 'apps/payments-api/src/payouts.rs'), about('Work', 'specs/Payments')], [['payments-api', 'Rust'], ['payments-specs', 'PAY-1047']]);
  assert.equal(about('Exporter', 'src/csv.rs')[0], 'Exporter');
  // Absent, in another folder, and not selected are the same answer.
  assert.deepEqual([about('Exporter', 'src/absent.rs'), about('Exporter', 'tests/payout.rs'), about('Work', 'apps/payments-api', { locations: { include: [{ mode: 'subtree', at: { folder: 'Work', path: 'specs' } }] } })],
    ['location_not_found', 'location_not_found', 'location_not_found']);
  // Without a folder a path has to be in one only.
  assert.equal(answer('evidence.read', ASK('overview', { active_path: { path: '.' }, brief: false, limit: 12 }), state).error.code, 'location_folder_required');
});

test('folders and groups come from one catalog revision, with their roots and rules', async () => {
  const index = (name, more = {}) => ({ kind: 'index', value: { id: ids[name], name: name[0].toUpperCase() + name.slice(1), tombstone: false, backing: { binding: name }, ...more } });
  const { host, of } = browser((operation, body) => {
    const request = body.catalog_page?.request;
    if (request?.kind === 'indexes') return replied({ status: 'catalog_page', page: { revision: 41, continuation: null, items: [index('specs'), index('work', { tombstone: true }), index('importer', { source_import: 'pending_metadata' })] } });
    return request?.kind === 'sources' && request.index_id === ids.specs ? replied({ status: 'catalog_page', page: { revision: 41, continuation: null, items: [
      { kind: 'source', value: { id: 'src_main', index_id: ids.specs, canonical_path: 'D:\\work\\payments', owner: true, enabled: true, aliases: [] } },
      { kind: 'source', value: { id: 'src_more', index_id: ids.specs, canonical_path: 'D:\\shared', owner: false, enabled: true, aliases: ['shared'] } }] } }) : undefined;
  });
  const { kind, value } = await host.scopes(signal());
  assert.equal(kind, 'ok');
  assert.deepEqual(value.folders.map(({ name, complete, roots }) => [name, complete, roots.map(root => [root.primary, root.alias, root.path])]),
    [['Specs', true, [[true, null, 'D:\\work\\payments'], [false, 'shared', 'D:\\shared']]], ['Importer', false, [[true, null, 'D:\\work\\importer']]]]);
  assert.deepEqual(value.groups, [{ id: ids.payments, name: 'Payments', needs_review: false, complete: true, rules: ['exporter', 'specs', 'importer'].map(name => ({ at: at(name, ''), mode: 'subtree' })) }]);
  assert.deepEqual([...new Set(of('catalog.page').slice(1).map(call => call.body.catalog_page.request.expected_catalog_revision))], [41]);
});

test('a group whose rules are of another revision, or not all there, is marked', async () => {
  for (const change of [items => items.map(item => ({ ...item, value: { ...item.value, revision: 39 } })), items => items.slice(1)]) {
    const { host } = browser((operation, body) => {
      if (body.catalog_page?.request.kind !== 'memberships') return undefined;
      const usual = answer(operation, body, { folders: ALL, groups: [paymentsGroup] });
      return replied({ ...usual, page: { ...usual.page, items: change(usual.page.items) } });
    });
    const { value } = await host.scopes(signal());
    assert.equal(value.groups[0].complete, false);
  }
});

test('a read is passed on, and its reply returned, without a change', async () => {
  const reply = { status: { scope: 'group:Payments' }, result: { op: 'search', output: { results: [{ text: 'b' }, { text: 'a' }], total: { kind: 'unknown' } } }, context: {}, a_later_field: 1 };
  const { host, calls } = browser(() => replied({ status: 'evidence_read', reply }));
  const request = { base: { kind: 'named', name: 'group:Payments' }, locations: {}, operation: { op: 'search', input: { query: 'x' } }, continuation: 'page-2' };
  assert.deepEqual(await host.read(request, signal()), { kind: 'ok', value: reply });
  assert.deepEqual(calls, [{ operation: 'evidence.read', body: request }]);
});

test('each failure of a read keeps its meaning', async () => {
  const ask = async (reply, op = 'search') => browser(() => reply).host.read({ operation: { op } }, signal());
  const { httpStatus, error } = refusal('scope_name_ambiguous', { details: { kind: 'candidates', names: ['folder:A', 'group:A'] } });
  assert.deepEqual(await ask(failed(error, httpStatus)), { kind: 'refused', code: 'scope_name_ambiguous', message: 'scope_name_ambiguous', retryable: false, details: { kind: 'candidates', names: ['folder:A', 'group:A'] } });
  // The wait and the present revisions of a refusal reach the views.
  const now = context(['exporter']), changedNow = refusal('read_context_changed', { details: { kind: 'changed', what: 'publication' }, context: now, retryAfterMs: 250, retryable: true });
  assert.deepEqual(await ask(failed(changedNow.error)), { kind: 'refused', code: 'read_context_changed', message: 'read_context_changed', retryable: true, retryAfterMs: 250, details: { kind: 'changed', what: 'publication' }, context: now });
  assert.deepEqual(await ask({ kind: 'transport', status: 200, message: '' }), { kind: 'cut_off' });
  assert.deepEqual(await ask(lost), { kind: 'unreachable' });
  assert.deepEqual(await ask({ kind: 'transport', status: 502, message: '' }), { kind: 'unreachable' });
  assert.deepEqual(await ask({ kind: 'no_session' }), { kind: 'signed_out' });
  assert.deepEqual(await ask(failed({ code: 'admin_session_ended', class: 'unauthenticated', retryable: false }, 401)), { kind: 'signed_out' });
  assert.deepEqual(await ask(code('not_yet_served'), 'map'), { kind: 'not_served' });
  // Only an operation that a service may not know yet reads a malformed request that way.
  const malformed = failed({ code: 'admin_malformed_request', class: 'invalid', retryable: false }, 400);
  assert.deepEqual(await ask(malformed, 'overview'), { kind: 'not_served' });
  assert.equal((await ask(malformed)).kind, 'refused');
  const ended = new AbortController();
  ended.abort();
  assert.deepEqual(await browser().host.read({ operation: { op: 'search' } }, ended.signal), { kind: 'cancelled' });
});

test('a 401 ends the session on every call, also when nobody can read what it says', async () => {
  for (const body of ['', '<p>Sign in</p>', '{"schema":']) {
    const { host } = browser(() => ({ kind: 'transport', status: 401, message: body }));
    for (const reply of [await host.read({ operation: { op: 'search' } }, signal()), await host.tree({}, signal()), await host.scopes(signal())]) assert.deepEqual(reply, { kind: 'signed_out' });
  }
  assert.deepEqual(failureOf({ kind: 'transport', status: 401, message: '' }), { kind: 'signed_out' });
  // A read that used its whole time is no service that stopped.
  assert.deepEqual(failureOf({ kind: 'transport', status: null, message: '', expired: true }), { kind: 'refused', code: 'read_attempt_expired', message: '', retryable: true });
});

test('a reply that arrives in another session belongs to nobody', async () => {
  const page = browser(() => { page.page.session = {}; return undefined; });
  assert.deepEqual(await page.host.scopes(signal()), { kind: 'signed_out' });
  const none = browser();
  none.page.session = null;
  assert.deepEqual([await none.host.read({ operation: { op: 'search' } }, signal()), none.calls], [{ kind: 'signed_out' }, []]);
});

// Saving a group
const draft = { id: null, name: 'Payments API', rules: [{ at: at('work', 'apps/payments-api'), mode: 'repository' }, { at: at('work', ''), mode: 'subtree' }] };
test('a new group is applied with the same request that was reviewed', async () => {
  const { host, of } = browser();
  assert.deepEqual(await host.saveGroup(draft, signal()), { kind: 'ok', value: { name: 'Payments API' } });
  const [preview] = of('catalog.preview'), [apply] = of('catalog.apply'), { request } = preview.body.catalog_preview;
  assert.match(request.operation.id, /^prj_[0-9a-f]{32}$/);
  assert.deepEqual({ ...request, operation: { ...request.operation, id: '' } }, { expected_catalog_revision: 41, operation: { operation: 'create_group', id: '', name: 'Payments API', rules: draft.rules } });
  assert.deepEqual(apply, { operation: 'catalog.apply', body: { catalog_apply: { request, preview_digest: '0d'.repeat(32) } }, review: 'review-token' });
});

test('a catalog that changed meanwhile is read again once', async () => {
  const once = browser((operation, _, count) => operation === 'catalog.preview' && count === 1 ? moved : undefined);
  assert.equal((await once.host.saveGroup(draft, signal())).kind, 'ok');
  assert.equal(once.of('catalog.preview').length, 2);
  const always = browser(operation => operation === 'catalog.apply' ? moved : undefined);
  assert.equal((await always.host.saveGroup(draft, signal())).message, 'Folders or groups changed at the same time. Try again.');
  assert.equal(always.of('catalog.apply').length, 2);
});

test('a lost answer to a new group is settled from the list, and the change is not sent twice', async () => {
  for (const [arrived, kind] of [[true, 'ok'], [false, 'unreachable']]) {
    const page = browser((operation, body) => {
      if (operation !== 'catalog.apply') return undefined;
      if (arrived) answer('catalog.apply', { method: body }, page.state);
      return lost;
    }, { folders: ['work'], groups: [] });
    assert.equal((await page.host.saveGroup(draft, signal())).kind, kind);
    assert.equal(page.of('catalog.apply').length, 1);
  }
});

test('a lost answer to a changed group is proved by its revision and all of its rules, never by its name', async () => {
  const change = { id: ids.payments, name: 'Payments', rules: [{ at: at('specs', 'open'), mode: 'subtree' }] };
  const catalog = (kind, scope, members) => replied({ status: 'catalog_page', page: { revision: 42, continuation: null, items: kind === 'projects'
    ? [{ kind: 'project', value: { id: ids.payments, name: 'Payments', scope_revision: scope, group: { rules: members.length, repositories: 0, exclusions: 0 } } }]
    : members.length ? [{ kind: 'membership', value: { project_id: ids.payments, index_id: ids.specs, revision: scope, rules: members.map((path, index) => ({ id: `rule_${index}`, at: at('specs', path), mode: 'subtree' })) } }] : [] } });
  for (const [name, scope, members, expected] of [
    ['the new rules at a new revision', 42, ['open'], { kind: 'ok', value: { name: 'Payments' } }], ['the old revision', 40, ['open'], { kind: 'unreachable' }],
    ['other rules at a new revision', 42, ['closed'], 'group_unknown'], ['one rule more', 42, ['open', 'closed'], 'group_unknown'],
  ]) {
    let sent = false;
    const page = browser((operation, body) => {
      if (operation === 'catalog.apply') { sent = true; return lost; }
      return sent && operation === 'catalog.page' ? catalog(body.catalog_page.request.kind, scope, members) : undefined;
    });
    const reply = await page.host.saveGroup(change, signal());
    if (typeof expected === 'string') assert.equal(reply.code, expected, name); else assert.deepEqual(reply, expected, name);
    assert.equal(page.of('catalog.apply').length, 1, name);
  }
});

test('the end of access during the check of a lost answer is told as it is, also when the group was saved', async () => {
  for (const [answered, kind] of [[{ kind: 'transport', status: 200, message: '' }, 'cut_off'], [{ kind: 'transport', status: 401, message: '' }, 'signed_out'], [code('scoped_read_unavailable'), 'refused']]) {
    for (const list of ['projects', 'memberships']) {
      let sent = false;
      const page = browser((operation, body) => {
        if (operation === 'catalog.apply') { sent = true; answer('catalog.apply', { method: body }, page.state); return lost; }
        return sent && body.catalog_page?.request.kind === list ? answered : undefined;
      }, { folders: ['work'], groups: [] });
      assert.equal((await page.host.saveGroup(draft, signal())).kind, kind, `${list} ${kind}`);
    }
  }
});

// Refresh
const running = (body, more = {}) => replied({ status: 'job', job: { ...job('a1'.repeat(32), 'running'), id: body.job.id, ...more } });
/** Follows a refresh of `folders` and keeps what it reported. */
async function refresh(own, folders = [ids.exporter, ids.specs], more = {}) {
  const page = browser(own), seen = [], cancel = new AbortController(), stop = new AbortController();
  await page.host.scopes(signal());
  const outcome = page.host.refresh(folders, { onProgress: value => { seen.push(structuredClone(value)); more.watch?.(value, page, cancel, stop); }, signal: stop.signal, cancel: cancel.signal, ...(more.from ? { from: more.from } : {}) });
  return { ...page, seen, reply: await outcome, states: seen.map(value => value.folders.map(item => [item.state, item.processed, item.total])) };
}

test('refresh asks for one job for each folder, follows it and reports a folder that failed', async () => {
  const { reply, states, of, waits } = await refresh((operation, body, count) => operation === 'jobs.get' && count === 1 ? running(body)
    : operation === 'jobs.enqueue' && count === 2 ? code('project_unavailable') : undefined);
  assert.deepEqual(of('jobs.enqueue').map(call => call.body.enqueue.kind), ['index', 'index']);
  assert.deepEqual(reply.value.failed, [{ id: ids.specs, reason: 'failed', code: 'project_unavailable' }]);
  assert.deepEqual(reply.value.finished, [{ index_id: ids.exporter, job_id: reply.value.finished[0].job_id, attempt: 1, publication: revisions.exporter }]);
  // What the service did not report stays unknown, also at the end.
  // B4: native files_read uses max(captured_files=20, indexed_files=0), not extracted_files=12.
  assert.ok(states.some(([exporter]) => JSON.stringify(exporter) === '["running",20,48]'));
  assert.deepEqual(states[0], [['asked', null, null], ['waiting', null, null]]);
  assert.deepEqual(states.at(-1), [['done', 20, 48], ['failed', null, null]]);
  assert.deepEqual(waits, [1000, 1000]);
});

test('progress of another job, another attempt or an earlier worker is not shown', async () => {
  const project = 'a1'.repeat(32);
  const odd = {
    'another job': progress(project, { job: 'ff'.repeat(32) }), 'an earlier grant of the worker': progress(project, {}, { current_fencing_generation: 4 }),
    'another attempt': progress(project, {}, { job: job(project, 'running', { attempts: 2 }) }),
  };
  for (const [name, observed] of Object.entries(odd)) {
    const { states } = await refresh((operation, body, count) => operation === 'jobs.get' && count === 1 ? running(body) : operation === 'indexes.progress' ? replied(observed) : undefined, [ids.exporter]);
    assert.ok(states.flat().every(([, processed]) => processed === null), name);
  }
  // An observation that is older than the last one is dropped, and a paused or stalled worker is told.
  let count = 0;
  const { seen } = await refresh((operation, body) => operation === 'jobs.get' && ++count < 4 ? running(body)
    : operation === 'indexes.progress' ? replied(progress(project, [{ sequence: 900, captured_files: 20, extracted_files: 20, total_files: null, paused: true }, { sequence: 899, captured_files: 5, extracted_files: 5 }, { sequence: 901, captured_files: 21, extracted_files: 21, total_files: null, stalled: true }][count - 1])) : undefined, [ids.exporter]);
  const shown = seen.map(value => value.folders[0]).filter(item => item.processed !== null).map(({ processed, total, paused, stalled }) => [processed, total, paused, stalled]);
  assert.deepEqual(shown.slice(0, 3), [[20, null, true, false], [20, null, true, false], [21, null, false, true]]);
});

test('a new attempt of a job starts without the numbers of the earlier one', async () => {
  const { states } = await refresh((operation, body, count) => operation === 'jobs.get' && count < 3 ? running(body, { attempts: count }) : operation === 'indexes.progress' && count > 1 ? lost : undefined, [ids.exporter]);
  assert.deepEqual(states.filter(([item]) => item[0] === 'running').map(([item]) => item[1]), [null, 20, null]);
});

test('a cancel before, between and after the accepted jobs asks for no further one and cancels each', async () => {
  const cancelled = outcome => outcome.failed.map(item => [item.id, item.reason]);
  // Before the first answer: that one job is still accepted and then cancelled.
  let early;
  const first = await refresh(operation => { if (operation === 'jobs.enqueue') early.abort(); return undefined; }, undefined, { watch: (_, __, cancel) => { early = cancel; } });
  assert.deepEqual([first.of('jobs.enqueue').length, first.of('jobs.cancel').length, cancelled(first.reply.value)], [1, 1, [[ids.specs, 'cancelled'], [ids.exporter, 'cancelled']]]);
  // After both.
  const both = await refresh((operation, body) => operation === 'jobs.get' ? running(body) : undefined, undefined, { watch: (value, _, cancel) => { if (value.folders.every(item => item.state === 'running')) cancel.abort(); } });
  assert.deepEqual([both.of('jobs.enqueue').length, both.of('jobs.cancel').length, both.reply.value.finished, both.reply.value.failed.length], [2, 2, [], 2]);
});

test('a job that cannot be cancelled is followed to its own end', async () => {
  const { reply, seen, of } = await refresh((operation, body, count) => operation === 'jobs.cancel' ? code('job_not_cancellable') : operation === 'jobs.get' && count === 1 ? running(body) : undefined, [ids.exporter],
    { watch: (value, _, cancel) => { if (value.folders[0].state === 'running') cancel.abort(); } });
  assert.equal(of('jobs.cancel').length, 1);
  assert.ok(seen.some(value => value.cancel === 'refused'));
  assert.deepEqual([reply.value.finished.length, reply.value.failed], [1, []]);
});

test('a lost answer to a request for a job is told as unknown and not asked again', async () => {
  const { reply, of } = await refresh((operation, _, count) => operation === 'jobs.enqueue' && count === 1 ? lost : undefined);
  assert.equal(of('jobs.enqueue').length, 2);
  assert.deepEqual([reply.value.failed, reply.value.finished.map(item => item.index_id)], [[{ id: ids.exporter, reason: 'unknown', code: null }], [ids.specs]]);
});

test('a job that ends without a published revision does not count as a new index', async () => {
  const { reply } = await refresh((operation, body) => operation === 'jobs.get' ? running(body, { state: 'succeeded', outcome: { state: 'succeeded' } }) : undefined, [ids.exporter]);
  assert.equal(reply.value.finished[0].publication, null);
});

test('lost access while a refresh is followed ends it', async () => {
  for (const [answered, kind] of [[{ kind: 'transport', status: 200, message: '' }, 'cut_off'], [{ kind: 'no_session' }, 'signed_out']]) {
    for (const failing of ['jobs.get', 'indexes.progress', 'jobs.enqueue']) {
      const { reply } = await refresh((operation, body) => operation === failing ? answered : operation === 'jobs.get' ? running(body) : undefined, [ids.exporter]);
      assert.deepEqual(reply, { kind }, `${failing} ${kind}`);
    }
  }
});

test('a folder that lost its access ends a refresh of several at once, and no further job is asked for', async () => {
  const { reply, of } = await refresh((operation, body) => operation === 'jobs.enqueue' ? code('scoped_read_unavailable') : undefined);
  assert.deepEqual([reply.kind, reply.code, of('jobs.enqueue').length], ['refused', 'scoped_read_unavailable', 1]);
});

test('the first reply that ends access decides a whole batch, whatever the other calls answer', async () => {
  const later = () => new Promise(done => setImmediate(done, lost)), never = new Promise(() => {}), cut = { kind: 'transport', status: 200, message: '' }, unreadable = { kind: 'transport', status: 401, message: '' };
  for (const [name, one, other] of [['groups and their rules', 'projects', 'memberships'], ['sources', ids.exporter, ids.specs]]) {
    for (const [ending, kind] of [[cut, 'cut_off'], [unreadable, 'signed_out'], [code('scoped_read_unavailable'), 'refused']]) {
      for (const [order, sibling] of [['before', () => lost], ['after', later], ['never', () => never]]) {
        for (const [ends, waits] of [[one, other], [other, one]]) {
          let over = false;
          const { host, of } = browser((operation, body) => {
            const request = body.catalog_page?.request, about = request?.index_id ?? request?.kind;
            return over && (about === ends ? order === 'before' ? new Promise(done => setImmediate(done, ending)) : ending : about === waits ? sibling() : undefined);
          });
          await host.scopes(signal());
          over = true;
          assert.equal((await host.scopes(signal())).kind, kind, `${name}, ${kind}, the other ${order}`);
          assert.equal((await host.refresh([ids.importer], { onProgress: () => {}, signal: signal(), cancel: signal() })).code, 'folder_missing');
          assert.equal(of('jobs.enqueue').length, 0);
        }
      }
    }
  }
});

test('registrations count only when the whole list was read', async () => {
  let failing = true;
  const { host } = browser((operation, body) => failing && body.catalog_page?.request.index_id === ids.work ? lost : undefined);
  const start = async () => (await host.refresh([ids.exporter], { onProgress: () => {}, signal: signal(), cancel: signal() })).code ?? 'followed';
  assert.deepEqual([(await host.scopes(signal())).kind, await start()], ['unreachable', 'folder_missing']);
  failing = false;
  assert.deepEqual([(await host.scopes(signal())).kind, await start()], ['ok', 'followed']);
  // A later list that fails for a moment takes nothing away.
  failing = true;
  assert.deepEqual([(await host.scopes(signal())).kind, await start()], ['unreachable', 'followed']);
});

test('after the end of access the registrations of the folders are gone until the folders are read again', async () => {
  for (const [name, call] of [['read', host => host.read(FIND('x'), signal())], ['tree', host => host.tree({}, signal())]]) {
    let over = false;
    const { host, of } = browser(operation => over && operation.startsWith('evidence.') ? code('scoped_read_unavailable') : undefined);
    const start = async () => (await host.refresh([ids.exporter], { onProgress: () => {}, signal: signal(), cancel: signal() })).code ?? 'followed';
    await host.scopes(signal());
    over = true;
    assert.equal((await call(host)).code, 'scoped_read_unavailable');
    assert.deepEqual([await start(), of('jobs.enqueue').length], ['folder_missing', 0], name);
    await host.scopes(signal());
    assert.equal(await start(), 'followed', name);
  }
});

test('a watch that goes on after an absence asks for no job twice', async () => {
  const folder = (id, state, more = {}) => ({ id, state, job_id: null, phase: null, processed: null, total: null, paused: false, stalled: false, ...more });
  const known = answer('jobs.enqueue', { enqueue: { project: 'a1'.repeat(32) } }).job.id;
  const { of, reply } = await refresh(undefined, [ids.exporter, ids.specs, ids.importer], { from: { cancel: 'none', folders: [folder(ids.exporter, 'running', { job_id: known }), folder(ids.specs, 'asked'), folder(ids.importer, 'waiting')] } });
  assert.deepEqual(of('jobs.enqueue').map(call => call.body.enqueue.project), ['a3'.repeat(32)]);
  assert.deepEqual([reply.value.failed, reply.value.finished.map(item => item.index_id)], [[{ id: ids.specs, reason: 'unknown', code: null }], [ids.exporter, ids.importer]]);
});

// What stays on this computer
test('Help and Admin open by address', () => {
  const { host, went } = browser();
  host.openHelp('searching');
  host.openHelp('');
  for (const to of ['folders', 'add-folder', 'groups', 'diagnostics']) host.navigate(to);
  assert.deepEqual(went, ['/admin/help/searching', '/admin/help', '/admin/manage/folders', '/admin/manage/folders#add', '/admin/manage/groups', '/admin/manage/diagnostics']);
});

test('a history entry holds only a random name, and a forgotten view does not come back', () => {
  const session = storage(), page = { here: true, state: { from: 'shell' }, names: 0 };
  const open = () => createKeptViews({ here: () => page.here, history: { get state() { return page.state; }, replaceState: value => { page.state = value; } }, session, name: () => `name-${++page.names}` });
  const first = open();
  first.save({ tab: 'find' });
  assert.deepEqual([page.state, first.load()], [{ from: 'shell', workbench: 'name-1' }, { tab: 'find' }]);
  // Another page owns its entry.
  page.here = false;
  const { state } = page;
  first.save({ tab: 'map' });
  assert.equal(page.state, state);
  // Another way into the page, for example the menu, has no name of its own. It starts with the latest view.
  Object.assign(page, { here: true, state: null });
  assert.deepEqual(open().load(), { tab: 'map' });
  openWorkbenchWith({ tab: 'map' });
  forgetWorkbenchViews(session);
  page.state = { workbench: 'name-1' };
  assert.deepEqual([open().load(), session.kept.size, takeWaitingOpening()], [null, 0, null]);
});

const busy = (name = 'publication_busy', retryAfterMs = 250) => { const { httpStatus, error } = refusal(name, { retryable: true, retryAfterMs }); return failed(error, httpStatus); };
const SEARCH = { base: { kind: 'named', name: 'group:Payments' }, locations: {}, operation: { op: 'search', input: { query: 'x', match: 'terms', limit: 4, filters: {}, order: 'best' } } };

test('a read that is busy for a moment is sent again unchanged after the wait that the service names', async () => {
  const { host, of, waits } = browser((operation, body, count) => count <= 2 ? busy(count === 1 ? 'publication_busy' : 'selection_busy', count * 100) : undefined);
  const reply = await host.read(SEARCH, signal());
  assert.deepEqual([reply.kind, waits, of('evidence.read').map(call => call.body)], ['ok', [100, 200], [SEARCH, SEARCH, SEARCH]]);
  waits.length = 0;
  const tree = { base: SEARCH.base, locations: {}, input: { depth: 1, repositories_only: false, limit: 200 } };
  assert.deepEqual([(await host.tree(tree, signal())).kind, waits], ['ok', [100, 200]]);
});

test('a read that stays busy ends after five repeats, and other refusals are not repeated', async () => {
  const always = browser(() => busy());
  const { kind, code: name, retryable, retryAfterMs } = await always.host.read(SEARCH, signal());
  assert.deepEqual([kind, name, retryable, retryAfterMs, always.of('evidence.read').length, always.waits], ['refused', 'publication_busy', true, 250, 6, [250, 250, 250, 250, 250]]);
  for (const own of [() => code('publication_busy', { retry_after_ms: 250 }), () => busy('index_unavailable')]) {
    const once = browser(own);
    await once.host.read(SEARCH, signal());
    assert.deepEqual([once.of('evidence.read').length, once.waits], [1, []]);
  }
});

test('a request that is closed or loses its session while it waits is not sent again', async () => {
  for (const [end, expected] of [[({ close }) => close.abort(), 'cancelled'], [({ page }) => { page.session = {}; }, 'signed_out'], [({ page }) => { page.session = null; }, 'signed_out']]) {
    const close = new AbortController(), own = browser(() => { end({ close, page: own.page }); return busy(); });
    assert.deepEqual([(await own.host.read(SEARCH, close.signal)).kind, own.of('evidence.read').length], [expected, 1]);
  }
  for (const [end, expected] of [['close', 'cancelled'], ['session', 'signed_out']]) {
    const close = new AbortController(), own = browser(() => busy(), undefined, () => { if (end === 'close') close.abort(); else own.page.session = {}; });
    assert.deepEqual([(await own.host.read(SEARCH, close.signal)).kind, own.of('evidence.read').length], [expected, 1]);
  }
});

test('a session that ends takes the kept views and the registrations of the folders along', async () => {
  const { host, cleared } = browser();
  await host.scopes(signal());
  host.clearState();
  assert.deepEqual(cleared, ['views']);
  const watch = { onProgress: () => {}, signal: signal(), cancel: signal() };
  assert.deepEqual(await host.refresh([ids.exporter], watch), { kind: 'refused', code: 'folder_missing', message: '', retryable: false });
});

test('the fixture compares a context as the service does', () => {
  const base = { kind: 'named', name: 'group:Payments' }, file = { base, locations: {}, operation: { op: 'read', input: { folder: 'Specs', path: 'Payments.xlsx' } } };
  const one = context(['specs'], { base }), all = context(['exporter', 'specs', 'importer'], { base });
  const search = { base, locations: {}, operation: { op: 'search', input: { query: 'x', match: 'terms', limit: 4, filters: {}, order: 'best' } } };
  const state = { folders: ALL, groups: [paymentsGroup] }, verdict = (request, sent) => { const reply = answer('evidence.read', { ...request, context: sent }, state); return reply.error ? reply.error.native.error.details : 'answered'; };
  const after = (folder, sent = all) => ({ ...sent, publications: sent.publications.map(item => item.index_id === ids[folder] ? { ...item, revision: revisions.work } : item) }), publication = { kind: 'changed', what: 'publication' };
  // A file read uses its own folder. The context may name others, and may not name it yet.
  for (const sent of [one, all, after('exporter'), { ...one, publications: [] }]) assert.equal(verdict(file, sent), 'answered');
  assert.deepEqual(read({ ...file, context: all }).context, one);
  assert.deepEqual([verdict(file, after('specs')), verdict(file, { ...all, scope: 'other' })], [publication, { kind: 'changed', what: 'scope' }]);
  // A search uses every folder of its selection, and refuses one that it does not use.
  assert.deepEqual([all, one, after('exporter'), { ...all, publications: [...all.publications, ...context(['work']).publications] }].map(sent => verdict(search, sent)), ['answered', 'answered', publication, publication]);
  assert.equal(changed({ ...file, operation: { op: 'read', input: { folder: 'Exporter', path: 'Payments.xlsx' } } }, {}).error.code, 'location_not_found');
});

test('S5 clock freeze: equal sequence within the same grant advances elapsed and idle time without regressing and keeps same-unit totals', async () => {
  let polls = 0;
  let jobId = null;
  const samples = [
    { sequence: 3, phase: 'preparing', unit: 'changes_prepared', prepared_changes: 20, total_files: 4100, elapsed_ms: 5_000, unpaused_idle_ms: 4_000, stalled: false },
    { sequence: 3, phase: 'preparing', unit: 'changes_prepared', prepared_changes: 20, total_files: 4100, elapsed_ms: 45_000, unpaused_idle_ms: 44_000, stalled: false },
    // Replay older sample at same sequence: must NOT regress elapsed/idle.
    { sequence: 3, phase: 'preparing', unit: 'changes_prepared', prepared_changes: 20, total_files: 4100, elapsed_ms: 5_000, unpaused_idle_ms: 4_000, stalled: false },
  ];
  const { reply, seen } = await refresh((operation, body) => {
    if (operation === 'jobs.enqueue') {
      const enqueued = answer(operation, body);
      jobId = enqueued.job.id;
      return replied(enqueued);
    }
    if (operation === 'jobs.get') {
      polls += 1;
      const running = polls <= samples.length;
      return replied({
        status: 'job',
        job: {
          id: jobId, project: 'a1'.repeat(32), kind: 'index',
          state: running ? 'running' : 'succeeded',
          fencing_generation: 1, attempts: 1,
          outcome: running ? null : { state: 'succeeded', revision: revisions.exporter },
        },
      });
    }
    if (operation === 'indexes.progress') {
      const sample = samples[Math.min(polls - 1, samples.length - 1)];
      return replied({
        status: 'progress',
        observation: {
          worker: { service: '11'.repeat(16), worker: '22'.repeat(16), project: 'a1'.repeat(32), fencing_generation: 1 },
          current_fencing_generation: 1,
          observed_unix_ms: 1_700_000_000_000 + sample.elapsed_ms,
          job: { id: jobId, project: 'a1'.repeat(32), kind: 'index', state: 'running', fencing_generation: 1, attempts: 1, outcome: null },
          progress: { job: jobId, grant: '33'.repeat(16), paused: false, captured_files: 0, extracted_files: 0, committed_changes: 0, publications: 0, verified_objects: 0, ...sample },
        },
      });
    }
    return undefined;
  }, [ids.exporter]);
  assert.equal(reply.kind, 'ok');
  const runningSnapshots = seen.map(s => s.folders[0]).filter(f => f.state === 'running' && typeof f.elapsedMs === 'number');
  assert.ok(runningSnapshots.length >= 3, `expected 3 progress polls, got ${JSON.stringify(runningSnapshots)}`);
  assert.equal(runningSnapshots[0].elapsedMs, 5_000);
  assert.equal(runningSnapshots[1].elapsedMs, 45_000, 'S5: equal-sequence poll must advance elapsed_ms');
  assert.equal(runningSnapshots[1].idleMs, 44_000, 'S5: equal-sequence poll must advance unpaused_idle_ms');
  assert.equal(runningSnapshots[2].elapsedMs, 45_000, 'S5: replayed older sample must not regress elapsed_ms');
  assert.equal(runningSnapshots[2].idleMs, 44_000, 'S5: replayed older sample must not regress idle_ms');
  assert.equal(runningSnapshots[0].total, null, 'S5: changes_prepared must not pair with total_files=4100');
});

test('B2: refresh preserves work and canStop from enqueue through polling and resume, completes exclusion without revision, and cancels only stoppable jobs in a mixed group', async () => {
  // Part 1: Single folder returning a queued -> running -> succeeded applying_exclusion job.
  let jobId = null;
  let getPolls = 0;
  const singleRun = await refresh((operation, body) => {
    if (operation === 'jobs.enqueue') {
      jobId = 'ee'.repeat(32);
      return replied({
        status: 'job',
        job: {
          id: jobId, project: 'a1'.repeat(32), kind: 'configure', state: 'pending',
          fencing_generation: 0, attempts: 0, outcome: null,
          work: 'applying_exclusion', can_stop: false, retry: 'automatic',
        },
      });
    }
    if (operation === 'jobs.get') {
      getPolls += 1;
      const state = getPolls === 1 ? 'running' : 'succeeded';
      return replied({
        status: 'job',
        job: {
          id: jobId, project: 'a1'.repeat(32), kind: 'configure', state,
          fencing_generation: 1, attempts: 1,
          outcome: state === 'succeeded' ? { state: 'succeeded', revision: null } : null,
          work: 'applying_exclusion', can_stop: false, retry: 'automatic',
        },
      });
    }
    if (operation === 'indexes.progress') {
      return replied({
        status: 'progress',
        observation: {
          worker: { service: '11'.repeat(16), worker: '22'.repeat(16), project: 'a1'.repeat(32), fencing_generation: 1 },
          current_fencing_generation: 1,
          observed_unix_ms: 1_700_000_005_000,
          job: {
            id: jobId, project: 'a1'.repeat(32), kind: 'configure', state: 'running',
            fencing_generation: 1, attempts: 1, outcome: null,
            work: 'applying_exclusion', can_stop: false, retry: 'automatic',
          },
          progress: {
            job: jobId, grant: '33'.repeat(16), sequence: 1, phase: 'preparing',
            activity: 'applying_exclusion', work: 'applying_exclusion',
            unit: 'excluded_files_removed', can_stop: false, retry: 'automatic',
            paused: false, stalled: false, elapsed_ms: 5_000, unpaused_idle_ms: 0,
            captured_files: 0, extracted_files: 0, prepared_changes: 12,
            committed_changes: 0, publications: 0, verified_objects: 0, total_files: 50,
          },
        },
      });
    }
    return undefined;
  }, [ids.exporter]);
  assert.equal(singleRun.reply.kind, 'ok');
  const queuedSnap = singleRun.seen.map(s => s.folders[0]).find(f => f.state === 'queued');
  assert.ok(queuedSnap, 'expected queued exclusion progress snapshot');
  assert.equal(queuedSnap.work, 'applying_exclusion', 'queued exclusion must keep work from enqueue reply');
  assert.equal(queuedSnap.canStop, false, 'queued exclusion must keep canStop=false from enqueue reply');
  const runningSnap = singleRun.seen.map(s => s.folders[0]).find(f => f.state === 'running');
  assert.equal(runningSnap.work, 'applying_exclusion');
  assert.equal(runningSnap.canStop, false);
  assert.equal(singleRun.reply.value.finished.length, 1);
  assert.equal(singleRun.reply.value.finished[0].publication, null);
  assert.equal(singleRun.reply.value.finished[0].work, 'applying_exclusion');

  // Part 2: Resume watching from the running exclusion snapshot — preserves work & canStop immediately.
  const resumed = await refresh((operation) => {
    if (operation === 'jobs.get') {
      return replied({
        status: 'job',
        job: {
          id: jobId, project: 'a1'.repeat(32), kind: 'configure', state: 'succeeded',
          fencing_generation: 1, attempts: 1,
          outcome: { state: 'succeeded', revision: null },
          work: 'applying_exclusion', can_stop: false, retry: 'none',
        },
      });
    }
    return undefined;
  }, [ids.exporter], {
    from: { cancel: 'none', folders: [runningSnap] },
  });
  assert.equal(resumed.of('jobs.enqueue').length, 0, 'resume must not enqueue again');
  assert.equal(resumed.reply.kind, 'ok');
  assert.equal(resumed.seen[0].folders[0].work, 'applying_exclusion', 'resumed watch must keep work');
  assert.equal(resumed.seen[0].folders[0].canStop, false, 'resumed watch must keep canStop=false');
  assert.equal(resumed.reply.value.finished[0].work, 'applying_exclusion');

  // Part 3: Mixed group (Index + applying_exclusion) — cancel sends jobs.cancel ONLY to Index!
  let cancelGroup = null;
  const idxJobId = 'aa'.repeat(32);
  const exclJobId = 'bb'.repeat(32);
  let exclPolls = 0;
  const mixed = await refresh((operation, body) => {
    if (operation === 'jobs.enqueue') {
      if (body.enqueue.project === 'a1'.repeat(32)) {
        return replied({
          status: 'job',
          job: {
            id: idxJobId, project: 'a1'.repeat(32), kind: 'index', state: 'running',
            fencing_generation: 1, attempts: 1, outcome: null,
            work: 'indexing', can_stop: true, retry: 'none',
          },
        });
      }
      return replied({
        status: 'job',
        job: {
          id: exclJobId, project: 'a2'.repeat(32), kind: 'configure', state: 'running',
          fencing_generation: 1, attempts: 1, outcome: null,
          work: 'applying_exclusion', can_stop: false, retry: 'automatic',
        },
      });
    }
    if (operation === 'jobs.cancel') {
      return replied({
        status: 'job',
        job: {
          id: body.cancel.id, project: 'a1'.repeat(32), kind: 'index', state: 'canceled',
          fencing_generation: 1, attempts: 1, outcome: { state: 'canceled' },
          work: 'indexing', can_stop: false, retry: 'none',
        },
      });
    }
    if (operation === 'jobs.get' && body.job.id === exclJobId) {
      exclPolls += 1;
      const state = exclPolls === 1 ? 'running' : 'succeeded';
      return replied({
        status: 'job',
        job: {
          id: exclJobId, project: 'a2'.repeat(32), kind: 'configure', state,
          fencing_generation: 1, attempts: 1,
          outcome: state === 'succeeded' ? { state: 'succeeded', revision: null } : null,
          work: 'applying_exclusion', can_stop: false, retry: 'automatic',
        },
      });
    }
    if (operation === 'indexes.progress') return replied({ status: 'progress', observation: null });
    return undefined;
  }, [ids.exporter, ids.specs], {
    watch: (progress, _, cancel) => {
      cancelGroup = cancel;
      if (progress.folders.every(f => f.job_id !== null)) cancelGroup.abort();
    },
  });
  assert.equal(mixed.reply.kind, 'ok');
  assert.deepEqual(
    mixed.of('jobs.cancel').map(c => c.body.cancel.id),
    [idxJobId],
    'B2: jobs.cancel must be sent ONLY to the stoppable Index job, never to applying_exclusion',
  );
  assert.equal(mixed.reply.value.failed.length, 1);
  assert.equal(mixed.reply.value.failed[0].id, ids.exporter);
  assert.equal(mixed.reply.value.failed[0].reason, 'cancelled');
  assert.equal(mixed.reply.value.finished.length, 1);
  assert.equal(mixed.reply.value.finished[0].index_id, ids.specs);
  assert.equal(mixed.reply.value.finished[0].work, 'applying_exclusion');
  assert.ok(mixed.seen.every(s => s.cancel !== 'refused'), 'non-stoppable exclusion must not trigger cancel refusal');
});

test('B4: Workbench observe uses native max(captured, indexed) count rule for mixed extraction (1 fresh, 9 reused) and Repair classified as indexing', async () => {
  let jobId = null;
  let polls = 0;
  const { reply, seen } = await refresh((operation, body) => {
    if (operation === 'jobs.enqueue') {
      jobId = 'cc'.repeat(32);
      return replied({
        status: 'job',
        job: {
          id: jobId, project: 'a1'.repeat(32), kind: 'repair', state: 'running',
          fencing_generation: 1, attempts: 1, outcome: null,
          work: 'indexing', can_stop: true, retry: 'none',
        },
      });
    }
    if (operation === 'jobs.get') {
      polls += 1;
      const running = polls === 1;
      return replied({
        status: 'job',
        job: {
          id: jobId, project: 'a1'.repeat(32), kind: 'repair',
          state: running ? 'running' : 'succeeded',
          fencing_generation: 1, attempts: 1,
          outcome: running ? null : { state: 'succeeded', revision: revisions.exporter },
          work: 'indexing', can_stop: running, retry: 'none',
        },
      });
    }
    if (operation === 'indexes.progress') {
      return replied({
        status: 'progress',
        observation: {
          worker: { service: '11'.repeat(16), worker: '22'.repeat(16), project: 'a1'.repeat(32), fencing_generation: 1 },
          current_fencing_generation: 1,
          observed_unix_ms: 1_700_000_004_000,
          job: {
            id: jobId, project: 'a1'.repeat(32), kind: 'repair', state: 'running',
            fencing_generation: 1, attempts: 1, outcome: null,
            work: 'indexing', can_stop: true, retry: 'none',
          },
          progress: {
            job: jobId, grant: '33'.repeat(16), sequence: 2, phase: 'extracting',
            work: 'indexing', unit: 'files_read', can_stop: true, retry: 'none',
            paused: false, stalled: false, elapsed_ms: 4_000, unpaused_idle_ms: 0,
            captured_files: 10, extracted_files: 1, indexed_files: 10,
            prepared_changes: 0, committed_changes: 0, publications: 0, verified_objects: 0,
            total_files: 20,
          },
        },
      });
    }
    return undefined;
  }, [ids.exporter]);
  assert.equal(reply.kind, 'ok');
  const observed = seen.map(s => s.folders[0]).find(f => f.phase === 'extracting');
  assert.ok(observed, 'expected extracting observation');
  assert.equal(observed.work, 'indexing');
  assert.equal(observed.processed, 10, 'B4: 1 fresh + 9 reused must report 10 files read, not 1');
  assert.equal(observed.total, 20);
});
