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
    { state: 'changes_detected', tone: 'warn', parts: ['Last checked 2 hours ago', '3 changes detected', 'Specs'] });
  assert.deepEqual(line(status('changes_detected', [folder(EXPORTER, 'changes_detected', { changes: 1 }), folder(SPECS, 'changes_detected')])).parts, ['Changes detected']);
  assert.deepEqual(line(status('unknown', [folder(EXPORTER, 'unknown', { reason: 'never_indexed' })])).parts, ['Freshness unknown', 'Never indexed']);
  assert.deepEqual(line(status('refreshing', [folder(EXPORTER, 'refreshing')])).parts, ['Refreshing', 'Showing earlier results']);
  assert.equal(line(status()), null);
  // A read that left something out never looks whole, whatever the folders that answered say.
  const cut = line(status('current', [folder(EXPORTER, 'current')], { coverage: 'partial', coverage_gaps: [{ reason: 'time_budget' }] }));
  assert.deepEqual([cut.tone, cut.parts[0]], ['warn', 'Partly searched']);
});

test('a folder with a dated check has calm words: never current, never "changes are ignored", and unknown for every other reason', () => {
  const line = reply => words.freshnessWords(reply, NOW);
  const last = NOW - 2 * MINUTE, unwatched = (index, more = {}) => folder(index, 'unknown', { reason: 'unwatched', last_reconciled_unix_ms: last, ...more });
  assert.deepEqual(line(status('unknown', [unwatched(EXPORTER)])), { state: 'unknown', tone: 'none', parts: ['Last checked 2 min ago', 'Watching off'] });
  // A watched folder on a Mac is `polled`: a change is found when it is noticed, so the words never say that it is ignored.
  assert.deepEqual(line(status('unknown', [unwatched(EXPORTER, { reason: 'polled' })])).parts, ['Last checked 2 min ago', 'Later changes may be missing']);
  // Folders with different limits, checked at different times: the oldest check, and the statement that holds for each.
  assert.deepEqual(line(status('unknown', [unwatched(EXPORTER, { reason: 'polled' }), unwatched(SPECS, { last_reconciled_unix_ms: NOW - 3 * HOUR })])).parts, ['Oldest check 3 hours ago', 'Later changes may be missing']);
  assert.deepEqual(line(status('unknown', [unwatched(EXPORTER), unwatched(SPECS, { last_reconciled_unix_ms: NOW - 3 * HOUR })])).parts, ['Oldest check 3 hours ago', 'Later changes may be missing', 'Watching off']);
  assert.deepEqual(line(status('unknown', [unwatched(EXPORTER), unwatched(SPECS)])).parts, ['Last checked 2 min ago', 'Watching off']);
  // The folder that limits the answer is named, and the oldest check gives the age.
  assert.deepEqual(line(status('unknown', [folder(EXPORTER, 'current'), unwatched(SPECS, { last_reconciled_unix_ms: NOW - 3 * HOUR })])),
    { state: 'unknown', tone: 'none', parts: ['Last checked 3 hours ago', 'Watching off', 'Specs'] });
  // Preserved: any other reason, or no finished check, is unknown and a warning. One such folder is enough.
  assert.deepEqual(line(status('unknown', [folder(EXPORTER, 'unknown', { reason: 'watch_gap', last_reconciled_unix_ms: last })])),
    { state: 'unknown', tone: 'warn', parts: ['Freshness unknown', 'Last checked 2 min ago'] });
  assert.deepEqual(line(status('unknown', [folder(EXPORTER, 'unknown', { reason: 'unwatched' })])), { state: 'unknown', tone: 'warn', parts: ['Freshness unknown'] });
  assert.deepEqual(line(status('unknown', [unwatched(EXPORTER), folder(SPECS, 'unknown', { reason: 'reconciliation_failed', last_reconciled_unix_ms: last })])).parts, ['Freshness unknown', 'Last checked 2 min ago']);
  // A report about a part of a folder is not dated from the check of the whole folder.
  assert.deepEqual(line(status('unknown', [unwatched(EXPORTER, { describes: 'selection' })])), { state: 'unknown', tone: 'warn', parts: ['Freshness unknown'] });
  assert.deepEqual(line(status('current', [folder(EXPORTER, 'current', { describes: 'selection' })])).parts, ['Index current']);
  assert.doesNotMatch(words.folderFreshnessText(unwatched(EXPORTER, { describes: 'selection' }), NOW), /ago/);
  // Preserved: a read that left something out stays a warning.
  const cut = line(status('unknown', [unwatched(EXPORTER)], { coverage: 'partial', coverage_gaps: [{ reason: 'time_budget' }] }));
  assert.deepEqual([cut.tone, cut.parts], ['warn', ['Partly searched', 'Freshness unknown', 'Last checked 2 min ago']]);
  // Preserved: only the service says current, and then the line says it, with or without watching.
  assert.deepEqual(line(status('current', [folder(EXPORTER, 'current', { reason: 'unwatched', last_reconciled_unix_ms: NOW - 20_000 })])).parts, ['Index current', 'checked just now']);
  for (const reply of [status('unknown', [unwatched(EXPORTER)]), status('unknown', [unwatched(EXPORTER, { reason: 'polled' })])]) assert.doesNotMatch(line(reply).parts.join(' '), /current/i);

  // Details: one line for each folder.
  assert.equal(words.folderFreshnessText(unwatched(EXPORTER), NOW), 'Watching off · last checked 2 min ago');
  assert.equal(words.folderFreshnessText(unwatched(EXPORTER, { reason: 'polled' }), NOW), 'Later changes may be missing · last checked 2 min ago');
  assert.equal(words.folderFreshnessText(folder(EXPORTER, 'unknown', { reason: 'watch_gap', last_reconciled_unix_ms: last }), NOW), 'Freshness unknown · some change events were missed · last checked 2 min ago');
  assert.equal(words.folderFreshnessText(folder(EXPORTER, 'unknown', { reason: 'unwatched' }), NOW), 'Freshness unknown · not watched for changes');
  assert.equal(words.folderFreshnessText(folder(EXPORTER, 'unknown', { reason: 'polled' }), NOW), 'Freshness unknown · later changes may be missing');
  // A refresh that has just finished accounts for the saved files, so the line does not doubt it.
  assert.equal(words.folderFreshnessText(folder(EXPORTER, 'current', { reason: 'polled', last_reconciled_unix_ms: NOW - 20_000 }), NOW), 'Index current · last checked just now');
  assert.equal(words.folderFreshnessText(folder(EXPORTER, 'current', { reason: 'unwatched', last_reconciled_unix_ms: NOW - 20_000 }), NOW), 'Index current · not watched for changes · last checked just now');
  assert.equal(words.folderFreshnessText(folder(EXPORTER, 'changes_detected', { reason: 'polled', changes: 3 }), NOW), '3 changes detected · later changes may be missing');

  // Copied text is read later: it has the time of the check, in UTC, and no "2 min ago".
  assert.deepEqual(words.datedSince(status('unknown', [unwatched(EXPORTER), unwatched(SPECS, { last_reconciled_unix_ms: NOW - 3 * HOUR })])), { at: NOW - 3 * HOUR, several: true, off: true });
  assert.deepEqual(words.datedSince(status('unknown', [unwatched(EXPORTER, { reason: 'polled' })])), { at: last, several: false, off: false });
  assert.equal(words.datedSince(status('unknown', [unwatched(EXPORTER), folder(SPECS, 'unknown', { reason: 'watch_gap', last_reconciled_unix_ms: last })])), null);
  assert.equal(words.datedSince(status('current', [folder(EXPORTER, 'current')])), null);
  const copied = reply => markdown.citationsMarkdown({ title: 'orchard', where: 'Exporter', status: reply, scopes: NONE, rows: [], filters: [], listing: 'All results listed', listed: 0, open: [] });
  assert.match(copied(status('unknown', [unwatched(EXPORTER)])), /\n\*\*Freshness\*\* AIRK last checked this folder on 2026-03-04 11:58 UTC, and watching is off\. Later changes may be missing\.\n/);
  assert.match(copied(status('unknown', [unwatched(EXPORTER, { reason: 'polled' })])), /\n\*\*Freshness\*\* AIRK last checked this folder on 2026-03-04 11:58 UTC\. Later changes may be missing\.\n/);
  assert.match(copied(status('unknown', [unwatched(EXPORTER, { reason: 'polled' }), unwatched(SPECS, { last_reconciled_unix_ms: NOW - 3 * HOUR })])), /\n\*\*Freshness\*\* The oldest check of these folders was on 2026-03-04 09:00 UTC\. Later changes may be missing\.\n/);
  assert.match(copied(status('unknown', [folder(EXPORTER, 'unknown', { reason: 'watch_gap', last_reconciled_unix_ms: last })])), /\n\*\*Freshness\*\* It is not known whether the index is current\.\n/);
});

