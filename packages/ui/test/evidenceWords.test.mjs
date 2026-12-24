// SPDX-License-Identifier: Apache-2.0
// What the shared Workbench writes for the values of a reply: words, positions
// and Markdown. Every expected text is written by hand. The replies marked
// "Rust" are the ones that airk-core itself reads and writes in its own tests.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { evidenceModules } from './evidenceModules.mjs';

const { words, locator, markdown, state, rows, overviewView } = await evidenceModules('words', 'locator', 'markdown', 'state', 'rows', 'overviewView');
const contract = name => JSON.parse(readFileSync(new URL(`../../../crates/airk-core/tests/fixtures/read_contract/${name}.json`, import.meta.url), 'utf8')).accept;
/** One accepted value of the Rust contract, by its case name. */
const golden = (file, type, name) => {
  const found = contract(file).filter(entry => entry.type === type && entry.case === name);
  assert.equal(found.length, 1, `${file}: ${name}`);
  return found[0].value;
};
const EXPORTER = 'idx_' + '1a'.repeat(16), SPECS = 'idx_' + '2b'.repeat(16), IMPORTER = 'idx_' + '3c'.repeat(16), ROOT = 'src_' + '11'.repeat(16), SECOND = 'src_' + '12'.repeat(16);
const REVISION = 'airk-r1:' + '0e'.repeat(16) + ':7:8ab71e2' + '0'.repeat(57), NOW = Date.UTC(2026, 2, 4, 12);
const MINUTE = 60_000, HOUR = 60 * MINUTE, NONE = { folders: [], groups: [], complete: true };
const at = (path, root = ROOT, index = EXPORTER) => ({ index_id: index, source_root_id: root, path });
const folder = (index, freshness, more = {}) => ({ index_id: index, describes: 'folder', state: freshness, checked_unix_ms: NOW - 20_000, ...more });
const status = (freshness, folders, more = {}) => ({ scope: 'group:Payments', coverage: 'complete',
  members: [{ index_id: EXPORTER, name: 'Exporter', revision: REVISION }, { index_id: SPECS, name: 'Specs', revision: REVISION }],
  selection: { include: [{ mode: 'subtree', at: at('') }] }, ...(freshness ? { index_freshness: freshness, folders } : {}), ...more });
const exact = count => ({ kind: 'exact', count }), least = count => ({ kind: 'at_least', count }), UNKNOWN = { kind: 'unknown' };

test('the freshness line names the folder that limits the answer and never invents a count', () => {
  const line = reply => words.freshnessWords(reply, NOW);
  assert.deepEqual(line(status('current', [folder(EXPORTER, 'current'), folder(SPECS, 'current', { checked_unix_ms: NOW - 5 * MINUTE })])),
    { state: 'current', tone: 'good', parts: ['Index current', 'checked 5 min ago'] });
  assert.deepEqual(line(status('changes_detected', [folder(EXPORTER, 'current'), folder(SPECS, 'changes_detected', { changes: 3, last_reconciled_unix_ms: NOW - 2 * HOUR })])),
    { state: 'changes_detected', tone: 'warn', parts: ['Indexed 2 hours ago', '3 changes detected', 'Specs'] });
  assert.deepEqual(line(status('changes_detected', [folder(EXPORTER, 'changes_detected', { changes: 1 }), folder(SPECS, 'changes_detected')])).parts, ['Changes detected']);
  assert.deepEqual(line(status('unknown', [folder(EXPORTER, 'unknown', { reason: 'never_indexed' })])).parts, ['Freshness unknown', 'Never indexed']);
  assert.deepEqual(line(status('refreshing', [folder(EXPORTER, 'refreshing')])).parts, ['Refreshing', 'Showing earlier results']);
  assert.equal(line(status()), null);
  // A read that left something out never looks whole, whatever the folders that answered say.
  const cut = line(status('current', [folder(EXPORTER, 'current')], { coverage: 'partial', coverage_gaps: [{ reason: 'time_budget' }] }));
  assert.deepEqual([cut.tone, cut.parts[0]], ['warn', 'Partly searched']);
});

