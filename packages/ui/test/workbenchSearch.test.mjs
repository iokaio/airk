// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import test from 'node:test';
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { exporterLine, importerLine, indexes, packet, project, query, settlement, workspace } from './fixtures/workbenchSearch.mjs';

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

test('folder summaries distinguish bounded retrieval, pagination and unavailable text verification', () => {
  const raw = packet('search', [indexes[0]]);
  const payload = raw.members[0].result.structuredContent;
  Object.assign(payload, { publication: { member: 0 }, total: 24, cursor: 'native-cursor', truncated: true,
    freshness: { live_source_verified: true }, source_verification: { status: 'verified' } });
  const [paginated] = owner.projectPassages(raw, roots.slice(0, 1), query).coverage;
  assert.equal(paginated.state, 'complete');
  assert.equal(paginated.summary, 'Exporter · Indexed version 1 · Up to date · Searched · Showing ' +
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
  assert.equal(owner.publicationNotice({index_id:'other',state:'unpublished'},'payments'),'could not verify');
});

test('document coverage rejects missing, extra and repeated scope members', () => {
  const missing = packet('document_facts', indexes);
  missing.members.pop();
  const extra = packet('document_facts', indexes);
  extra.members.push(structuredClone(extra.members[0]));
  const duplicate = packet('document_facts', indexes);
  duplicate.members[1] = structuredClone(duplicate.members[0]);

  for (const malformed of [missing, extra, duplicate]) {
    assert.throws(() => owner.projectDocuments(malformed, roots), /Document coverage differs from the accepted index scope/);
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

test('the packet shows the indexed version and retains exact attachment and digest in closed Technical details', () => {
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
  assert.equal(details.children[0].children[0], 'Technical details');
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