test('mixed copied citations and briefings use the unknown sentence for the whole answer', () => {
  const dated = index => folder(index, 'unknown', { reason: 'unwatched', last_reconciled_unix_ms: NOW - HOUR });
  const citation = { title: 'Payments', where: 'Payments', scopes: NONE, rows: [], filters: [], listing: 'All results listed', listed: 0, open: [] };
  const briefing = { where: 'Payments', scopes: NONE, reply: { sections: [], claims: [] }, more: false };
  const two = status('unknown', [folder(EXPORTER, 'current'), dated(SPECS)]);
  const three = {
    ...two,
    members: [...two.members, { index_id: IMPORTER, name: 'Importer', revision: REVISION }],
    folders: [...two.folders, dated(IMPORTER)],
  };
  for (const reply of [two, three]) {
    const citations = markdown.citationsMarkdown({ ...citation, status: reply });
    const brief = markdown.briefingMarkdown({ ...briefing, status: reply });
    assert.match(citations, /\*\*Freshness\*\* It is not known whether the index is current\./);
    assert.match(brief, /Exporter,? (?:Specs and Importer|and Specs) · It is not known whether the index is current\./);
    assert.doesNotMatch(citations + brief, /this folder|these folders/);
  }
});

test('only a jointly dated check supplies the age and an away line keeps the report time', () => {
  const dated = folder(EXPORTER, 'unknown', { reason: 'unwatched', last_reconciled_unix_ms: NOW - 3 * HOUR });
  const undated = folder(SPECS, 'unknown', { reason: 'unwatched' });
  const change = { ...dated, state: 'changes_detected', reason: undefined, changes: 3 };
  assert.deepEqual(words.freshnessWords(status('unknown', [dated, undated]), NOW).parts, ['Freshness unknown']);
  const report = 'Last check ' + new Date(dated.checked_unix_ms).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
  assert.deepEqual(words.freshnessWords(status('changes_detected', [change]), NOW, true).parts, [report, '3 changes detected']);
});

