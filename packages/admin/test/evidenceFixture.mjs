// SPDX-License-Identifier: Apache-2.0
// The Payments investigation of docs/drastically-simplify, written by hand as
// the service would send it, and a loopback server that answers the browser with
// it. No reply is built from the code under test.
import { createServer } from 'node:http';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { createHash, randomUUID } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const hex = (digits, length) => digits.repeat(length / digits.length);
export const ids = {
  exporter: 'idx_' + hex('1a', 32), specs: 'idx_' + hex('2b', 32), importer: 'idx_' + hex('3c', 32), work: 'idx_' + hex('4d', 32),
  payments: 'prj_' + hex('5e', 32), payouts: 'prj_' + hex('6f', 32),
};
const roots = Object.fromEntries(['exporter', 'specs', 'importer', 'work'].map((name, at) => [name, 'src_' + hex(`${at + 1}${at + 1}`, 32)]));
const bindings = Object.fromEntries(['exporter', 'specs', 'importer', 'work'].map((name, at) => [name, hex(`a${at + 1}`, 64)]));
const names = { exporter: 'Exporter', specs: 'Specs', importer: 'Importer', work: 'Work' };
const paths = { exporter: 'D:\\work\\exporter', specs: 'D:\\work\\payments', importer: 'D:\\work\\importer', work: 'D:\\work' };
/** A `RevisionToken`: the folder's incarnation, the generation and the content digest. */
const revision = start => `airk-r1:${hex('0e', 32)}:7:${start.padEnd(64, '0')}`;
export const revisions = {
  exporter: revision('8ab71e2'), specs: revision('73be801'), importer: revision('35c80bd'), work: revision('52cad09'),
};
export const at = (folder, path) => ({ index_id: ids[folder], source_root_id: roots[folder], path });
const hash = path => createHash('sha256').update(path).digest('hex');
export const cite = (folder, path, location, cells) => ({ at: at(folder, path), revision: revisions[folder], content_hash: hash(path), location, ...(cells ? { cells } : {}) });
const lines = (start, end = start) => ({ Lines: { start, end } });
const sheetRow = (sheet, row) => ({ WorksheetRow: { sheet, row } });

const writer = cite('exporter', 'src/csv.rs', lines(87, 89)), definition = cite('specs', 'Payments.xlsx', sheetRow('Payouts', 18), 'D18');
const check = cite('exporter', 'checks/test_csv_export.py', lines(27)), consumer = cite('importer', 'tests/payout.rs', lines(31));
const requirement = cite('specs', 'Requirements.xlsx', sheetRow('Definitions', 27), 'B27'), exportRules = cite('specs', 'export.docx', { Block: { number: 2 } }), review = cite('specs', 'Payout review.pptx', { Slide: { number: 4 } });

// The same requirement in the Work folder, which the Payouts group selects a part of.
const posted = cite('work', 'apps/payments-api/src/payouts.rs', lines(87)), listed = cite('work', 'specs/Payments/Requirements.xlsx', sheetRow('Definitions', 27), 'B27');

/** The time of every reply: 40 seconds before the page's clock says now. */
const checked = () => Date.now() - 40_000;
const ALL = ['exporter', 'specs', 'importer'], keyOf = name => Object.keys(names).find(key => names[key] === name);
const named = name => ({ kind: 'named', name }), wholeGroup = named('group:Payments');
/** A `ReadStatus`. `scope` is the name of the base. Only a folder that answered is in it. */
export function status(folders, more = {}) {
  return {
    scope: folders.length === 1 ? `folder:${names[folders[0]]}` : 'group:Payments', members: folders.map(name => ({ index_id: ids[name], name: names[name], revision: revisions[name] })),
    selection: { include: folders.map(name => ({ mode: 'subtree', at: at(name, '') })) }, coverage: 'complete', index_freshness: 'current',
    folders: folders.map(name => ({ index_id: ids[name], describes: 'folder', state: 'current', checked_unix_ms: checked(), last_reconciled_unix_ms: checked() })), ...more,
  };
}
/** The revisions that one selection read. Its `scope` is a digest of the base and the locations. */
export const context = (folders, { base = wholeGroup, locations = {} } = {}) =>
  ({ scope: hash(JSON.stringify([base, locations])), publications: folders.map(name => ({ index_id: ids[name], revision: revisions[name] })) });

