// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { exporterLine, exporterText, importerLine, indexes, packet, passages, project, query, settlement, workspace } from './fixtures/workbenchSearch.mjs';

const { build } = createRequire(new URL('../../admin/package.json', import.meta.url))('esbuild');
const directory = fileURLToPath(new URL('../src/workbench/', import.meta.url));
const output = await build({ stdin: {contents:"export * from './search'; export {counted,searchCounts} from '../searchCounts'; export {projectTree} from './projectTree'; export {selectionCoverage,roleReviewComponents} from './roleReview';",resolveDir:directory},
  bundle: true, platform: 'node', format: 'esm', write: false });
const owner = await import('data:text/javascript;base64,' + Buffer.from(output.outputFiles[0].contents).toString('base64'));
const roots = indexes.map(index => ({ ...index,
  roots: new Map([[index.rootId, { path: index.root, primary: true, aliases: [] }]]),
  projects: new Map([[project, [{ root: index.rootId, kind: 'subtree', path: '' }]]]),
}));

test('search and Help counts agree with each individual noun', () => {
  assert.equal(owner.searchCounts(0,0),'0 results from the index, across 0 roots');
  assert.equal(owner.searchCounts(1,1),'1 result from the index, across 1 root');
  assert.equal(owner.searchCounts(3,1),'3 results from the index, across 1 root');
  assert.equal(owner.searchCounts(3,2),'3 results from the index, across 2 roots');
  assert.equal(owner.counted(1,'matching guide'),'1 matching guide');
  assert.equal(owner.counted(2,'matching topic'),'2 matching topics');
});

test('the developer guide, code leads and workbook cell follow the Workbench role fixture', () => {
  const steps = readFileSync(new URL('../../../fixtures/workbench-v2/developer/steps.md', import.meta.url), 'utf8');
  assert.match(steps, /settlement date[\s\S]+Payouts.*D18/);
  assert.deepEqual(owner.ROLE_GUIDES.map(role => role.role), ['Architect', 'Developer', 'QA', 'Writer']);
  assert.equal(owner.ROLE_GUIDES[1].query, query);
  const code = owner.projectCode(packet('find_code'), roots.slice(0, 2));
  assert.equal(code.partial, false);
  assert.deepEqual(code.citations.map(cite => [cite.indexName, cite.relative, cite.range.start]), [
    ['Exporter', 'src/csv.rs', exporterLine], ['Exporter', 'src/csv.rs', 88],
    ['Exporter', 'checks/test_csv_export.py', 1], ['Importer', 'tests/payout.rs', importerLine],
  ]);
  const documentPacket = packet('document_facts', indexes);
  const document = owner.projectDocuments(documentPacket, roots);
  assert.equal(document.partial, false);
  documentPacket.cursor = 'opaque-native-cursor';
  documentPacket.members[2].result.structuredContent.cursor = 'opaque-member-cursor';
  const bounded = owner.projectDocuments(documentPacket, roots);
  assert.equal(bounded.partial, true);
  assert.deepEqual(bounded.coverage[2].reasons, ['more document results']);
  assert.equal(bounded.coverage[2].state, 'complete', 'continuation is distinct from partial folder coverage');
  assert.match(bounded.coverage[2].summary, /· Searched · More document results available ·/);
  const [cell] = document.citations;
  assert.equal(cell.title, 'Payouts');
  assert.equal(cell.label, 'Payouts!D18');
  assert.equal(cell.relative, 'Payments.xlsx');
  assert.equal(cell.revision, indexes[2].publication.token);
  const currentWire = packet('document_facts',indexes);
  for (const member of currentWire.members) {
    member.result.structuredContent.items=member.result.structuredContent.facts;
    delete member.result.structuredContent.facts;
  }
  currentWire.ranking[0].result_pointer=currentWire.ranking[0].result_pointer.replace('/facts/','/items/');
  assert.deepEqual(owner.projectDocuments(currentWire,roots).citations,document.citations);
  const read = packet('read_file', [indexes[2]], { path: cell.path, start_line: 2, end_line: 2 });
  assert.deepEqual(owner.citedText(read, cell), { text: settlement, truncated: false });
  read.publication_vector.members[0].publication = indexes[1].publication;
  assert.equal(owner.citedText(read, cell), undefined, 'a different indexed revision cannot fill the viewer');
});