test('an away line for dated folders gives the oldest check and includes a date for earlier days', () => {
  const now = new Date(2026, 2, 4, 12).getTime();
  const older = new Date(2026, 2, 3, 9), first = new Date(2026, 2, 4, 9), latest = new Date(2026, 2, 4, 10);
  const time = at => at.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
  const dated = (index, check) => folder(index, 'unknown', {
    reason: 'unwatched', checked_unix_ms: now - 20_000, last_reconciled_unix_ms: check.getTime(),
  });
  const parts = folders => words.freshnessWords(status('unknown', folders), now, true).parts;
  assert.deepEqual(parts([dated(EXPORTER, first)]), [`Last check ${time(first)}`, 'Watching off']);
  assert.deepEqual(parts([dated(EXPORTER, latest), dated(SPECS, first)]),
    [`Last check ${time(first)}`, 'Later changes may be missing', 'Watching off']);
  assert.deepEqual(parts([dated(EXPORTER, older)]), [`Last check ${older.toLocaleDateString()} ${time(older)}`, 'Watching off']);
});

test('the Workbench rounds down the age of a check like the terminal', () => {
  assert.equal(words.ago(NOW - 90 * MINUTE, NOW), '1 hour ago');
  assert.equal(words.ago(NOW - 47.6 * HOUR, NOW), '47 hours ago');
  assert.equal(words.ago(NOW - 59_900, NOW), 'just now');
  assert.equal(words.ago(NOW - 119_900, NOW), '1 min ago');
  assert.equal(words.ago(NOW - 48 * HOUR, NOW), '2 days ago');
});