const found = (citation, category, hit, text, more = {}) => ({
  at: citation.at, path: citation.at.path, revision: citation.revision, content_hash: citation.content_hash, category, hit, text, citation, ...more,
});
export const matches = [
  found(writer, 'code', 'definition', 'let settlement_date = payout.submitted_at.date();', { definition: { name: 'settlement_date', start_line: 87, end_line: 89 } }),
  found(definition, 'documents', 'text', 'Settlement date: the date the bank posts the payout.'),
  found(requirement, 'documents', 'text', 'PAY-1047 · Report the settlement date in UTC.'),
  found(check, 'tests', 'text', "assert 'settlement_date' in source"),
  found(exportRules, 'documents', 'text', 'Archive copies preserve the approved settlement date.'),
  found(review, 'documents', 'text', 'Settlement date is the bank posting date.'),
  found(posted, 'code', 'text', 'PAY-1047 · Use the bank posting date.'),
  found(listed, 'documents', 'text', 'PAY-1047 · Report the settlement date in UTC.'),
];
const symbol = { kind: 'symbol', at: writer.at, location: writer.location, name: 'settlement_date' };
const file = (citation, name) => ({ kind: 'file', at: citation.at, location: citation.location, name });
const resolved = subject => ({ state: 'resolved', subject });
const relationship = (role, support, basis, subject, relation, target, citations, more = {}) => ({
  role, support, basis, subject, relation, target, condition: null, rule: { id: RULES[support], version: 1 }, citations, target_citations: [], missing: [], ...more,
});
const RULES = { assignment: 'map.assignment', documented_definition: 'map.document', source_check: 'map.test-assertion', shared_field: 'map.shared-field', candidate: 'map.binding' };
/** A resolved target is cited at its own end. A target that is not resolved cites nothing and says what is missing. */
export const relationships = [
  relationship('edit_site', 'assignment', 'observed', symbol, 'produces', resolved(file(definition, 'Payouts!D18')), [writer], { target_citations: [definition] }),
  relationship('requirement', 'documented_definition', 'documented', file(definition, 'Payouts!D18'), 'documents', resolved(symbol), [definition], { target_citations: [writer] }),
  relationship('test', 'source_check', 'observed', file(check, 'test_csv_export.py'), 'tests', resolved(symbol), [check], { target_citations: [writer] }),
  relationship('possible_consumer', 'shared_field', 'inferred', file(consumer, 'payout.rs'), 'consumes', resolved(symbol), [consumer], { target_citations: [writer], missing: [{ gap: 'no_supporting_evidence', evidence: 'end_to_end_test', check: 'consumer_check' }] }),
];
/** A use whose far end AIRK could not settle. */
export const unresolved = relationship('edit_site', 'candidate', 'inferred', symbol, 'references', { state: 'unresolved', written: 'payout.submitted_at' }, [writer], { missing: [{ gap: 'ambiguous', evidence: 'binding', check: 'read_source' }] });
const OUTSIDE = { target: { state: 'outside_selection' } };
/** The rows whose own end is selected. A far end that is not selected is not named. */
const mapped = has => relationships.filter(row => has(row.subject.at)).map(row => has(row.target.subject.at) ? row
  : { ...row, ...OUTSIDE, support: 'candidate', basis: 'inferred', rule: { id: RULES.candidate, version: 1 }, target_citations: [], missing: [{ gap: 'outside_selection', evidence: 'target_end', check: 'widen_selection' }] });
/** The claims whose subject is selected. A target and a source that are not selected are not named. */
const claimed = has => [...claims, ...workClaims].filter(claim => has(claim.subject.at)).map(claim => {
  const { statement } = claim, outside = statement.kind === 'relation' && !has(statement.target.subject.at);
  return outside ? { ...claim, statement: { ...statement, ...OUTSIDE }, citations: claim.citations.filter(source => has(source.at)), gaps: ['outside_selection'] } : claim;
});
const component = (folder, name) => ({ kind: 'component', at: at(folder, ''), name });
const property = (section, subject, name, value, citations, basis = 'observed') => ({ section, subject, statement: { kind: 'property', property: name, value }, basis, rule: { id: `profile.${section}`, version: 1 }, citations });
export const claims = [
  property('stack', component('exporter', 'Exporter'), 'language', 'Rust', [writer]), property('stack', component('exporter', 'Exporter'), 'language', 'Python', [check]),
  property('components', component('exporter', 'Exporter'), 'entry_point', 'write_payout_row', [cite('exporter', 'src/csv.rs', lines(81))]),
  { section: 'interfaces', subject: component('exporter', 'Exporter'), statement: { kind: 'relation', relation: 'produces', target: resolved({ kind: 'document_part', at: at('exporter', 'docs/csv-v1.md'), name: 'CSV v1' }) },
    basis: 'documented', rule: { id: 'profile.interfaces', version: 1 }, citations: [cite('exporter', 'docs/csv-v1.md', lines(3))] },
  { section: 'dependencies', subject: component('exporter', 'Exporter'), statement: { kind: 'relation', relation: 'produces', target: resolved(component('importer', 'Importer')) },
    basis: 'inferred', rule: { id: 'profile.dependencies', version: 1 }, citations: [writer, consumer], gaps: ['no_supporting_evidence'] },
  property('tests', component('exporter', 'Exporter'), 'test_command', 'pytest checks', [check]), property('tests', component('importer', 'Importer'), 'test_command', 'cargo test payout', [consumer]),
  property('requirements', { kind: 'document_part', at: definition.at, name: 'Payments.xlsx' }, 'requirement_id', 'PAY-1047', [definition], 'documented'),
];
/** The Work folder has two components, each in a directory of its own. */
const service = { kind: 'component', at: at('work', 'apps/payments-api'), name: 'payments-api' }, specification = { kind: 'component', at: at('work', 'specs/Payments'), name: 'payments-specs' };
export const workClaims = [
  property('stack', service, 'language', 'Rust', [posted]),
  property('requirements', specification, 'requirement_id', 'PAY-1047', [listed], 'documented'),
];
const exact = count => ({ kind: 'exact', count });
/** The check of each file that these rows cite, once. */
function checksOf(rows) {
  const cited = rows.flatMap(row => [...row.citations, ...row.target_citations ?? []]);
  return cited.filter((source, index) => cited.findIndex(other => other.content_hash === source.content_hash) === index).map(source => ({ at: source.at, check: 'matched' }));
}
/** The same for the results of a search. */
export const checksOfResults = results => checksOf(results.filter(row => row.citation).map(row => ({ citations: [row.citation] })));
export const overview = {
  schema: 'airk.profile/1', member_total: exact(3), claims,
  sections: [['stack', 2, exact(2)], ['components', 1, exact(1)], ['interfaces', 1, exact(1)], ['dependencies', 1, { kind: 'at_least', count: 1 }], ['deployment', 0, { kind: 'unknown' }],
    ['tests', 2, exact(2)], ['guidance', 0, exact(0)], ['requirements', 1, exact(1)]].map(([section, shown, total]) => ({ section, shown, total })),
  verification: checksOf(claims),
};