test('an empty list says which kind of empty it is', () => {
  const empty = (total, cut = false) => { const { title, text } = words.emptyText('match', total, { cut, searched: true }); return `${title}. ${text}`.trim(); };
  const texts = [empty(exact(0)), empty(UNKNOWN), empty(least(512)), empty(exact(0), true)];
  assert.deepEqual(texts, ['No matches.', 'No match is listed. AIRK does not know how many there are.', 'No match is listed. AIRK counted at least 512 matches but could list none here. Search fewer locations.',
    'No match is listed so far. Some of it was not examined, so there may be more.']);
  assert.equal(words.emptyText('evidence', exact(0), { cut: false, searched: true }).text, 'This does not prove that nothing depends on it.');
  // No folder answered. So there is no list that could be empty.
  for (const total of [UNKNOWN, least(0), null]) assert.equal(words.emptyText('match', total, { cut: true, searched: false }).title, 'Nothing was searched');
  // Only a complete, exact zero may say that there is nothing.
  for (const total of [UNKNOWN, least(0), null, exact(3)]) for (const cut of [true, false]) assert.doesNotMatch(empty(total, cut), /^No matches/);
  assert.doesNotMatch(empty(exact(0), true), /^No matches/);
});

test('the end of a list says whether it is all, part, cut, open or old', () => {
  const end = more => words.listingText({ rows: 6, total: exact(6), more: false, cut: false, stale: false, ...more });
  assert.deepEqual([end(), end({ more: true }), end({ cut: true }), end({ total: exact(9) }), end({ total: least(6) }), end({ total: UNKNOWN }), end({ stale: true, more: true })], [
    'All results listed', 'More results available', 'The list ends here, but not everything was examined', '6 of 9 listed, no further pages', 'No further pages, but more may match',
    'No further pages, and the total is unknown', 'Earlier results: the index has changed since']);
});

test('totals and checks say only what the reply says', () => {
  const [none, some, unknown] = ['an exact total', 'a lower bound', 'no total'].map(name => golden('results', 'result_total', name));
  assert.deepEqual([none, some, unknown].map(total => words.totalText(total, 'match', 'matches')), ['0 matches', 'At least 512 matches', 'Total unknown']);
  assert.equal(words.totalText(exact(1), 'match', 'matches'), '1 match');
  assert.equal(words.verifiedText(['matched', 'matched']), '2 sources verified');
  assert.equal(words.verifiedText(['matched', 'mismatch', null]), '1 of 3 sources verified');
  assert.equal(words.verifiedText([null, null]), 'Sources not checked');
});

test('a folder that was left out as a whole is named from the request, because the reply has no member for it', () => {
  const scopes = { ...NONE, folders: [[IMPORTER, 'Importer'], [EXPORTER, 'Exporter']].map(([id, name]) => ({ id, name, complete: true, roots: [] })) };
  const asked = { exclude: [{ folder: 'Importer', path: '.' }, { folder: 'Exporter', path: 'docs' }] };
  const reply = status(undefined, undefined, { selection: { include: [{ mode: 'subtree', at: at('') }], exclude: [at('docs')] } });
  // Exporter answered, so its own exclusion comes from the reply and is there once.
  assert.deepEqual(words.exclusions(reply, asked, scopes), [{ folder: 'Exporter', path: 'docs' }, { folder: 'Importer', path: '' }]);
  assert.deepEqual(words.exclusions(reply, undefined, scopes), [{ folder: 'Exporter', path: 'docs' }]);
  assert.deepEqual(words.exclusions(status(), {}, null), []);
});

test('every coverage gap of Rust has its own sentence, with the names that the reply gave', () => {
  const full = golden('evidence', 'read_status', 'a protected reply with every detailed gap'), known = full.members[0], missing = full.coverage_gaps[0].index_id;
  const scopes = { ...NONE, folders: [{ id: missing, name: 'Importer', complete: true, roots: [] }] };
  const texts = full.coverage_gaps.map(gap => words.gapText(gap, full, scopes));
  assert.deepEqual(texts, ['Importer could not be read.', `AIRK could not tell which repository holds vendor/tool in ${known.name}.`, `${known.name} is only partly indexed.`, `2 files in ${known.name} could not be read.`,
    `1 file in ${known.name} has a format that AIRK does not read.`, 'The time limit ended the read before everything was examined.', 'The size limit ended the read before everything was examined.',
    'Only the strongest matches were ranked. More may exist.']);
  const agent = golden('evidence', 'read_status', 'an agent reply with one anonymous gap beside a visible one');
  assert.equal(words.gapText(agent.coverage_gaps[1], agent, scopes), 'Part of the requested area is not available to this read.');
  const gap = value => words.gapText(value, status(), { ...NONE, folders: [{ id: IMPORTER, name: 'Importer', complete: true, roots: [] }] });
  assert.equal(gap({ reason: 'unsupported_format', index_id: SPECS }), 'Specs may hold files in formats that AIRK does not read.');
  // A folder that did not answer is not among the members, so its name comes from the folder list.
  assert.equal(gap({ reason: 'member_unavailable', index_id: IMPORTER, cause: 'not_indexed' }), 'Importer has no index yet, so it was not searched.');
  assert.equal(gap({ reason: 'member_unavailable', index_id: 'idx_' + '9f'.repeat(16) }), 'A folder could not be read.');
  assert.equal(gap({ reason: 'a_later_reason' }), 'Part of the selected locations was not examined.');
});