test('coverage distinguishes a failed observation from a confirmed absence on all search views', () => {
  for (const [state, expected] of [['unobserved','could not verify'], ['unpublished','unpublished']]) {
    for (const [tool, projectRead] of [['find_code',owner.projectCode], ['document_facts',owner.projectDocuments], ['search',owner.projectPassages]]) {
      const raw = packet(tool);
      const vectorMember = raw.publication_vector.members[0];
      vectorMember.state = state;
      if (state === 'unpublished') delete vectorMember.publication;
      raw.members[0].outcome = 'failed';
      raw.members[0].is_error = true;
      const projected = projectRead(raw, roots.slice(0,2), query);
      assert.equal(projected.coverage[0].state, 'unavailable');
      assert.ok(projected.coverage[0].reasons.includes(expected));
      assert.ok(!projected.citations.some(row => row.indexId === vectorMember.index_id));
    }
  }
});

test('code, document and passage coverage preserve the native worker startup refusal', () => {
  const error = { code: 'worker_start_exhausted',
    message: 'Review the project worker startup log, then use Restart project to retry.',
    retryable: false, query_submitted: false };
  const expected = 'worker_start_exhausted — Review the project worker startup log, then use Restart project to retry.';
  for (const [tool, projectRead] of [['find_code', owner.projectCode],
    ['document_facts', owner.projectDocuments], ['search', owner.projectPassages]]) {
    const raw = packet(tool, [indexes[0]]);
    raw.members[0] = { ...raw.members[0], outcome: 'failed', is_error: true, result: { structuredContent: { error }, isError: true } };
    raw.ranking = [];
    if (raw.agent_evidence) {
      Object.assign(raw.agent_evidence.members[0], { coverage: 'unavailable', reasons: [error.code], locations: [] });
    }
    const { coverage, citations, partial } = projectRead(raw, roots.slice(0, 1), query);
    assert.deepEqual(citations, []);
    assert.equal(partial, true);
    assert.equal(coverage[0].state, 'unavailable');
    assert.deepEqual(coverage[0].reasons.map(owner.searchCoverageReason), [expected]);
  }
});

/** The reader's time zone decides the hour. Noon UTC is the same day nearly everywhere. */
const untimed = text => text.replace(/(Dec \d+, 2026), \d+:\d\d\s[AP]M/g, '$1');

test('a folder summary dates each freshness claim and says why it is not stronger', () => {
  const day = date => Date.UTC(2026, 11, date, 12);
  const line = freshness => untimed(owner.searchMemberSummary('Exporter', {}, { freshness }, undefined, { state: 'complete' })).split(' · ')[2];
  for (const [freshness, expected] of [
    [{ state: 'current', checked_unix_ms: day(14) }, 'Up to date (checked Dec 14, 2026)'],
    [{ state: 'refreshing', checked_unix_ms: day(14) }, 'May be out of date (checked Dec 14, 2026): saved changes are being indexed'],
    [{ state: 'changes_detected', checked_unix_ms: day(14) }, 'May be out of date (checked Dec 14, 2026): saved changes are waiting to be indexed'],
    [{ state: 'unknown', reason: 'watch_gap', checked_unix_ms: day(14), last_reconciled_unix_ms: day(13) },
      'Couldn’t confirm whether the index is up to date (checked Dec 14, 2026): AIRK may have missed changes since its last full check; last full check Dec 13, 2026'],
    [{ state: 'unknown', reason: 'evidence_unavailable', checked_unix_ms: day(14) },
      'Couldn’t confirm whether the index is up to date (checked Dec 14, 2026): the service has no check that it can report'],
    // A claim without its date, and a word that this version does not know, confirm nothing.
    [{ state: 'current' }, 'Couldn’t confirm whether the index is up to date'],
    [{ state: 'unknown', reason: 'private words' }, 'Couldn’t confirm whether the index is up to date'],
    [undefined, 'Couldn’t confirm whether the index is up to date'],
  ]) assert.equal(line(freshness), expected);
});