const code = (citation, language, start, text, total) => {
  const end = start + text.split('\n').length - 1;
  return { kind: 'code', at: citation.at, path: citation.at.path, language, lines: { start, end }, total_lines: total, truncated: false, text, verification: 'matched', citation: { ...citation, location: lines(start, end) } };
};
const pages = (citation, locations, more = {}) => ({ kind: 'document', schema: 'airk.agent.document/2', path: citation.at.path, revision: citation.revision, outcome: 'found', locations, truncated: false, indexed_detail_limited: false, ...more });
const excerpt = (text, location, more = {}) => ({ text, start_line: 1, end_line: 1, location, ...more });
/** The folder that holds each file. */
const HOMES = { 'src/csv.rs': 'exporter', 'checks/test_csv_export.py': 'exporter', 'docs/csv-v1.md': 'exporter', 'tests/payout.rs': 'importer', 'Payments.xlsx': 'specs', 'Requirements.xlsx': 'specs', 'export.docx': 'specs', 'Payout review.pptx': 'specs',
  'apps/payments-api/src/payouts.rs': 'work', 'specs/Payments/Requirements.xlsx': 'work' };
const holds = (folder, path) => path === '' || folder === path || folder.startsWith(`${path}/`);
/** What `active_path` means: a path that exactly one selected folder publishes, and the component of the nearest directory around it. */
function centered({ folder, path }, folders, has) {
  const inside = path === '.' ? '' : path, publishing = folders.filter(key => (folder == null || names[key] === folder) && Object.entries(HOMES).some(([own, home]) => home === key && holds(own, inside) && has(at(key, own))));
  if (publishing.length !== 1) return { error: publishing.length ? 'location_folder_required' : 'location_not_found' };
  const around = [...claims, ...workClaims].map(claim => claim.subject).filter(subject => subject.kind === 'component' && subject.at.index_id === ids[publishing[0]] && holds(inside, subject.at.path));
  return { subject: around.sort((a, b) => b.at.path.length - a.at.path.length)[0] ?? null };
}
/** What each file's preview answers. */
export const previews = {
  'src/csv.rs': code(writer, 'rust', 79, `/// Writes one payout row.

pub fn write_payout_row(payout: &Payout, row: &mut Row) {
    row.clear();

    // The workbook says that column two is the bank posting date.
    // This function does not read that cell.
    // Column order is id, submission date, amount.
    let settlement_date = payout.submitted_at.date();
    row.push(payout.id.to_string());
    row.push(payout.submitted_at.date().to_string());
    // Lines 88-89 are the id and the submission date.
    // The amount column follows this excerpt.`, 97),
  'apps/payments-api/src/payouts.rs': code(posted, 'rust', 85, `let mut row = Vec::new();
row.push(id.to_string());
// PAY-1047 · Use the bank posting date.
row.push(payout.posted_at.date().to_string());
row.push(amount);`, 120),
  'specs/Payments/Requirements.xlsx': pages(listed, [
    excerpt('PAY-1047', sheetRow('Definitions', 27), { cell: 'A27' }), excerpt('Report the settlement date in UTC.', sheetRow('Definitions', 27), { cell: 'B27' }),
  ]),
  'checks/test_csv_export.py': code(check, 'python', 25, `def test_column_two():
    source = read("src/csv.rs")
    assert "settlement_date" in source
    # This does not run the exporter.
    assert "submitted_at" in source`, 40),
  'tests/payout.rs': code(consumer, 'rust', 29, `#[test]
fn imports_v1() {
    assert_eq!(row[1], "2026-03-04"); // submission date
    assert_eq!(row.len(), 3);
}`, 60),
  'Payments.xlsx': pages(definition, [
    excerpt('Field', sheetRow('Payouts', 18), { cell: 'C18' }), excerpt('Settlement date: the date the bank posts the payout.', sheetRow('Payouts', 18), { cell: 'D18' }),
  ]),
  'Requirements.xlsx': pages(requirement, [
    excerpt('PAY-1046', sheetRow('Definitions', 26), { cell: 'A26' }), excerpt('Round amounts to cents.', sheetRow('Definitions', 26), { cell: 'B26' }),
    excerpt('PAY-1047', sheetRow('Definitions', 27), { cell: 'A27' }), excerpt('Report the settlement date in UTC.', sheetRow('Definitions', 27), { cell: 'B27' }),
  ]),
  'export.docx': pages(exportRules, [excerpt('Archive copies preserve the approved settlement date.', { Block: { number: 2 } }, { heading_path: ['Export rules'] })]),
  'Payout review.pptx': pages(review, [excerpt('Field definitions\nSettlement date is the bank posting date.', { Slide: { number: 4 } })], { unavailable: [{ location: { Slide: { number: 4 } }, content: ['notes'] }] }),
  // Markdown is stored and cited by lines, so the service reads the lines of it as it reads code.
  'docs/csv-v1.md': code(cite('exporter', 'docs/csv-v1.md', lines(3)), 'markdown', 1, '# CSV v1\n\nCSV v1 has three columns: id, date, amount.', 3),
};