test('each failure gets a title, a plain sentence and one way on, without a code', () => {
  const refused = (code, more = {}) => ({ kind: 'refused', code, message: 'raw text', retryable: false, ...more });
  const expected = [
    [refused('scoped_read_unavailable'), 'revoked', 'These locations are no longer available', 'where'],
    [refused('read_context_changed', { details: { kind: 'changed', what: 'scope' } }), 'revoked', 'The selected locations changed', 'reload'],
    [refused('read_context_changed', { details: { kind: 'changed', what: 'publication' } }), 'changed', 'The index changed', 'reload'],
    [refused('stale_continuation'), 'changed', 'The index changed', 'reload'],
    [refused('continuation_invalid'), 'changed', 'This list of results expired', 'reload'],
    [refused('continuation_mismatch'), 'changed', 'This list of results expired', 'reload'],
    [refused('group_review_required'), 'where', 'This group needs review', 'groups'],
    [refused('scope_required'), 'where', 'Choose where to search', 'where'],
    [refused('invalid_arguments'), 'input', 'AIRK cannot read this question', null],
    [refused('index_unavailable'), 'failed', 'The index is not ready', 'diagnostics'],
    [refused('index_unavailable', { retryable: true }), 'failed', 'The index is not ready', 'retry'],
    [refused('queue_full', { retryable: true }), 'failed', 'The service is busy', 'retry'],
    [refused('a_later_code', { retryable: true }), 'failed', 'Find did not finish', 'retry'],
    // The service said that the same request fails again, so nothing offers it.
    [refused('a_later_code'), 'failed', 'Find failed', 'diagnostics'],
    [{ kind: 'cut_off' }, 'revoked', 'Access ended', 'retry'],
    [{ kind: 'signed_out' }, 'revoked', 'This page is signed out', null],
    [{ kind: 'unreachable' }, 'failed', 'The service did not answer', 'retry'],
    [{ kind: 'not_served' }, 'not_served', 'Find is not yet available', null],
  ];
  for (const [failure, kind, title, action] of expected) {
    const problem = words.problemOf(failure, 'Find');
    assert.deepEqual([problem.kind, problem.title, problem.action], [kind, title, action], title);
    assert.doesNotMatch(problem.title + problem.text, /[a-z]_[a-z]|raw text|undefined/, title);
  }
  assert.equal(words.problemOf({ kind: 'cancelled' }, 'Find'), null);
  assert.equal(words.problemOf(refused('registry_busy', { retryable: true, retryAfterMs: 250 }), 'Find').text, 'Try again in a second.');
  assert.equal(words.problemOf(refused('registry_busy', { retryable: true, retryAfterMs: 4_200 }), 'Find').text, 'Try again in 5 seconds.');
  assert.deepEqual(words.problemOf(refused('scope_name_ambiguous', { details: { kind: 'candidates', names: ['folder:Specs', 'group:Specs'] } }), 'Find').candidates, ['folder:Specs', 'group:Specs']);
  assert.deepEqual(['source_missing', 'stale', 'scope_refused'].map(code => { const { title, action } = words.previewProblem(refused(code)); return [title, action]; }),
    [['Original unavailable', 'locate'], ['Saved file changed', 'refresh'], ['This file is outside the selected locations', 'where']]);
});