test('an empty list says which kind of empty it is', () => {
  const empty = (total, cut = false, wholeWords = false) => { const { title, text } = words.emptyText('match', total, { cut, searched: true, wholeWords }); return `${title}. ${text}`.trim(); };
  const texts = [empty(exact(0)), empty(exact(0), false, true), empty(UNKNOWN), empty(least(512)), empty(exact(0), true), empty(exact(0), true, true)];
  assert.deepEqual(texts, ['No matches.', 'No matches. Search matches whole words. Try the full word.', 'No match is listed. AIRK does not know how many there are.', 'No match is listed. AIRK counted at least 512 matches but could list none here. Search fewer locations.',
    'No match is listed so far. Some of it was not examined, so there may be more.', 'No match is listed so far. Some of it was not examined, so there may be more.']);
  assert.equal(words.emptyText('evidence', exact(0), { cut: false, searched: true }).text, 'This does not prove that nothing depends on it.');
  // No folder answered. So there is no list that could be empty.
  for (const total of [UNKNOWN, least(0), null]) assert.equal(words.emptyText('match', total, { cut: true, searched: false }).title, 'Nothing was searched');
  // Only a complete, exact zero may say that there is nothing.
  for (const total of [UNKNOWN, least(0), null, exact(3)]) for (const cut of [true, false]) assert.doesNotMatch(empty(total, cut), /^No matches/);
  assert.doesNotMatch(empty(exact(0), true), /^No matches/);
  // Whole-word tip applies only to plain terms/exact Find searches that are not file-name searches.
  const search = (match, kind = null) => ({ op: 'search', input: { query: 'orch', match, kind, filters: {}, order: 'best', limit: 8, detail: false } });
  assert.equal(words.wholeWordTipApplies('find', 'plain', search('terms')), true);
  assert.equal(words.wholeWordTipApplies('find', 'plain', search('exact')), true);
  assert.equal(words.wholeWordTipApplies('find', 'plain', search('phrase')), false);
  assert.equal(words.wholeWordTipApplies('find', 'plain', search('terms', 'file')), false);
  assert.equal(words.wholeWordTipApplies('find', 'expression', search('terms')), false);
  assert.equal(words.wholeWordTipApplies('find', 'expression', search('exact')), false);
  assert.equal(words.wholeWordTipApplies('map', 'plain', search('terms')), false);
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
  // What AIRK left out for its size is named, as far as this reader may know it.
  const size = more => gap({ reason: 'left_out_for_size', index_id: SPECS, ...more });
  assert.equal(size({ folders: 1, paths: ['old'] }), '1 folder in Specs was left out because the index was over a size limit: old.');
  assert.equal(size({ folders: 5, paths: ['old', 'runs/a'] }), '5 folders in Specs were left out because the index was over a size limit: old, runs/a and 3 more.');
  assert.equal(size({}), 'Some folders in Specs were left out because the index was over a size limit.');
  const generated = more => gap({ reason: 'generated_files', index_id: SPECS, ...more });
  assert.equal(generated({ files: 60 }), '60 files in Specs that a program wrote, such as logs or installed packages, are not in the index.');
  assert.equal(generated({ files: 1 }), '1 file in Specs that a program wrote, such as logs or installed packages, is not in the index.');
  assert.equal(generated({}), 'Files in Specs that a program wrote, such as logs or installed packages, are not in the index.');
  // A folder that did not answer is not among the members, so its name comes from the folder list.
  assert.equal(gap({ reason: 'member_unavailable', index_id: IMPORTER, cause: 'not_indexed' }), 'Importer has no index yet, so it was not searched.');
  assert.equal(gap({ reason: 'member_unavailable', index_id: 'idx_' + '9f'.repeat(16) }), 'A folder could not be read.');
  assert.equal(gap({ reason: 'files_in_use', index_id: SPECS, files: 1, stale_files: 1 }), '1 file in Specs is in use by another program (kept earlier content may be out of date).');
  assert.equal(gap({ reason: 'files_in_use', index_id: SPECS, files: 2, stale_files: 0 }), '2 files in Specs are in use by another program (not indexed yet).');
  assert.equal(gap({ reason: 'files_in_use', index_id: SPECS, files: 3, stale_files: 1 }), '3 files in Specs are in use by another program (1 file with kept earlier content that may be out of date).');
  assert.equal(gap({ reason: 'files_in_use', index_id: SPECS }), 'Specs has files in use by another program.');
  assert.equal(gap({ reason: 'skipped_links', index_id: SPECS, links: 1, directories: 1 }), 'AIRK does not follow links. 1 link to a folder in Specs was skipped.');
  assert.equal(gap({ reason: 'skipped_links', index_id: SPECS, links: 4, directories: 2 }), 'AIRK does not follow links. 4 links in Specs were skipped, 2 of them to folders.');
  assert.equal(gap({ reason: 'skipped_links', index_id: SPECS, links: 3 }), 'AIRK does not follow links. 3 links in Specs were skipped.');
  assert.equal(gap({ reason: 'skipped_links', index_id: SPECS }), 'AIRK does not follow links. Some links in Specs were skipped.');
  assert.equal(gap({ reason: 'renamed_import', index_id: SPECS }), 'A file in Specs imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses.');
  assert.equal(words.CHECKS.file_in_use, 'File in use; indexed content may be out of date');
  assert.equal(words.checkText('file_in_use'), 'File in use; indexed content may be out of date');
  assert.equal(words.checkText('unreadable', 'file_in_use'), 'File in use; indexed content may be out of date');
  assert.equal(words.checkText('matched', 'file_in_use'), null);
  assert.equal(words.checkText('mismatch', 'file_in_use'), 'Source changed since indexing');
  assert.equal(words.verifiedText(['matched', 'file_in_use']), '1 of 2 sources verified');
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
    [refused('left_out_for_size'), 'where', 'A selected location was left out of the index', 'where'],
    [refused('invalid_arguments'), 'input', 'AIRK cannot read this question', null],
    [refused('index_unavailable'), 'failed', 'The index is not ready', 'diagnostics'],
    [refused('index_unavailable', { retryable: true }), 'failed', 'The index is not ready', 'retry'],
    [refused('queue_full', { retryable: true }), 'failed', 'The service is busy', 'retry'],
    [refused('a_later_code', { retryable: true }), 'failed', 'Find did not finish', 'retry'],
    // The service said that the same request fails again, so nothing offers it.
    [refused('a_later_code'), 'failed', 'Find failed', 'diagnostics'],
    [refused('catalog_admission_pending', { retryable: true }), 'failed', 'AIRK is saving a change to your folders or access', 'retry'],
    [refused('catalog_connection_busy', { retryable: true }), 'failed', 'The service is busy', 'retry'],
    [refused('catalog_clock_pending', { retryable: true }), 'failed', 'The service is busy', 'retry'],
    [refused('policy_applying', { retryable: true }), 'failed', 'AIRK is applying a change to this folder', 'retry'],
    [refused('project_restart_backoff'), 'failed', 'AIRK could not start reading this folder', 'retry'],
    [refused('project_restart_backoff', { retryable: true, retryAfterMs: 100 }), 'failed', 'AIRK could not start reading this folder', 'retry'],
    [refused('catalog_revision_changed'), 'changed', 'The folder list changed', 'reload'],
    [{ kind: 'cut_off' }, 'revoked', 'The read was interrupted', 'retry'],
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
  assert.equal(words.problemOf(refused('catalog_admission_pending', { retryable: true }), 'Find').text, 'Try again in a few seconds.');
  assert.equal(words.problemOf(refused('catalog_revision_changed'), 'Find').text, 'Reload it, then try again.');
  for (const more of [{}, { retryable: true, retryAfterMs: 100 }]) {
    const { title, text } = words.problemOf(refused('project_restart_backoff', more), 'Find');
    assert.equal(`${title}. ${text}`, 'AIRK could not start reading this folder. On a Mac, check whether macOS is asking for access, then try again.');
  }
  assert.equal(words.problemOf({ kind: 'cut_off' }, 'Find').text, 'Run a new read.');
  assert.equal(words.problemOf(refused('registry_busy', { retryable: true, retryAfterMs: 250 }), 'Find').text, 'Try again in a second.');
  assert.equal(words.problemOf(refused('registry_busy', { retryable: true, retryAfterMs: 4_200 }), 'Find').text, 'Try again in 5 seconds.');
  assert.deepEqual(words.problemOf(refused('scope_name_ambiguous', { details: { kind: 'candidates', names: ['folder:Specs', 'group:Specs'] } }), 'Find').candidates, ['folder:Specs', 'group:Specs']);
  assert.deepEqual(['source_missing', 'stale', 'scope_refused'].map(code => { const { title, action } = words.previewProblem(refused(code)); return [title, action]; }),
    [['Original unavailable', 'locate'], ['Saved file changed', 'refresh'], ['This file is outside the selected locations', 'where']]);
});