/** The Work folder of the location study. */
const place = (path, kind, level, children) => ({ at: at('work', path === '.' ? '' : path), path, kind, level, children, coverage: 'complete' });
const top = [place('.', 'root', 0, true), place('apps', 'directory', 1, true), place('archive', 'directory', 1, false), place('specs', 'directory', 1, true)];
const branches = {
  apps: [place('apps/payments-api', 'repository', 1, true), place('apps/payments-api-old', 'repository', 1, false), place('apps/payments-ui', 'repository', 1, false)],
  'apps/payments-api': [place('apps/payments-api/fixtures/demo', 'repository', 1, false), place('apps/payments-api/src', 'directory', 1, false)],
  specs: [place('specs/Payments', 'directory', 1, true)], 'specs/Payments': [place('specs/Payments/Drafts', 'directory', 1, false)],
};
/** The directories below the root of the other folders. */
const TOP = { exporter: ['checks', 'docs', 'src'], specs: [], importer: ['tests'] };
function tree(body, state) {
  const { base, input } = body, resolved = selected(body, state);
  if (resolved.error) return resolved;
  // The branch of one location is answered by its folder alone. A tree says nothing about freshness.
  const { group } = resolved, child = input.parent?.folder, folders = child ? resolved.folders.filter(key => names[key] === child) : resolved.folders, only = folders.length === 1 ? folders[0] : null;
  const { index_freshness: _state, folders: _folders, ...read } = status(folders, { scope: group ? `group:${group.name}` : base.name });
  const rows = only !== 'work' ? folders.flatMap(name => input.parent ? [] : [{ at: at(name, ''), path: '.', kind: 'root', level: 0, children: true, coverage: 'complete' },
    ...TOP[name].map(path => ({ at: at(name, path), path, kind: 'directory', level: 1, children: false, coverage: 'complete' }))])
    : input.parent ? branches[input.parent.path] ?? [] : input.repositories_only ? Object.values(branches).flat().filter(row => row.kind === 'repository') : input.depth > 1 ? [...top, ...Object.values(branches).flat()] : top;
  const start = body.continuation ? Number(body.continuation.split('-')[1]) : 0, end = start + input.limit;
  return { status: 'location_tree', reply: { status: read, rows: rows.slice(start, end), total: exact(rows.length), ...(rows.length > end ? { continuation: `rows-${end}` } : {}) } };
}

const page = items => ({ namespace: hex('07', 32), revision: 41, items, continuation: null });
const rule = (folder, path, mode) => ({ id: 'rule_' + hex('9c', 32), at: at(folder, path), mode, reviewed_root: hex('9e', 64) });
const count = (group, mode) => group.rules.filter(entry => entry.mode === mode).length;
function catalog({ kind, index_id: index }, state) {
  const folders = state.folders, all = { projects: state.groups.map(group => ({ kind: 'project', value: { id: group.id, name: group.name, definition_revision: 39, scope_revision: 40, defaults_revision: 39, default_indexes: [],
      group: { rules: group.rules.length, repositories: count(group, 'repository'), exclusions: count(group, 'exclude') } } })),
    indexes: folders.map(name => ({ kind: 'index', value: { id: ids[name], name: names[name], tombstone: false, definition_revision: 5, source_revision: 6, policy: null, source_import: 'complete',
      backing: { binding: bindings[name], root: paths[name], data_root: 'C:\\Users\\Public\\airk', collection: 'default' } } })),
    memberships: state.groups.flatMap(group => [...new Set(group.rules.map(entry => entry.at.index_id))].map(id => ({ kind: 'membership', value: { project_id: group.id, index_id: id, revision: 40, rules: group.rules.filter(entry => entry.at.index_id === id) } }))),
    sources: folders.filter(name => ids[name] === index).map(name => ({ kind: 'source', value: { id: roots[name], index_id: index, canonical_path: paths[name], owner: true, enabled: true, aliases: [] } })) };
  return { status: 'catalog_page', page: page(all[kind]), capabilities: {} };
}
export const paymentsGroup = { id: ids.payments, name: 'Payments', rules: ['exporter', 'specs', 'importer'].map(name => rule(name, '', 'subtree')) };
/** One repository, one folder and one exclusion of the Work folder. */
export const payoutsGroup = { id: ids.payouts, name: 'Payouts', rules: [rule('work', 'apps/payments-api', 'repository'), rule('work', 'specs/Payments', 'subtree'), rule('work', 'specs/Payments/Drafts', 'exclude')] };