test('folder summaries distinguish bounded retrieval, pagination and unavailable text verification', () => {
  const raw = packet('search', [indexes[0]]);
  const payload = raw.members[0].result.structuredContent;
  Object.assign(payload, { publication: { member: 0 }, total: 24, cursor: 'native-cursor', truncated: true,
    freshness: { state: 'current', checked_unix_ms: Date.UTC(2026, 11, 14, 12) }, source_verification: { status: 'verified' } });
  const [paginated] = owner.projectPassages(raw, roots.slice(0, 1), query).coverage;
  assert.equal(paginated.state, 'complete');
  assert.equal(untimed(paginated.summary), 'Exporter · Indexed version 1 · Up to date (checked Dec 14, 2026) · Searched · Showing ' +
    raw.ranking.length + ' of 24 passages · More passages available · Text verification unavailable');
  payload.stop = { reason: 'deadline' };
  payload.warnings = [{ message: 'Some matches were excluded when the service ran out of time.' }];
  const [bounded] = owner.projectPassages(raw, roots.slice(0, 1), query).coverage;
  assert.equal(bounded.state, 'partial');
  assert.match(bounded.summary, /Partly searched \(time limit reached\).*1 warning · Some matches were excluded/);
  assert.ok(!bounded.summary.includes('Some results omitted'));
  const combined = packet('search', indexes.slice(0, 2));
  combined.cursor = 'global-cursor';
  combined.members[1].outcome = 'unqueried';
  combined.ranking = combined.ranking.filter(row => row.index_id !== indexes[1].id);
  const projection = owner.projectPassages(combined, roots.slice(0, 2), query);
  assert.equal(projection.partial, true);
  assert.match(projection.coverage[1].summary, /· Not searched ·/);
  assert.ok(projection.coverage.every(row => !row.summary.includes('More passages available')));
});

test('rail badges follow the current publication and preserve independent write access', () => {
  const mode = {folder:'',enforced:false,readOnly:false};
  const node = {id:'payments',kind:'index',label:'Payments spec',path:'/spec'};
  const badge = (search, access=mode) => owner.projectTree([{...node,search}],access,{})[0];
  assert.equal(badge(undefined).state,'in scope');
  assert.equal(badge({state:'complete',reasons:[]}).state,'indexed');
  assert.equal(badge({state:'partial',reasons:['byte_limit']}).state,'indexed');
  assert.equal(badge({state:'unqueried',reasons:[]}).state,'not searched');
  assert.equal(badge({state:'unavailable',reasons:['read_failed']}).state,'unavailable');
  assert.equal(badge({state:'partial',reasons:['could not verify']}).state,'unavailable');
  const unpublished = badge({state:'unavailable',reasons:['unpublished','read_failed']}, {...mode,folder:'/spec',enforced:true});
  assert.equal(unpublished.state,'not published');
  assert.match(unpublished.detail,/writable/);
  // The browser names only what is out of the ordinary.
  const browserBadge = (search, access=mode) => owner.projectTree([{...node,search}],access,{},{directFiles:true})[0];
  const working = {...mode,folder:'/spec'};
  for (const [search, access] of [[undefined,mode],[{state:'complete',reasons:[]},mode],[undefined,working],[{state:'complete',reasons:[]},working]]) {
    assert.equal(browserBadge(search,access).state, undefined);
    assert.doesNotMatch(browserBadge(search,access).title, /intended|in scope/);
  }
  assert.equal(browserBadge({state:'unqueried',reasons:[]},working).state,'not searched');
  assert.doesNotMatch(browserBadge({state:'unqueried',reasons:[]},working).detail, /intended/);
  assert.equal(browserBadge({state:'unavailable',reasons:['unpublished']}).state,'not published');
  assert.equal(browserBadge(undefined,{...mode,readOnly:true}).state,'read-only');
  assert.equal(owner.publicationNotice({index_id:'other',state:'unpublished'},'payments'),'could not verify');
});

const passagesOf = index => passages('search.call', { selection: { index_ids: [index.id] },
  method: { tools_call: { tool: 'airk_search', arguments: { index_ids: [index.id] } } } }, true).result.structuredContent;