test('a Rust member gap names a folder policy only when the cause is present', () => {
  const cases = JSON.parse(readFileSync(new URL('../../contracts-gen/evidence-member-cases.json', import.meta.url), 'utf8'));
  const status = golden('evidence', 'read_status', 'a protected reply with every detailed gap');
  const policy = words.gapText(cases.owner, status, NONE);
  assert.match(policy, /AIRK is applying a change to this folder\. Try again when its job has finished\./);
  assert.equal(words.gapText(cases.unrecognized_cause, status, NONE), words.gapText(cases.agent, status, NONE));
});

test('a position of Rust reads as a person would look it up', () => {
  const positions = contract('evidence').filter(entry => entry.type === 'citation').map(({ case: name, value }) => [name, locator.citationText(value)]);
  assert.deepEqual(Object.fromEntries(positions), {
    'a code range': 'src/csv.rs:87–89', 'one worksheet cell': 'Payments.xlsx · Payouts!D18', 'a worksheet rectangle': 'Payments.xlsx · Payouts!B18:D18', 'the last worksheet cell': 'Payments.xlsx · Payouts!XFD1048576',
    'a whole worksheet row': 'Payments.xlsx · Payouts, row 18', 'a document table row': 'Spec.docx · table 1, row 3', 'a script inside a page': 'index.html · code embedded in this file',
  });
  assert.equal(locator.citationText(golden('evidence', 'citation', 'a code range'), false), 'csv.rs:87–89');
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
  // Windows extended-length paths lose \\?\ for display on drive and UNC roots while Volume GUID and POSIX paths stay whole.
  const volume = '\\\\?\\Volume{01234567-89ab-cdef-0123-456789abcdef}\\exporter';
  const verbatim = folders([
    { id: ROOT, primary: true, alias: null, path: '\\\\?\\D:\\' },
    { id: SECOND, primary: false, alias: 'net', path: '\\\\?\\unc\\files\\share\\docs' },
    { id: 'src_vol', primary: false, alias: 'vol', path: volume },
  ]);
  assert.equal(locator.absolutePath(at('src/csv.rs'), verbatim), '\\\\?\\D:\\src\\csv.rs');
  assert.equal(locator.displayAbsolutePath(at(''), verbatim), 'D:\\');
  assert.equal(locator.displayAbsolutePath(at('src/csv.rs'), verbatim), 'D:\\src\\csv.rs');
  assert.equal(locator.displayAbsolutePath(at('spec.md', SECOND), verbatim), '\\\\files\\share\\docs\\spec.md');
  assert.equal(locator.displayAbsolutePath(at('a.rs', 'src_vol'), verbatim), `${volume}\\a.rs`);
  assert.equal(locator.displayPath('\\\\?\\UNC\\srv\\share\\a'), '\\\\srv\\share\\a');
  assert.equal(locator.displayPath('\\\\?\\C:\\work'), 'C:\\work');
  assert.equal(locator.displayPath('\\\\?\\D:/Work/Trip/'), 'D:/Work/Trip/');
  assert.equal(locator.displayPath(volume), volume);
  assert.equal(locator.displayPath('/work/exporter'), '/work/exporter');
  // Additional roots (aliased and unnamed) get distinct user-facing labels without exposing internal root IDs.
  const multi = folders([
    { id: ROOT, primary: true, alias: null, path: '/work/exporter' },
    { id: SECOND, primary: false, alias: 'other', path: '/work/other' },
    { id: 'src_unnamed_1', primary: false, alias: null, path: '/work/u1' },
    { id: 'src_unnamed_2', primary: false, alias: null, path: '/work/u2' },
  ]);
  const citeOf = root => ({ at: at('src/price.py', root), location: { Lines: { start: 12, end: 12 } } });
  assert.equal(locator.writtenCitationText(citeOf(ROOT), multi), 'src/price.py:12');
  assert.equal(locator.writtenCitationText(citeOf(SECOND), multi), '@other/src/price.py:12');
  const u1 = locator.writtenCitationText(citeOf('src_unnamed_1'), multi);
  const u2 = locator.writtenCitationText(citeOf('src_unnamed_2'), multi);
  assert.notEqual(u1, u2);
  assert.doesNotMatch(u1 + u2, /src_unnamed/);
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
  // Missing test and requirement advice never assumes a nonexistent test or requirement exists.
  assert.equal(missing('no_supporting_evidence', 'test', 'test_assertion'), 'No test was found. Consider adding a test before you change this code.');
  assert.equal(missing('no_supporting_evidence', 'requirement', 'requirement_review'), 'No requirement was found. Find the document that governs this code, or confirm there is none.');
  assert.equal(missing('no_supporting_evidence', 'renamed_import', 'read_source'), 'A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses. Read the source.');
  assert.equal(
    words.missingText({ gap: 'no_supporting_evidence', evidence: 'renamed_import', check: 'read_source', renamed_import: { at: at('use1.py'), line: 1 } }),
    'A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses. See use1.py, line 1.',
  );
  // C1: multi-folder status includes the folder name before the path.
  assert.equal(
    words.missingText({ gap: 'no_supporting_evidence', evidence: 'renamed_import', check: 'read_source', renamed_import: { at: at('use1.py', ROOT, SPECS), line: 1 } }, status()),
    'A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses. See Specs:use1.py, line 1.',
  );
  // Line past the end of an admitted file reports its indexed line limit.
  assert.equal(words.missingText({ gap: 'no_supporting_evidence', evidence: 'line_out_of_range', check: 'choose_valid_line', line_limit: { path: 'fees.rs', total_lines: 4 } }),
    'The indexed copy of fees.rs has only 4 lines. Choose a line from 1 to 4, or refresh the index if the file changed.');
  assert.equal(words.missingText({ gap: 'no_supporting_evidence', evidence: 'line_out_of_range', check: 'choose_valid_line', line_limit: { path: 'one.rs', total_lines: 1 } }),
    'The indexed copy of one.rs has only 1 line. Choose line 1, or refresh the index if the file changed.');
  assert.equal(words.missingText({ gap: 'no_supporting_evidence', evidence: 'line_out_of_range', check: 'choose_valid_line', line_limit: { path: 'empty.rs', total_lines: 0 } }),
    'The indexed copy of empty.rs has no lines. Choose another file or target, or refresh the index if the file changed.');
  assert.deepEqual(words.lineOutOfRangeEmpty([{ gap: 'no_supporting_evidence', evidence: 'line_out_of_range', check: 'choose_valid_line', line_limit: { path: 'fees.rs', total_lines: 4 } }]),
    { title: 'The indexed copy of fees.rs has only 4 lines', text: 'Choose a line from 1 to 4, or refresh the index if the file changed.' });
  assert.deepEqual(words.lineOutOfRangeEmpty([{ gap: 'no_supporting_evidence', evidence: 'line_out_of_range', check: 'choose_valid_line', line_limit: { path: 'empty.rs', total_lines: 0 } }]),
    { title: 'The indexed copy of empty.rs has no lines', text: 'Choose another file or target, or refresh the index if the file changed.' });
  // A path containing ". " is never split across title and body.
  assert.deepEqual(words.lineOutOfRangeEmpty([{ gap: 'no_supporting_evidence', evidence: 'line_out_of_range', check: 'choose_valid_line', line_limit: { path: 'notes v1. draft/fees.rs', total_lines: 4 } }]),
    { title: 'The indexed copy of notes v1. draft/fees.rs has only 4 lines', text: 'Choose a line from 1 to 4, or refresh the index if the file changed.' });
  assert.equal(words.lineOutOfRangeEmpty([{ gap: 'no_supporting_evidence', evidence: 'test', check: 'test_assertion' }]), null);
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

test('freshnessWords says Partial index when a never_indexed folder has scan_incomplete', () => {
  const now = Date.UTC(2026, 2, 4, 12);
  const folder = { index_id: 'idx_1', describes: 'folder', state: 'unknown', reason: 'never_indexed', checked_unix_ms: now };
  const unpublished = { ...status('unknown', []), folders: [folder] };
  assert.deepEqual(words.freshnessWords(unpublished, now).parts, ['Freshness unknown', 'Never indexed']);
  const partial = { ...status('unknown', []), coverage: 'partial', coverage_gaps: [{ reason: 'scan_incomplete', index_id: 'idx_1' }], folders: [folder] };
  assert.deepEqual(words.freshnessWords(partial, now).parts, ['Partly searched', 'Freshness unknown', 'Partial index']);
});

test('folderFreshnessText and refreshText show job activity, counts, elapsed time and no-progress duration', () => {
  const now = Date.UTC(2026, 2, 4, 12);
  const excl = words.folderFreshnessText({
    index_id: 'idx_1', describes: 'folder', state: 'current', checked_unix_ms: now,
    job: { job_id: '11'.repeat(32), kind: 'configure', phase: 'preparing', activity: 'applying_exclusion', processed: 120, total: 500, elapsed_ms: 80_000, unpaused_idle_ms: 45_000, stalled: false },
  }, now);
  assert.match(excl, /applying an exclusion/);
  assert.match(excl, /120 of 500 excluded files processed/);
  assert.match(excl, /running for 1m 20s/);
  assert.match(excl, /no progress for 45s/);

  const refresh = words.refreshText({
    id: 'idx_1', job_id: '22'.repeat(32), state: 'running', phase: 'discovering',
    processed: 250, total: null, paused: false, stalled: false, elapsedMs: 14_000, idleMs: 2_000,
  });
  assert.equal(refresh, 'Refreshing · looking for files · 250 files, total not known yet · running for 14s');
  const stalled = words.refreshText({
    id: 'idx_1', job_id: '22'.repeat(32), state: 'running', phase: 'publishing',
    processed: 0, total: null, paused: false, stalled: true, elapsedMs: 615_000, idleMs: 605_000,
  });
  assert.equal(stalled, 'Refreshing · no progress for 10m 5s · saving the index · running for 10m 15s');

  // Ruling 1 / S5: evidence replies with processed=0 & total=null omit bogus "0 files done",
  // and unit drives the noun for status replies.
  const evidenceNoCount = words.folderFreshnessText({
    index_id: 'idx_1', describes: 'folder', state: 'refreshing', checked_unix_ms: now,
    job: { job_id: '33'.repeat(32), processed: 0 },
  }, now);
  assert.doesNotMatch(evidenceNoCount, /0 files done/, `S5: evidence reply with no count must not say 0 files done: ${evidenceNoCount}`);

  const objectsChecked = words.folderFreshnessText({
    index_id: 'idx_1', describes: 'folder', state: 'current', checked_unix_ms: now,
    job: { job_id: '44'.repeat(32), kind: 'inspect', work: 'checking', phase: 'verifying', unit: 'objects_checked', processed: 1, elapsed_ms: 3_000 },
  }, now);
  assert.match(objectsChecked, /1 object checked/);
  assert.doesNotMatch(objectsChecked, /file checked/);

  const preparingChanges = words.refreshText({
    id: 'idx_1', job_id: '55'.repeat(32), state: 'running', phase: 'preparing', unit: 'changes_prepared',
    processed: 20, total: null, paused: false, stalled: false, elapsedMs: 45_000, idleMs: 44_000,
  });
  assert.match(preparingChanges, /20 changes prepared/);
  assert.doesNotMatch(preparingChanges, /20 files/);
});

test('recognized test files without a test project show as test files and never as tests that ran', () => {
  const testFile = path => ({
    section: 'tests',
    subject: { kind: 'folder', at: at(''), name: 'Exporter' },
    basis: 'inferred',
    statement: { kind: 'property', property: 'test_file', value: path },
    rule: { id: 'test-files', version: 1 },
    citations: [{ at: at(path), revision: REVISION, content_hash: 'aa', location: { Lines: { start: 1, end: 8 } } }],
  });
  const testProject = {
    section: 'tests',
    subject: { kind: 'component', at: at('crates/api'), name: 'api' },
    basis: 'inferred',
    statement: { kind: 'property', property: 'test_command', value: 'cargo test -p {package}' },
    rule: { id: 'tests-catalog', version: 1 },
    citations: [{ at: at('crates/api/Cargo.toml'), revision: REVISION, content_hash: 'aa', location: { Lines: { start: 1, end: 2 } } }],
  };
  assert.equal(words.claimText(testFile('tests/test_main.py')), 'Test file: tests/test_main.py');
  const card = (claims, total) => overviewView.summaryCards(
    { schema: 'airk.profile/1', member_total: exact(1), claims, sections: [{ section: 'tests', shown: claims.length, total }] },
    false,
  ).find(entry => entry.focus === 'tests');
  assert.deepEqual(
    [card([testFile('tests/test_main.py')], exact(1)).title, card([testFile('tests/test_main.py')], exact(1)).text],
    ['1 test file', 'No tests ran'],
  );
  assert.equal(card([testFile('tests/test_a.py'), testFile('tests/test_b.py')], exact(2)).title, '2 test files');
  assert.equal(card([testFile('tests/test_a.py'), testFile('tests/test_b.py')], least(8)).title, 'At least 8 test facts');
  assert.equal(card([testProject, testFile('scripts/test_extra.py')], exact(2)).title, '2 test facts');
  assert.equal(card([testFile('tests/test_a.py')], least(1)).title, 'At least 1 test fact');
  assert.equal(
    card(Array.from({ length: 8 }, (_, n) => testFile(`tests/test_${n + 1}.py`)), exact(9)).title,
    '9 test facts',
  );

  // When a folder's only recognized test files are left out in a fixture or
  // examples folder, Tests is at_least(0) with complete coverage: Overview and
  // the briefing say "Not settled" rather than "None found".
  const fixtureOnlyReply = {
    schema: 'airk.profile/1',
    member_total: exact(1),
    claims: [],
    sections: [{ section: 'tests', shown: 0, total: least(0) }],
  };
  const fixtureCard = overviewView.summaryCards(fixtureOnlyReply, false).find(entry => entry.focus === 'tests');
  assert.deepEqual([fixtureCard.title, fixtureCard.text], ['Not settled', 'No tests ran']);
  assert.deepEqual(overviewView.emptySections(fixtureOnlyReply, false), ['Not settled: tests.']);
  const fixtureBrief = markdown.briefingMarkdown({
    status: status('current', []),
    reply: fixtureOnlyReply,
    more: false,
    where: 'Exporter',
    scopes: SOURCES,
  });
  assert.match(fixtureBrief, /\*\*Not settled\*\* tests\./);
  assert.match(fixtureBrief, /No tests ran\./);
  assert.doesNotMatch(fixtureBrief, /None found|Nothing found/);

  const brief = markdown.briefingMarkdown({
    status: status('current', []),
    reply: {
      schema: 'airk.profile/1',
      member_total: exact(1),
      claims: [
        {
          section: 'components',
          subject: { kind: 'folder', at: at(''), name: 'Exporter' },
          basis: 'inferred',
          statement: { kind: 'property', property: 'entry_point', value: 'src/main.py' },
          rule: { id: 'entry-names', version: 1 },
          citations: [{ at: at('src/main.py'), revision: REVISION, content_hash: 'aa', location: { Lines: { start: 1, end: 6 } } }],
        },
        {
          section: 'stack',
          subject: { kind: 'folder', at: at(''), name: 'Exporter' },
          basis: 'observed',
          statement: { kind: 'property', property: 'language', value: 'python' },
          rule: { id: 'stack-languages', version: 1 },
          citations: [{ at: at('src/main.py'), revision: REVISION, content_hash: 'aa', location: { Lines: { start: 1, end: 6 } } }],
        },
        testFile('tests/test_main.py'),
      ],
      sections: [
        { section: 'components', shown: 1, total: exact(1) },
        { section: 'stack', shown: 1, total: exact(1) },
        { section: 'tests', shown: 1, total: exact(1) },
      ],
    },
    more: false,
    where: 'Exporter',
    scopes: SOURCES,
  });
  assert.match(brief, /\*\*Components\*\*[\s\S]*Entry point: src\/main\.py\. Inferred\. `src\/main\.py:1–6`[\s\S]*\*\*Stack\*\*[\s\S]*Language: python\. Observed\. `src\/main\.py:1–6`[\s\S]*\*\*Tests\*\*[\s\S]*Test file: tests\/test\\_main\.py\. Inferred\. `tests\/test_main\.py:1–8`[\s\S]*No tests ran\./);
});