/** What a healthy service answers. `state` can hold other folders and groups. */
export function answer(operation, body, state) {
  switch (operation) {
    case 'catalog.page': return catalog(body.catalog_page.request, state);
    case 'catalog.preview': {
      const { expected_catalog_revision: known, operation: change } = body.catalog_preview.request;
      return { status: 'catalog_preview', preview_digest: hex('0d', 64), preview: { request_digest: hex('0c', 64), catalog_revision: known, next_revision: known + 1, operation: change,
        before: [], after: [], authority_fence_required: false, file_data_changes: false } };
    }
    case 'catalog.apply': {
      const { id, name, rules } = body.method.catalog_apply.request.operation;
      state.groups.push({ id, name, rules: rules.map(entry => ({ ...entry, id: 'rule_' + hex('9d', 32), reviewed_root: hex('9e', 64) })) });
      return { status: 'catalog_applied', receipt: { schema: 1, operation_id: hex('0f', 32), caller: hex('0b', 32), key: { namespace: hex('07', 32), epoch: 3, nonce: hex('0a', 32) },
        request_digest: hex('0c', 64), catalog_revision: 42, authority_fence_required: false } };
    }
    case 'evidence.locations': return tree(body, state);
    case 'evidence.read': return evidence(body, state);
    case 'jobs.enqueue': return { status: 'job', job: job(body.enqueue.project, 'running') };
    case 'jobs.get': return { status: 'job', job: job(projectOf(body.job.id), 'succeeded') };
    case 'jobs.cancel': return { status: 'job', job: job(projectOf(body.cancel.id), 'canceled') };
    case 'indexes.progress': return progress(body.progress.project);
    default: return undefined;
  }
}
const JOBS = Object.entries(bindings).map(([name, project]) => ({ name, project, id: hash(project) }));
const projectOf = id => JOBS.find(entry => entry.id === id)?.project;
/** A `JobRecord`. A job that succeeded names the revision that it published. */
export const job = (project, state, more = {}) => ({ id: hash(project), project, kind: 'index', state, fencing_generation: 3, attempts: 1,
  outcome: state === 'succeeded' ? { state, revision: revisions[JOBS.find(entry => entry.project === project).name] } : state === 'canceled' ? { state } : null, ...more });
let sequence = 0;
/** What the worker of a folder reports about the job that it runs now. */
export const progress = (project, work = {}, more = {}) => ({ status: 'progress', schema: 'airk.service.progress/2', project, observation: {
  worker: { service: hex('51', 32), worker: hex('52', 32), project, fencing_generation: 3 }, current_fencing_generation: 3, observed_unix_ms: checked(), job: job(project, 'running'),
  progress: { job: hash(project), grant: hex('53', 32), sequence: ++sequence, phase: 'extracting', paused: false, stalled: false, elapsed_ms: 4_000, phase_elapsed_ms: 1_000, phase_totals_ms: { extracting: 1_000 },
    last_advance_age_ms: 20, unpaused_idle_ms: 0, captured_files: 20, extracted_files: 12, prepared_changes: 0, committed_changes: 0, publications: 0, verified_objects: 0, indexed_files: null, total_files: 48,
    completed_semantic_units: null, publication: null, ...work }, ...more } });

/** The folders and the places that a request selects, or the refusal that the service gives for it. */
function selected({ base, locations = {} }, state = { groups: [paymentsGroup] }) {
  const [, kind, name] = /^(folder|group):(.*)$/.exec(base.name) ?? [], group = kind === 'group' ? state.groups.find(item => item.name === name) : undefined, folder = kind === 'folder' ? keyOf(name) : undefined;
  if (!group && !folder) return refusal('scope_name_unknown');
  const own = group ? group.rules.map(({ at: place, mode }) => ({ place, mode })) : [{ place: at(folder, ''), mode: 'subtree' }];
  const members = [...new Set(own.map(({ place }) => place.index_id))].map(id => Object.keys(ids).find(key => ids[key] === id));
  let unplaced = false;
  const resolve = ({ folder: wanted, path }) => {
    const key = wanted === undefined ? members.length === 1 ? members[0] : null : members.find(item => names[item] === wanted) ?? null;
    if (key === null) unplaced = true;
    return key && at(key, path === '.' ? '' : path);
  };
  const include = locations.include?.map(arm => ({ mode: arm.mode, at: resolve(arm.at) })), exclude = (locations.exclude ?? []).map(resolve);
  if (unplaced) return refusal('location_folder_required', { details: { kind: 'candidates', names: members.map(item => `folder:${names[item]}`) } });
  const inside = (place, other) => place.index_id === other.index_id && place.source_root_id === other.source_root_id && (other.path === '' || place.path === other.path || place.path.startsWith(`${other.path}/`));
  const all = include ?? own.filter(rule => rule.mode !== 'exclude').map(({ place, mode }) => ({ mode, at: place })), left = [...own.filter(rule => rule.mode === 'exclude').map(rule => rule.place), ...exclude];
  // An arm that is left out as a whole is not part of the selection, and neither is an exclusion that takes nothing from the rest.
  const arms = all.filter(arm => !left.some(place => inside(arm.at, place))), without = left.filter(place => arms.some(arm => inside(place, arm.at)));
  if (arms.length === 0) return refusal('selection_empty');
  const holds = (place, file) => place.index_id === file.index_id && place.source_root_id === file.source_root_id && (place.path === '' || file.path === place.path || file.path.startsWith(`${place.path}/`));
  return { group, folders: members.filter(key => arms.some(arm => arm.at.index_id === ids[key])), selection: { include: arms, ...(without.length ? { exclude: without } : {}) },
    has: file => arms.some(arm => holds(arm.at, file)) && !without.some(place => holds(place, file)) };
}
const LANGUAGES = { '.rs': 'rust', '.py': 'python', '.md': 'markdown' }, endOf = path => path.slice(path.lastIndexOf('.'));
const passes = (path, category, { categories, exclude_categories: noCategories, languages, extensions, exclude_extensions: noExtensions } = {}) =>
  (!categories?.length || categories.includes(category)) && !noCategories?.includes(category) && (!languages?.length || languages.includes(LANGUAGES[endOf(path)]))
  && (!extensions?.length || extensions.includes(endOf(path))) && !noExtensions?.includes(endOf(path));