test('a position of Rust reads as a person would look it up', () => {
  const positions = contract('evidence').filter(entry => entry.type === 'citation').map(({ case: name, value }) => [name, locator.citationText(value)]);
  assert.deepEqual(Object.fromEntries(positions), {
    'a code range': 'csv.rs:87–89', 'one worksheet cell': 'Payments.xlsx · Payouts!D18', 'a worksheet rectangle': 'Payments.xlsx · Payouts!B18:D18', 'the last worksheet cell': 'Payments.xlsx · Payouts!XFD1048576',
    'a whole worksheet row': 'Payments.xlsx · Payouts, row 18', 'a document table row': 'Spec.docx · table 1, row 3', 'a script inside a page': 'index.html · code embedded in this file',
  });
});

test('a preview asks for the place around the citation and stays inside the sheet', () => {
  const preview = (path, location, cells) => locator.previewInput({ at: at(path), revision: REVISION, content_hash: 'aa', location, spelled: path, ...(cells ? { cells } : {}) }, 'Exporter', NONE);
  const sheet = (row, cells) => { const { folder: _, path: __, ...rest } = preview('Payments.xlsx', { WorksheetRow: { sheet: 'Payouts', row } }, cells); return rest; };
  assert.deepEqual(preview('src/csv.rs', { Lines: { start: 1, end: 1 } }), { folder: 'Exporter', path: 'src/csv.rs', lines: { start: 1, end: 3 } });
  assert.deepEqual(sheet(18, 'D18'), { sheet: 'Payouts', range: 'C17:D19' });
  assert.deepEqual(sheet(1, 'A1'), { sheet: 'Payouts', range: 'A1:A2' });
  // The last cell of a sheet has no row below it. The service refuses a range beyond the sheet.
  assert.deepEqual(sheet(1_048_576, 'XFD1048576'), { sheet: 'Payouts', range: 'XFC1048575:XFD1048576' });
  assert.deepEqual(sheet(16, 'B16:D18'), { sheet: 'Payouts', range: 'A15:D19' });
  assert.deepEqual(sheet(18), { sheet: 'Payouts', row: 18 });
  assert.deepEqual(preview('Review.pptx', { Slide: { number: 4 } }), { folder: 'Exporter', path: 'Review.pptx', slide: 4 });
  assert.deepEqual(preview('notes.txt', null), { folder: 'Exporter', path: 'notes.txt' });
  // A place inside a script cannot be asked for. The page says where it is instead of marking the wrong lines.
  const script = golden('evidence', 'citation', 'a script inside a page');
  assert.deepEqual(locator.previewInput({ ...script, spelled: 'index.html' }, 'Exporter', NONE), { folder: 'Exporter', path: 'index.html' });
  assert.match(locator.mappedText(script.location), /^The cited text is code that is embedded in this file \(bytes .+ of the file\)\.$/);
});

test('a folder root is an empty path in a reply and a dot in a request, and only a known source has a name', () => {
  const folders = roots => ({ ...NONE, folders: [{ id: EXPORTER, name: 'Exporter', complete: true, roots }] });
  const roots = path => [{ id: ROOT, primary: true, alias: null, path }, { id: SECOND, primary: false, alias: 'shared', path: path + 'S' }, { id: 'src_unnamed', primary: false, alias: null, path: path + 'U' }];
  const windows = folders(roots('D:\\work\\exporter')), posix = folders(roots('/work/exporter'));
  assert.deepEqual([at(''), at('src/csv.rs'), at('', SECOND), at('src/csv.rs', SECOND), at('src/csv.rs', 'src_unnamed'), at('src/csv.rs', 'src_absent')].map(place => locator.selectorPath(place, windows)),
    ['.', 'src/csv.rs', '@shared', '@shared/src/csv.rs', null, null]);
  assert.equal(locator.absolutePath(at(''), windows), 'D:\\work\\exporter');
  assert.equal(locator.absolutePath(at('src/csv.rs'), windows), 'D:\\work\\exporter\\src\\csv.rs');
  assert.equal(locator.absolutePath(at('src/csv.rs'), posix), '/work/exporter/src/csv.rs');
  assert.equal(locator.absolutePath(at('src/csv.rs', 'src_absent'), posix), null);
});