/** The first index of a passage search as AIRK answers: `truncated` is set for a shortened excerpt and for a long ranked list. */
const searched = (changes = {}, { hits = 1, limit = 16 } = {}) => {
  const raw = passagesOf(indexes[0]), [member] = raw.members, result = member.result.structuredContent;
  delete result.read;
  result.hits = Array.from({ length: hits }, () => result.hits[0]);
  Object.assign(result, { truncated: true, execution: { version: 2, requested_mode: 'default', served_mode: 'lexical' },
    discovery_readiness: { state: 'ready' } }, changes);
  member.allocation = { index_id: member.index_id, limit, max_bytes: 4096 };
  raw.truncated = true;
  return raw;
};
const said = raw => {
  const { coverage } = owner.projectPassages(raw, roots.slice(0, 1), query), { rest, cut } = owner.pageLimits(raw);
  return [owner.partialCoverageLine(coverage, new Set()), rest === 'cut' ? owner.cutLine(cut) : ''];
};

test('a finished passage search shows no limit, and each real limit gives its reason', () => {
  assert.deepEqual(said(searched()), ['', ''], 'a shortened excerpt and a long ranking leave nothing out');
  assert.equal(owner.projectPassages(searched(), roots.slice(0, 1), query).partial, false);
  assert.deepEqual(said(searched({}, { hits: 16 })), ['', 'Results were cut short: result limit reached; narrow the search.']);
  const long = searched();
  long.members[0].allocation.max_bytes = exporterText.length;
  assert.deepEqual(said(long), ['', 'Results were cut short: response size limit reached; narrow the search.']);
  assert.deepEqual(said(searched({ discovery_readiness: { state: 'partial' } })),
    ['Partial coverage · Exporter was partly searched: some of its files are not indexed yet.', '']);
});

test('an index whose last results were on an earlier page is not reported on the next one', () => {
  const raw = packet('document_facts', [indexes[0], indexes[2]]);
  raw.ranking = [];
  raw.members[1].result.structuredContent.facts = [];
  Object.assign(raw.members[0], { outcome: 'exhausted', cutoff: 'continuation_exhausted' });
  const { coverage, partial } = owner.projectDocuments(raw, [roots[0], roots[2]]);
  assert.deepEqual([coverage.map(row => [row.state, row.reasons]), partial, owner.pageLimits(raw)], [[['complete', []], ['complete', []]], false, {}]);
});

test('a list that AIRK cannot continue says why, and a folder that failed does not cut the list of another', () => {
  const raw = packet('document_facts', [indexes[0], indexes[2]]);
  raw.ranking = [];
  raw.continuation_unavailable = 'member_failure_or_budget_cutoff';
  assert.deepEqual(owner.pageLimits(raw), {});
  raw.members[1].result.structuredContent.cursor = 'native-cursor';
  assert.equal(owner.cutLine(owner.pageLimits(raw).cut), 'Results were cut short: an index did not answer, so the list cannot go on; narrow the search.');
});

test('the result limit of a Code search is a limit of the list, and not of what was searched', () => {
  const raw = packet('find_code', [indexes[0]]);
  Object.assign(raw.agent_evidence.members[0], { coverage: 'partial', reasons: ['count_limit'] });
  raw.truncated = true;
  const { coverage } = owner.projectCode(raw, roots.slice(0, 1));
  assert.deepEqual([coverage[0].state, coverage[0].reasons, owner.pageLimits(raw)], ['complete', [], { rest: 'cut', cut: ['count_limit'] }]);
  raw.agent_evidence.members[0].reasons = ['count_limit', 'deadline'];
  assert.equal(owner.partialCoverageLine(owner.projectCode(raw, roots.slice(0, 1)).coverage, new Set()), 'Partial coverage · Exporter was partly searched: time limit reached.');
});