/** The part of a file that a request names, or undefined when this file has no such part. */
function selectedPart(output, { lines: wanted, slide, block, table, row, sheet, range }) {
  if (output.kind === 'code') {
    if (!wanted) return output;
    const { start, end } = output.lines, all = output.text.split('\n');
    // A request may go past the last line of the file. The reply then ends with the file.
    const last = Math.min(wanted.end, output.total_lines);
    if (wanted.start < start || wanted.start > last || last > end) return undefined;
    return { ...output, lines: { start: wanted.start, end: last }, text: all.slice(wanted.start - start, last - start + 1).join('\n'), citation: { ...output.citation, location: lines(wanted.start, last) } };
  }
  const corners = range?.split(':').map(corner => [corner.replace(/\d+/, ''), Number(corner.replace(/\D+/, ''))]);
  const chosen = output.locations.filter(({ location, cell }) => (slide == null || location.Slide?.number === slide) && (block == null || location.Block?.number === block)
    && (table == null || location.TableRow?.table === table && location.TableRow.row === row) && (sheet == null || location.WorksheetRow?.sheet === sheet)
    && (table != null || row == null || location.WorksheetRow?.row === row)
    && (!corners || cell[0] >= corners[0][0] && cell[0] <= corners.at(-1)[0] && location.WorksheetRow.row >= corners[0][1] && location.WorksheetRow.row <= corners.at(-1)[1]));
  return chosen.length ? { ...output, locations: chosen } : undefined;
}
/** Any word of the question for "terms", the whole of it otherwise. A question that names nothing here finds nothing. */
function matching(row, { query, match }) {
  const text = [row.path, row.text, row.definition?.name].join(' ').toLowerCase(), wanted = query.toLowerCase();
  return match === 'terms' ? wanted.split(/[^\p{L}\p{N}-]+/u).filter(word => word.length > 2).some(word => text.includes(word)) : text.includes(wanted);
}
/** What this change map knows by name: the symbol, its file with or without a line, and the cell. */
const TARGETS = /settlement[_ ]date|\bcsv\.rs(?::8[789])?$|Payouts!D18/;
const FOCUS = { callers: [], callees: [], tests: ['test'], contracts: ['requirement', 'compatibility'], consumers: ['possible_consumer'], trace: ['edit_site', 'requirement'] };
const CATEGORY = ['code', 'tests', 'configuration', 'documents', 'misc'], ROLES = ['edit_site', 'requirement', 'test', 'possible_consumer', 'compatibility'];
const ORDERS = { best: null, code_first: row => row.category === 'code' ? 0 : 1, documents_first: row => row.category === 'documents' ? 0 : 1, category: row => CATEGORY.indexOf(row.category), path: row => row.at.path };
function ordered(rows, order) {
  const rank = ORDERS[order];
  return rank ? [...rows].sort((a, b) => rank(a) < rank(b) ? -1 : rank(a) > rank(b) ? 1 : 0) : rows;
}
const roleCategory = role => ({ edit_site: 'code', possible_consumer: 'code', test: 'tests' })[role] ?? 'documents';
const orderedRoles = (rows, order) => ordered(rows.map(row => ({ row, at: row.subject.at, category: roleCategory(row.role) })), order).map(({ row }) => row);
/** An overview of these claims, of which one page is shown. */
const profile = (rows, shown, members, focus = null) => ({ ...overview, member_total: exact(members), claims: shown, verification: checksOf(shown),
  sections: overview.sections.filter(entry => focus === null || entry.section === focus).map(entry => {
    const of = list => list.filter(claim => claim.section === entry.section).length;
    return { ...entry, shown: of(shown), total: 'count' in entry.total ? { ...entry.total, count: of(rows) } : entry.total };
  }) });

/**
 * One evidence read as the service answers or refuses it. A context binds its scope and the folders that it names.
 * A search, an overview and a map use every folder of the selection. A file read uses the folder that holds the file
 * and ignores the others.
 */