test('the claims of Rust are told as they are, with their conditions and doubts', () => {
  const claim = name => golden('claims', 'claim', name), told = Object.fromEntries(contract('claims').filter(entry => entry.type === 'claim').map(({ case: name, value }) => [name, words.claimText(value)]));
  assert.equal(told['an observed property'], 'Declared version: 1.2');
  const { statement } = claim('a conditional relationship with a disagreeing source');
  assert.ok(told['a conditional relationship with a disagreeing source'].endsWith(` when ${statement.condition}`));
  assert.equal(told['an unresolved reference'].endsWith('which AIRK could not resolve') || /which could be/.test(told['an unresolved reference']), true);
  assert.equal(told['a target outside the selection'], 'depends on something outside the selected locations');
  const reply = { schema: 'airk.profile/1', member_total: exact(1), claims: [{ ...claim('a conditional relationship with a disagreeing source'), section: 'interfaces' }], sections: [] };
  assert.match(markdown.briefingMarkdown({ status: status('current', []), reply, more: false, where: 'Payments', scopes: NONE }), /Disputed by `/);
});

const relationship = (more = {}) => ({ role: 'test', support: 'candidate', basis: 'inferred', subject: { kind: 'file', at: at('checks/x.py'), name: 'x.py' }, relation: 'tests', target: { state: 'outside_selection' }, condition: null,
  rule: { id: 'map.test', version: 1 }, citations: [], target_citations: [], missing: [], ...more });
test('missing evidence says why it is missing, and a relationship names its other end', () => {
  const missing = (gap, evidence, check) => words.missingText({ gap, evidence, check });
  assert.equal(missing('no_supporting_evidence', 'end_to_end_test', 'end_to_end_test'), 'No end-to-end test was found. Run an end-to-end test.');
  assert.equal(missing('ambiguous', 'unique_definition', 'qualify_target'), 'More than one definition fits. Name the folder or file of the target.');
  // A limit is not the absence of a definition.
  assert.equal(missing('budget', 'unique_definition', 'narrow_request'), 'The one definition was not settled. A limit ended the read first. Search fewer locations.');
  assert.equal(missing('outside_selection', 'consumer', 'widen_selection'), 'A consumer was not settled. It may be outside the selected locations. Search more locations.');
  assert.equal(missing('budget', 'coverage', 'folder_status'), 'Part of the selection was not settled. A limit ended the read first. See which folder gave no evidence.');
  assert.equal(words.relationshipText(relationship()), 'x.py tests something outside the selected locations. Test not run.');
  const checks = [{ at: at('checks/x.py'), check: 'matched' }, { at: at('docs/spec.md'), check: 'mismatch' }], end = (path, line) => ({ at: at(path), revision: REVISION, content_hash: 'aa', location: { Lines: { start: line, end: line } } });
  const row = rows.mapRow(relationship({ citations: [end('checks/x.py', 3)], target_citations: [end('docs/spec.md', 9), end('src/far.rs', 1)] }), checks, status(), 0);
  assert.deepEqual([row.check, row.otherChecks], ['matched', ['mismatch', null]]);
  // One file behind several rows is one source.
  assert.deepEqual(rows.distinctChecks([{ at: at('a'), check: 'matched' }, { at: at('a'), check: 'matched' }, { at: at('b'), check: null }]), ['matched', null]);
});

const row = (more = {}) => ({ key: 0, identity: 'a', source: { at: at('src/csv.rs'), revision: REVISION, content_hash: 'aa', location: { Lines: { start: 87, end: 89 } }, spelled: 'src/csv.rs' }, others: [], otherChecks: [], category: 'code', role: null,
  label: 'csv.rs', tone: 'code', icon: 'code', text: 'let settlement_date = payout.submitted_at.date();', quoted: true, folder: 'Exporter', reason: 'Defines settlement_date', check: 'matched', ...more });
const SOURCES = { ...NONE, folders: [{ id: EXPORTER, name: 'Exporter', complete: true, roots: [{ id: ROOT, primary: true, alias: null, path: '/e' }, { id: SECOND, primary: false, alias: 'shared', path: '/s' }] }] };

test('the copied citations hold each source, its revision, what was checked and what is open', () => {
  const missing = row({ source: null, category: null, role: 'compatibility', label: 'Compatibility', quoted: false, text: 'No end-to-end test was found.', reason: 'Unknown', check: null });
  const supported = row({ others: [{ ...row().source, at: at('api/date.rs', SECOND), location: { Lines: { start: 4, end: 4 } }, spelled: undefined }], otherChecks: ['mismatch'] });
  assert.equal(markdown.citationsMarkdown({ title: 'settlement date', where: 'Payments · 3 folders', status: status('current', []), scopes: SOURCES, rows: [supported, missing], filters: ['Exclude Tests'],
    listing: 'More results available', listed: 5, open: ['No tests ran.'] }), `## settlement date

Payments · 3 folders · 2 selected of 5 listed · Exclude Tests · more results available

- csv.rs: [\`src/csv.rs:87–89\`](Exporter/src/csv.rs#L87-L89) in Exporter · revision 8ab71e2
  Defines settlement\\_date. \`let settlement_date = payout.submitted_at.date();\`
  Source verified.
  - Supported by \`@shared/api/date.rs:4\` in Exporter · revision 8ab71e2. Source changed since indexing.
- Compatibility
  Unknown. No end-to-end test was found.
  Source not checked.

**Freshness** The index is current.

**Open questions**

- No tests ran.

**Revisions**

- Exporter: \`${REVISION}\`
`);
});

test('the briefing keeps to the size of the service and counts what did not fit', () => {
  const claims = Array.from({ length: 40 }, (_, at_) => ({ section: 'stack', subject: { kind: 'component', at: at(''), name: `Component ${at_} ${'é'.repeat(60)}` }, statement: { kind: 'property', property: 'language', value: 'Rust' }, basis: 'observed', rule: { id: 'r', version: 1 }, citations: [] }));
  const brief = (more, count) => markdown.briefingMarkdown({ status: status('current', []), reply: { schema: 'airk.profile/1', member_total: exact(2), claims: claims.slice(0, count), sections: [{ section: 'stack', shown: count, total: UNKNOWN }] }, more, where: 'Payments · 2 folders', scopes: NONE });
  const long = brief(true, 40), left = Number(/(\d+) more facts of this briefing did not fit/.exec(long)[1]);
  assert.ok(new TextEncoder().encode(long).length <= 4_096);
  assert.equal(long.match(/^- Component/gm).length + left, 40);
  // The first claims of the service stay, in its order.
  assert.match(long, /- Component 0 [\s\S]*- Component 1 /);
  assert.match(long, /More facts exist than this briefing shows\./);
  assert.match(long, /\*\*Not settled\*\* stack\./);
  const short = brief(false, 2);
  assert.match(short, /This is the whole briefing\./);
  assert.doesNotMatch(short, /did not fit|airk-r1/);
  assert.doesNotMatch(brief(false, 40), /This is the whole briefing/);
});

test('a briefing with many gaps and folders stays within the size and counts what it leaves out', () => {
  const members = Array.from({ length: 60 }, (_, index) => ({ index_id: `idx_${index}`, name: `A folder with a rather long name ${index}`, revision: 'r1' }));
  const many = { ...status('unknown', []), members, coverage: 'partial', coverage_gaps: members.map(({ index_id }) => ({ reason: 'scan_incomplete', index_id })) };
  const claims = Array.from({ length: 12 }, (_, index) => ({ section: 'stack', subject: { kind: 'component', at: { index_id: 'idx_0', source_root_id: 'src_0', path: '' }, name: `Part ${index}` },
    statement: { kind: 'property', property: 'language', value: 'Rust '.repeat(20) }, basis: 'observed', rule: { id: 'profile.stack', version: 1 }, citations: [] }));
  const text = markdown.briefingMarkdown({ status: many, reply: { schema: 'airk.profile/1', member_total: exact(60), claims, sections: [{ section: 'stack', shown: 12, total: exact(12) }] }, more: false, where: 'Everything', scopes: NONE });
  assert.ok(new TextEncoder().encode(text).length <= 4_096);
  const told = text.match(/is only partly indexed\./g).length, facts = text.match(/Part \d+/g).length;
  assert.ok(told > 0 && facts > 0);
  assert.ok(text.includes(`${60 - told} more gaps did not fit.`), 'every gap is told or counted');
  assert.ok(facts === 12 || text.includes(`${12 - facts} more fact`), 'every fact is told or counted');
  assert.doesNotMatch(text, /This is the whole briefing/);
});

test('while the service is away the line gives the time of the last check and is not green', () => {
  const now = Date.UTC(2026, 2, 4, 12), then = now - 120_000, folder = { index_id: 'idx_1', describes: 'folder', state: 'current', checked_unix_ms: then, last_reconciled_unix_ms: then };
  const read = { ...status('current', []), folders: [folder, { ...folder, checked_unix_ms: now }] }, clock = new Date(then).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
  assert.deepEqual([words.freshnessWords(read, now), words.freshnessWords(read, now, true)].map(({ tone, parts }) => [tone, parts]),
    [['good', ['Index current', 'checked 2 min ago']], ['none', [`Last check ${clock}`, 'Index current']]]);
  assert.ok(words.clockTime(then - 3 * 86_400_000, now).length > clock.length, 'another day has its date');
  assert.equal(words.freshnessWords({ ...read, index_freshness: 'changes_detected' }, now, true).tone, 'warn');
});

test('indexed text stays text in the copied Markdown', () => {
  assert.equal(markdown.code('a `b` c'), '`` a `b` c ``');
  assert.equal(markdown.code('one\ntwo'), '`one\\u{a}two`');
  assert.equal(markdown.plain('[open](javascript:x) <b>'), '\\[open\\](javascript:x) \\<b\\>');
  assert.equal(markdown.plain('safe\u202etxt'), 'safe\\\\u{202e}txt');
});

test('a kept view that is damaged, old or foreign cannot widen a search or break the page', () => {
  assert.equal(state.savedView({ schema: 'airk.workbench-view/2' }), null);
  assert.equal(state.savedView('text'), null);
  const view = state.savedView({ schema: 'airk.workbench-view/3', tab: 'records', base: { kind: 'named', name: 'group:Payments' }, locations: { include: [{ mode: 'subtree', at: { path: 7 } }] },
    find: { query: 'payout', asked: 'payout', match: 'fuzzy', kind: 'definition', order: 'newest', limit: 500 }, filters: { categories: ['code', 'secrets'], languages: [3] }, unkept: ['map', 'records'],
    positions: { find: { context: { scope: 'c4', publications: [{}] } }, map: { context: { scope: 'c4', publications: [] }, pages: 9_999, scroll: -4, opened: 1.5, checked: [0, -1, 'x', 2] } } });
  assert.equal(view.tab, 'overview');
  // The inclusion list lost its only entry. It stays an empty list, so the read is refused instead of widened.
  assert.deepEqual(view.locations, { include: [] });
  assert.deepEqual(view.find, { query: 'payout', asked: 'payout', match: 'terms', kind: 'definition', order: 'best', limit: null, detail: false });
  assert.deepEqual([view.filters, view.positions, view.unkept], [{ categories: ['code'] }, { map: { context: { scope: 'c4', publications: [] }, opened: null, checked: [0, 2], pages: 1, scroll: 0 } }, ['map']]);
  assert.deepEqual(state.preferencesOf({ per_page_find: 500 }, 'posix'), { per_page_find: 8, per_page_map: 4, shell: 'posix' });
});

test('a citation has the icon of what it opens', () => {
  const icon = (path, location) => rows.sourceIcon({ at: at(path), location });
  const lines = { Lines: { start: 3, end: 5 } };
  assert.deepEqual([icon('src/csv.rs', lines), icon('README.md', lines), icon('docs/Guide.MDX', lines), icon('notes.markdown', null), icon('src/csv.rs', null)],
    ['code', 'document', 'document', 'document', 'code']);
  assert.equal(icon('Payments.xlsx', { WorksheetRow: { sheet: 'Payouts', row: 18 } }), 'sheet');
  assert.equal(icon('Requirements.docx', { Block: { number: 12 } }), 'document');
});

test('a document that may hold requirements is a place to look and never a requirement', () => {
  const lead = path => ({ section: 'requirements', subject: { kind: 'file', at: at(path), name: path.split('/').at(-1) }, basis: 'unknown',
    statement: { kind: 'property', property: 'requirement_location', value: 'uninspected' }, rule: { id: 'office', version: 1 }, gaps: ['no_supporting_evidence'] });
  const stated = { ...lead('docs/rules.md'), basis: 'documented', statement: { kind: 'property', property: 'requirement_id', value: 'PAY-1047' }, gaps: [] };
  const card = claims => overviewView.summaryCards({ schema: 'airk.profile/1', member_total: exact(1), claims, sections: [{ section: 'requirements', shown: claims.length, total: least(claims.length) }] }, true)
    .find(entry => entry.focus === 'requirements');
  assert.equal(words.claimText(lead('docs/Payments.xlsx')), 'May hold requirements. AIRK did not read it for this overview: docs/Payments.xlsx');
  assert.deepEqual([card([lead('docs/Payments.xlsx')]).title, card([lead('a.docx'), lead('b.docx')]).title], ['At least 1 document to look in', 'At least 2 documents to look in']);
  assert.equal(card([lead('docs/Payments.xlsx'), stated]).title, 'PAY-1047');
});