test('a long source outline is partial only when it ends before the passage that it names', async () => {
  const [hit] = owner.projectPassages(passagesOf(indexes[0]), roots.slice(0, 1), query).citations;
  const notes = async start => {
    let found = [];
    await owner.enrichPassageOutlines([hit], async () => ({ citations: [{ ...hit, range: { start, end: start } }], partial: true }), () => true,
      progress => { found = progress.outlineNotes; });
    return found;
  };
  assert.deepEqual(await notes(hit.range.end + 20), []);
  assert.deepEqual(await notes(hit.range.start - 20), ['Partial source outline · ' + hit.relative]);
});

test('document coverage rejects missing, extra and repeated scope members', () => {
  const missing = packet('document_facts', indexes);
  missing.members.pop();
  const extra = packet('document_facts', indexes);
  extra.members.push(structuredClone(extra.members[0]));
  const duplicate = packet('document_facts', indexes);
  duplicate.members[1] = structuredClone(duplicate.members[0]);

  for (const malformed of [missing, extra, duplicate]) {
    assert.throws(() => owner.projectDocuments(malformed, roots), /AIRK answered for other folders than the ones you searched/);
  }
});

test('code citations keep collisions distinct and reject foreign roots, traversals and crossed pointers', () => {
  const raw = packet('find_code');
  raw.members[1].result.structuredContent.results[0].path = 'src/csv.rs';
  raw.agent_evidence.members[1].locations[0].origin.source_relative_path = 'src/csv.rs';
  const valid = owner.projectCode(raw, roots.slice(0, 2)).citations.filter(cite => cite.relative === 'src/csv.rs');
  assert.equal(new Set(valid.map(cite => cite.key)).size, 3);
  const mutations = [
    copy => { copy.agent_evidence.members[0].locations[0].origin.source_root_id = indexes[1].rootId; },
    copy => { copy.agent_evidence.members[0].locations[0].origin.publication_ref.member = 1; },
    copy => { copy.agent_evidence.members[0].locations[0].result_pointer = '/members/1/result/structuredContent/results/0'; },
    copy => { copy.members[0].result.structuredContent.results[0].path = '../csv.rs'; },
    copy => { copy.agent_evidence.members[0].locations[0].origin.project_ids = ['prj_' + 'cc'.repeat(16)]; },
  ];
  for (const mutate of mutations) {
    const copy = structuredClone(raw);
    mutate(copy);
    const projected = owner.projectCode(copy, roots.slice(0, 2));
    assert.equal(projected.partial, true);
    assert.ok(projected.coverage[0].reasons.includes('unverified citation'));
    assert.equal(projected.citations.some(cite => cite.title === 'write_payout_row'), false);
    assert.ok(projected.citations.some(cite => cite.indexName === 'Importer'));
  }
});

test('write badges follow the canonical root and the effective turn mode', () => {
  const mode = { folder:'\\\\?\\C:\\Project\\Src',enforced:true,readOnly:false };
  assert.equal(owner.rootWriteAccess('c:/project/src/child',mode),'writable');
  assert.equal(owner.rootWriteAccess('C:\\PROJECT',mode),'partly writable');
  assert.equal(owner.rootWriteAccess('C:\\Project\\SrcOther',mode),'read-only');
  assert.equal(owner.rootWriteAccess('C:\\Project\\SrcOther',{...mode,enforced:false}),'in scope');
  assert.equal(owner.rootWriteAccess('C:\\Project\\Src',{...mode,readOnly:true}),'read-only');
  assert.equal(owner.rootWriteAccess('/module',{...mode,folder:''}),'in scope');
});
test('a passage title belongs to its actual file, revision and matching line', () => {
  const hit = {indexId:'i',rootId:'r',relative:'src/csv.rs',revision:'a',hash:'h',range:{start:70,end:100},excerptLine:86,title:'csv.rs'};
  const fact = {...hit,range:{start:81,end:97},title:'write_payout_row',outlineName:'write_payout_row'};
  assert.equal(owner.passageTitle(hit,[fact]),'write_payout_row');
  for (const mismatch of [{revision:'b'},{hash:'b'},{rootId:'other'},{indexId:'other'},{relative:'other.rs'},{range:{start:31,end:69}}]) {
    assert.equal(owner.passageTitle(hit,[{...fact,...mismatch}]),'csv.rs');
  }
});
test('document passage names use headings and native locators before file names', () => {
  const hit = {indexId:'i',rootId:'r',relative:'policies/export.docx',revision:'r1',hash:'h',
    range:{start:14,end:14},label:'Block 14',title:'This sentence belongs only in the excerpt.'};
  const docPacket = JSON.parse(JSON.stringify(packet('document_facts',indexes)).replaceAll('Payments.xlsx','Export contract.docx'));
  const fact = docPacket.members[2].result.structuredContent.facts[0];
  fact.name = hit.title;
  fact.kind = 'section';
  fact.syntax_kind = 'docx-paragraphs-and-tables';
  fact.citation.location = {Block:{number:14}};
  delete fact.document;
  const [paragraph] = owner.projectDocuments(docPacket,roots).citations;
  assert.equal(paragraph.outlineName,undefined);
  assert.equal(owner.passageTitle({...paragraph,title:hit.title},[paragraph]),'Block 14');
  const requirement = {...hit,kind:'requirement'};
  const heading = {...hit,kind:'heading',range:{start:8,end:8},outlineName:'Export contract §4'};
  assert.equal(owner.passageTitle(hit,[requirement,heading]),'Export contract §4');
  assert.equal(owner.passageTitle(hit,[requirement]),'Block 14');
  assert.equal(owner.passageTitle({...hit,label:'Lines 14–14'},[requirement]),'export.docx');
  assert.equal(owner.passageTitle({...hit,outlineName:'Payments'},[]),'Payments');
});