export function evidence(body, state) {
  const { base, locations = {}, operation: { op, input }, continuation, context: sent } = body, resolved = selected(body, state);
  if (resolved.error) return resolved;
  const { folders, group, selection, has } = resolved, scope = group ? `group:${group.name}` : base.name;
  const home = op === 'read' ? folders.find(key => (input.folder == null || names[key] === input.folder) && HOMES[input.path.replace(/^@[^/]+\//, '')] === key) : null;
  if (op === 'read' && (!home || !has(at(home, input.path)))) return refusal('location_not_found');
  const excerpts = home && selectedPart(previews[input.path.replace(/^@[^/]+\//, '')], input);
  if (excerpts === undefined) return refusal('location_not_found');
  const own = home ? [home] : folders, present = context(own, { base, locations });
  const question = hash(JSON.stringify([base, locations, body.operation])).slice(0, 12), start = continuation ? Number(continuation.split('-')[1]) : 0;
  if (continuation && !continuation.endsWith(question)) return refusal('continuation_mismatch');
  const now = new Map(present.publications.map(item => [item.index_id, item.revision])), moved = item => now.has(item.index_id) ? now.get(item.index_id) !== item.revision : op !== 'read';
  if (sent && sent.scope !== present.scope) return refusal('read_context_changed', { details: { kind: 'changed', what: 'scope' }, context: present });
  if (sent?.publications.some(moved)) return refusal('read_context_changed', { details: { kind: 'changed', what: 'publication' }, context: present });
  const inHome = place => place.index_id === ids[home], excluded = selection.exclude?.filter(inHome) ?? [];
  const within = home ? { include: selection.include.filter(arm => inHome(arm.at)), ...(excluded.length ? { exclude: excluded } : {}) } : selection;
  const reply = (output, next) => ({ status: 'evidence_read', reply: { status: status(own, { scope, selection: within }), result: { op, output }, context: present, ...(next ? { continuation: `page-${next}-${question}` } : {}) } });
  if (op === 'read') return reply(excerpts);
  const end = start + input.limit, after = rows => rows.length > end ? end : null;
  if (op === 'overview') {
    const { focus = null, component: part = null, active_path: active = null } = input;
    const { error, subject = null } = active === null ? {} : centered(active, folders, has), same = place => place.index_id === subject.at.index_id && place.path === subject.at.path;
    if (error) return refusal(error);
    const rows = claimed(has).filter(claim => (focus === null || claim.section === focus) && (part === null || claim.subject.name === part) && (active === null || subject !== null && same(claim.subject.at)));
    return reply({ ...profile(rows, rows.slice(start, end), folders.length, focus), ...(subject ? { subject } : {}) }, after(rows));
  }
  if (op === 'map') {
    const asked = input.subject.target ?? input.subject.change, known = TARGETS.test(asked) || asked.includes('PAY-1047');
    if (!known) return reply(map({ targets: [], relationships: [], total: { kind: 'unknown' }, missing: [{ gap: 'no_supporting_evidence', evidence: 'definition', check: 'qualify_target' }], rules: [], verification: [] }));
    const rows = mapped(has).filter(row => input.focus == null || FOCUS[input.focus].includes(row.role)), kept = rows.filter(row => passes(row.subject.at.path, roleCategory(row.role), input.filters));
    const hidden = rows.filter(row => !kept.includes(row)), shown = orderedRoles(kept, input.order).slice(start, end);
    return reply(map({ relationships: shown, total: exact(kept.length), filtered: { hidden: hidden.length, roles: ROLES.filter(role => hidden.some(row => row.role === role)) },
      verification: checksOf(shown) }), after(kept));
  }
  const rows = matches.filter(row => has(row.at) && (input.kind == null || row.hit === input.kind) && matching(row, input));
  const kept = rows.filter(row => passes(row.at.path, row.category, input.filters)), hidden = CATEGORY.filter(name => rows.some(row => row.category === name && !kept.includes(row)));
  const results = ordered(kept, input.order).slice(start, end);
  return reply({ results, verification: checksOfResults(results), total: exact(kept.length), filtered: { hid_every_match: rows.length > 0 && kept.length === 0, ...(hidden.length ? { hidden } : {}) } }, after(kept));
}
/** The reply to a request that the service answers. */
export const read = (body, state) => evidence(body, state).reply;
export const map = (more = {}) => ({
  schema: 'airk.agent.related/2', targets: [symbol], relationships, total: exact(4), missing: [{ gap: 'no_supporting_evidence', evidence: 'end_to_end_test', check: 'end_to_end_test' }],
  filtered: { hidden: 0, roles: [] }, rules: ['assignment', 'binding', 'document', 'order', 'shared-field', 'target', 'test-assertion'].map(name => ({ id: `map.${name}`, version: 1 })), verification: checksOf(relationships), ...more,
});
/** The native refusal of one evidence read, as routes.md section 4 gives it. */
export const refusal = (code, { retryable = false, details, retryAfterMs, context: present } = {}) => ({ httpStatus: 409, error: { code, class: 'refused', retryable,
  native: { status: 'evidence_read_failed', error: { code, message: code, retryable, ...(retryAfterMs === undefined ? {} : { retry_after_ms: retryAfterMs }), ...(details ? { details } : {}), ...(present ? { context: present } : {}) } } } });

// Ways to answer otherwise, for the `exchange` of a fixture.
/** A reply that does not come. */
export const never = () => new Promise(() => {});
/** Answers one evidence read in another way. The rest stay as they are. */
export const answers = (op, own) => (operation, body, call) => operation === 'evidence.read' && body.operation.op === op ? own(body, call) : undefined;
/** The usual reply with other facts in its status, or the usual refusal. */
export const changed = (body, more) => {
  const usual = evidence(body);
  return usual.error ? usual : { ...usual, reply: { ...usual.reply, status: { ...usual.reply.status, ...more } } };
};
/** The usual reply with another output. */
export const output = (body, more, rest = {}) => { const { reply } = evidence(body); return { status: 'evidence_read', reply: { ...reply, result: { ...reply.result, output: { ...reply.result.output, ...more } }, ...rest } }; };
export const everyRead = more => (operation, body) => operation === 'evidence.read' && body.operation.op !== 'read' ? changed(body, more) : undefined;
/** Exporter has this state and the other folders are current. */
export const freshness = (state, more = {}) => ({ index_freshness: state, folders: status(ALL).folders.map((folder, index) => index === 0 ? { ...folder, state, ...more } : folder) });
/**
 * A reply without one folder. That folder has no member, no place in the selection, no row and no freshness, and the
 * freshness of the whole is unknown. `gap` is what the service says about it.
 */
export function without(key, body, gap = {}, others = []) {
  const usual = evidence(body);
  if (usual.error || body.operation.op === 'read') return usual;
  const { reply } = usual, own = item => (item.at ?? item).index_id !== ids[key], { result } = reply, { limit, focus = null } = result.op === 'overview' ? body.operation.input : { limit: body.operation.input.limit };
  // The rows are made again for the folders that answered, so that none names the missing one at either end.
  const rows = result.op === 'search' ? result.output.results.filter(own) : result.op === 'map' ? mapped(own).filter(row => result.output.relationships.some(was => was.subject === row.subject)) : claimed(own).filter(claim => focus === null || claim.section === focus).slice(0, limit);
  const output = result.op === 'search' ? { results: rows, verification: checksOfResults(rows) } : result.op === 'map' ? { relationships: rows, verification: checksOf(rows) } : profile(rows, rows, reply.status.members.length - 1, focus);
  return { ...usual, reply: { ...reply,
    status: { ...reply.status, members: reply.status.members.filter(own), selection: { include: reply.status.selection.include.filter(own) }, folders: reply.status.folders.filter(own), index_freshness: 'unknown',
      coverage: 'partial', coverage_gaps: [{ reason: 'member_unavailable', index_id: ids[key], ...gap }, ...others] },
    result: { ...result, output: { ...result.output, ...output, ...(result.op === 'overview' ? { member_total: { kind: 'at_least', count: reply.status.members.length - 1 } } : { total: { kind: 'at_least', count: rows.length } }) } },
    context: { ...reply.context, publications: reply.context.publications.map(item => own(item) ? item : { ...item, revision: null }) } } };
}

let bundle;
/** The page alone, in the file shape of the shipped asset set and under its headers. */
async function files() {
  const root = fileURLToPath(new URL('../', import.meta.url)), options = { absWorkingDir: root, bundle: true, write: false, logLevel: 'warning' };
  const [script, style] = await Promise.all([
    build({ ...options, entryPoints: ['test/workbenchPage.entry.tsx'], platform: 'browser', format: 'iife', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact' }),
    build({ ...options, entryPoints: ['src/workbenchPage.css'] }),
  ]);
  return { script: script.outputFiles[0].contents, style: style.outputFiles[0].contents };
}
const html = theme => `<!doctype html><html lang="en"${theme ? ` data-theme="${theme}"` : ''}><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>AIRK</title><link rel="stylesheet" href="/admin/assets/page.css"></head><body><div id="app"></div><script src="/admin/assets/page.js"></script></body></html>`;

/**
 * Runs before the page. The system can give two fixtures the same port, and so the same browser storage. The first
 * page of a fixture then starts without what an earlier one kept.
 */
export function freshStorage() {
  const name = JSON.stringify(randomUUID());
  return `if (sessionStorage.getItem('test-fixture') !== ${name}) { sessionStorage.clear(); localStorage.clear(); sessionStorage.setItem('test-fixture', ${name}); }`;
}
/**
 * Serves the page. `exchange(operation, body, call)` can answer a call itself: a result, `refusal(…)`,
 * `{cut:true}` for a reply that ends early, `{drop:true}` for no reply at all, `{unreadable: status}` for one whose body is not AIRK's, or a promise of one of them. Undefined keeps the usual answer.
 */
export async function evidenceFixture({ exchange, theme = '', folders = ['exporter', 'specs', 'importer', 'work'], groups = [paymentsGroup] } = {}) {
  const assets = await (bundle ??= files()), { kinds } = JSON.parse(await readFile(new URL('../../../fixtures/split/i3/headers.json', import.meta.url), 'utf8'));
  const state = { folders: [...folders], groups: [...groups] }, requests = [];
  const server = createServer(async (request, reply) => {
    const { pathname } = new URL(request.url, 'http://127.0.0.1');
    if (request.method === 'GET') {
      if (pathname === '/admin/assets/page.js') return reply.writeHead(200, { 'Content-Type': 'text/javascript' }).end(assets.script);
      if (pathname === '/admin/assets/page.css') return reply.writeHead(200, { 'Content-Type': 'text/css' }).end(assets.style);
      if (pathname.startsWith('/admin/')) return reply.writeHead(200, Object.fromEntries(kinds.shell)).end(html(theme));
      return reply.writeHead(404).end();
    }
    const operation = pathname.replace('/admin/api/v1/call/', ''), chunks = [];
    for await (const chunk of request) chunks.push(chunk);
    const body = JSON.parse(Buffer.concat(chunks).toString()), call = { operation, body, closed: once(reply, 'close') };
    requests.push(call);
    const own = await exchange?.(operation, body, call), result = own ?? answer(operation, body, state);
    if (reply.destroyed) return undefined;
    const send = (code, value) => reply.writeHead(code, { 'Content-Type': 'application/json' }).end(JSON.stringify({ schema: 'airk-admin/1', ...value }));
    if (result === undefined) return send(404, { ok: false, error: { code: 'admin_operation_unknown', class: 'refused', retryable: false } });
    if (result.drop) return void reply.destroy();
    if (result.unreadable) return reply.writeHead(result.unreadable, { 'Content-Type': 'text/html' }).end('<p>Sign in</p>');
    if (result.cut) { reply.writeHead(200, { 'Content-Type': 'application/json', 'Content-Length': 4096 }); reply.write('{"schema":"airk-admin/1","ok":true,'); setTimeout(() => reply.destroy(), 20); return undefined; }
    if (result.error) return send(result.httpStatus ?? 409, { ok: false, error: result.error });
    return send(200, { ok: true, operation, result, ...(operation === 'catalog.preview' ? { review: hex('0c', 32) } : {}) });
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const origin = `http://127.0.0.1:${server.address().port}`;
  return { origin, url: `${origin}/admin/workbench`, state, requests, server, reads: op => requests.filter(call => call.operation === 'evidence.read' && call.body.operation.op === op).map(call => call.body) };
}