test('the packet shows the indexed version and retains exact attachment and digest in closed Details', () => {
  const revision = 'airk-r1:'+'ab'.repeat(16)+':2:22c7'+'cd'.repeat(30);
  const raw = JSON.stringify({schema:'airk.workbench.attachment/1',items:[{
    origin:{index_id:'index',source_root_id:'root',source_relative_path:'writer.rs',publication:{token:revision}},
    lines:{first:4,last:5},text:'A retained excerpt.',
  }]});
  const digest = '19'.repeat(32);
  const {Packet} = owner.roleReviewComponents((tag,props,...children)=>({tag,props,children}));
  const card = Packet('Review',raw,digest,Buffer.byteLength(raw),4096,1,()=>'Exporter',()=>{});
  const source = card.children.find(row => row?.children?.[0]?.tag === 'p');
  assert.deepEqual(source.children[0].children, ['Exporter · writer.rs:4–5', ' · Indexed version 2']);
  assert.equal(source.children.at(-1).children[0], 'A retained excerpt.');
  const details = card.children.find(row => row?.tag === 'details');
  assert.equal(details.props.open, undefined);
  assert.equal(details.children[0].children[0], 'Details');
  assert.deepEqual(JSON.parse(details.children.at(-1).children[0]), { attachment: raw, sha256: digest });
  assert.ok(!JSON.stringify(card.children.filter(row => row !== details)).includes(revision));
});

test('missing indexes can only select validated children of the confirmed workspace', () => {
  assert.equal(owner.absoluteRoot('\\\\?\\C:\\workbench-fixture'), workspace);
  for (const path of ['../payments', 'C:\\fixture\\..\\payments', '\\\\?\\GLOBALROOT\\Device', '/tmp/../fixture', 'C:\\fixture\\nul.txt']) {
    assert.equal(owner.absoluteRoot(path), undefined, path);
  }
  assert.deepEqual(owner.browseChild(workspace, { path: indexes[2].root, name: 'payments', kind: 'folder' }),
    { path: indexes[2].root, name: 'payments' });
  for (const entry of [
    { path: 'C:\\other\\payments', name: 'payments', kind: 'folder' },
    { path: workspace + '\\nested\\payments', name: 'payments', kind: 'folder' },
    { path: indexes[2].root, name: 'payments', kind: 'link' },
    { path: indexes[2].root, name: 'payments', kind: 'folder', indexes: [{ use: 'index_data' }] },
  ]) assert.equal(owner.browseChild(workspace, entry), undefined);
  assert.equal(owner.rootContains('C:\\work', 'C:\\workspace'), false);
  assert.equal(owner.searchQuery('é'.repeat(2049)), undefined);
  assert.equal(owner.searchQuery('  ' + query + '  '), query);
});


test('the header search counts available indexes and links only hits from the displayed result', () => {
  const first = {indexId:'exporter',key:'first',kind:'Passage',relative:'guide.md',label:'Line 1'};
  const selected = {indexId:'exporter',key:'second',kind:'Symbol',relative:'writer.rs',label:'Lines 81–97'};
  const coverage = [
    {indexId:'payments',name:'Payments',state:'unavailable',reasons:['read_failed']},
    {indexId:'exporter',name:'Exporter',state:'partial',reasons:[]},
    {indexId:'importer',name:'Importer',state:'complete',reasons:[]},
  ];
  const view = owner.selectionCoverage('date',coverage,[first,selected],selected);
  assert.equal(view.searched,2);
  assert.deepEqual(view.members.map(row=>[row.name,row.detail,row.hit]),[
    ['Exporter','Symbol · writer.rs · Lines 81–97','second'],
    ['Importer','No matching passage',undefined],['Payments','read failed',undefined],
  ]);
  assert.equal(owner.selectionCoverage('date',coverage,[first],selected).members[0].hit,'first');
});


test('a search has three types, Passages first, each with one line that says what it finds', () => {
  assert.deepEqual(owner.SEARCH_KINDS.map(kind => [kind.id, kind.label, kind.description]), [
    ['passages', 'Passages', 'Passages find matching words in code and text.'],
    ['code', 'Code', 'Code finds a function, type or other name in source code.'],
    ['documents', 'Document facts by name', 'Document facts find a named heading, table or definition in a document.'],
  ]);
});

test('one line says what a search found and how much it covered', () => {
  const line = (matches, searched, indexes, rest) => owner.searchStatusLine({ matches, searched, indexes, ...rest });
  assert.equal(line(0, 0, 3, { busy: true }), 'Searching 3 indexes…');
  assert.equal(line(0, 0, 1, { busy: true }), 'Searching 1 index…');
  assert.equal(line(5, 3, 3), '5 matches · 3 of 3 indexes searched');
  assert.equal(line(1, 1, 1), '1 match · 1 of 1 index searched');
  assert.equal(line(0, 3, 3), 'No matches · 3 of 3 indexes searched');
  assert.equal(owner.searchStatusLine({ matches: 0, searched: 3, indexes: 3, rest: 'more' }), 'No matches yet · more to read · 3 of 3 indexes searched');
  assert.equal(owner.searchStatusLine({ matches: 0, searched: 3, indexes: 3, rest: 'cut' }), 'No matches · cut short · 3 of 3 indexes searched');
  assert.equal(line(4, 2, 3), '4 matches · 2 of 3 indexes searched');
  assert.equal(line(1200, 3, 3), '1,200 matches · 3 of 3 indexes searched');
  assert.equal(line(5, 3, 3, { rest: 'more' }), '5 matches shown · more available · 3 of 3 indexes searched');
  assert.equal(line(5, 3, 3, { rest: 'cut' }), '5 matches shown · cut short · 3 of 3 indexes searched');
  assert.equal(line(1, 3, 3, { rest: 'more' }), '1 match shown · more available · 3 of 3 indexes searched');
});

test('outline notes form two counted groups with each file once', () => {
  const partial = Array.from({ length: 25 }, (_, n) => 'src/part' + (n + 1) + '.ts');
  const notes = [...partial.map(path => 'Partial source outline · ' + path), 'Partial source outline · src/part1.ts',
    'Source outline unavailable · src/old.ts', 'Source outline unavailable · guides/a · b.md',
    'Some sources were left with their original passage titles.'];
  assert.deepEqual(owner.searchNoteGroups(notes), {
    groups: [{ title: 'Partial source outlines (25), longer than AIRK reads for titles', files: partial },
      { title: 'Source outlines unavailable (2)', files: ['src/old.ts', 'guides/a · b.md'] }],
    other: ['Some sources were left with their original passage titles.'],
  });
  assert.deepEqual(owner.searchNoteGroups([]), { groups: [], other: [] });
});

test('the closed Details line counts only what a person may want to open it for', () => {
  const closed = facts => owner.searchDetailsLabel({ indexes: 3, searched: 3, indexing: 0, notes: [], ...facts });
  assert.equal(closed(), 'Details');
  assert.equal(closed({ searched: 2, indexing: 1 }), 'Details · 2 indexes searched · 1 still indexing');
  assert.equal(closed({ searched: 1, indexing: 1 }), 'Details · 1 index searched · 1 still indexing · 1 not searched');
  assert.equal(closed({ searched: 2 }), 'Details · 2 indexes searched · 1 not searched');
  assert.equal(closed({ notes: ['Partial source outline · a.ts', 'Partial source outline · b.ts'] }), 'Details · 3 indexes · 2 partial source outlines');
  assert.equal(closed({ notes: ['Partial source outline · a.ts', 'Source outline unavailable · b.ts'] }), 'Details · 3 indexes · 1 partial source outline · 1 source outline unavailable');
});

test('the line for an index that was not searched names it and gives the reason that the service gave', () => {
  const row = (name, state, reasons, indexId = name) => ({ indexId, name, kind: 'Scope', state, reasons });
  const docs = row('payments-docs', 'unqueried', ['unpublished']), web = row('payments-web', 'unavailable', ['root_unavailable']);
  const ready = row('payments-api', 'complete', []);
  assert.equal(owner.partialCoverageLine([ready], new Set()), '');
  assert.equal(owner.partialCoverageLine([ready, docs], new Set(['payments-docs'])), 'Partial coverage · payments-docs is still indexing.');
  assert.equal(owner.partialCoverageLine([ready, docs], new Set()), 'Partial coverage · payments-docs was not searched: it has no published index yet.');
  assert.equal(owner.partialCoverageLine([ready, row('payments-docs', 'unavailable', ['unpublished', 'member_not_queried'])], new Set()),
    'Partial coverage · payments-docs was not searched: it has no published index yet.', 'the reason says it without the missing read');
  assert.equal(owner.partialCoverageLine([row('payments-docs', 'unavailable', ['member_not_queried'])], new Set()), 'Partial coverage · payments-docs was not searched: the read did not reach this folder.');
  assert.equal(owner.partialCoverageLine([ready, web], new Set()), 'Partial coverage · payments-web was not searched: a source folder was unavailable.');
  assert.equal(owner.partialCoverageLine([ready, docs, web], new Set(['payments-docs'])),
    'Partial coverage · payments-docs is still indexing. payments-web was not searched: a source folder was unavailable.');
  // An index that was only partly searched has results, so it is named with its reason too.
  assert.equal(owner.partialCoverageLine([row('payments-api', 'partial', ['deadline'])], new Set()), 'Partial coverage · payments-api was partly searched: time limit reached.');
  // The service's own sentence keeps one full stop.
  assert.equal(owner.partialCoverageLine([row('payments-api', 'unavailable', ['The folder could not be read.'])], new Set()),
    'Partial coverage · payments-api was not searched: The folder could not be read.');
});

test('a failed search gives its reason in plain words and keeps the code for Details', () => {
  // The service's own sentence says where to look, so it is the one shown.
  assert.deepEqual(owner.searchFailure({ code: 'worker_start_exhausted', message: 'The search process could not start. Read the startup log, then restart the project.' }), {
    title: 'Search failed.', message: 'The search process could not start. Read the startup log, then restart the project.', code: 'worker_start_exhausted',
  });
  assert.deepEqual(owner.searchFailure({ transport: true }), {
    title: 'Search failed.', message: 'AIRK could not reach its local service.', command: 'airk service start',
  });
  // A busy service is described in the same words on every screen.
  assert.equal(owner.searchFailure({ code: 'registry_busy', message: 'Another change holds the registry lock.' }).message,
    'AIRK is already handling other work. Wait for the current work to finish, then try again.');
  // A reply that gives only a code never shows that code as the message.
  const bare = owner.searchFailure({ code: 'deadline', message: 'deadline' });
  assert.equal(bare.code, 'deadline');
  assert.doesNotMatch(bare.message, /deadline|_/);
});
