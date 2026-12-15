// SPDX-License-Identifier: Apache-2.0
import { snapshotNotice } from './disposition';
import { agentFactView, AGENT_TOOLS } from '../../../vscode/src/agentFacts';
import type { ScreenOperation } from '../../../contracts-gen/i3';
import { presentationComponents } from '../presentation';
import type { ContextItem } from './composeDraft';
import { fields, indexedVersion, searchCoverageReason, searchFolderStatus, string, type SearchCitation, type SearchCoverage } from './search';
import { evidenceText } from './composeDraft';

export const CLAIM_ROLES = [
  { id: 'policy', label: 'Documentation', badge: 'Policy' },
  { id: 'implementation', label: 'Implementation', badge: 'Observed' },
  { id: 'reproduction', label: 'QA reproduction', badge: 'Reproduced' },
] as const;

export type ClaimRole = typeof CLAIM_ROLES[number]['id'];
export type ClaimSelection = Partial<Record<ClaimRole, string>>;

export function selectedClaims(items: readonly ContextItem[], roles: ClaimSelection) {
  return CLAIM_ROLES.map(role => {
    const item = items.find(item => item.key === roles[role.id] && !item.evidence.removed);
    return { role, item };
  });
}

const screenNames: Record<ScreenOperation, string> = {
  review_changes: 'Changed-file review', covering_tests: 'Covering tests',
  related_code: 'Related code', session_map: 'Session map',
};

const changes: Readonly<Record<string, string>> = {
  added: 'Added', modified: 'Modified', deleted: 'Deleted', renamed: 'Renamed',
  untracked: 'Untracked', conflicted: 'Conflicted',
};

export function readableScreenContext(operation: ScreenOperation, exact: string): string {
  const unavailable = 'The named observations could not be displayed. Open Details to inspect the retained attachment.';
  try {
    const envelope = fields(JSON.parse(exact));
    const args = fields(envelope.arguments), result = fields(envelope.result);
    if (operation === 'review_changes') {
      if (!Array.isArray(result.files)) return unavailable;
      const files = result.files.map(raw => {
        const row = fields(raw), change = fields(row.change);
        const path = string(row.path) || string(change.path);
        if (!path) return 'A changed file was retained without a location.';
        const kind = changes[string(change.change)] ?? 'Changed';
        const prior = string(change.original_path);
        return [path + ' · ' + kind, prior ? 'Original location: ' + prior : '',
          row.test_candidate === true ? 'Test candidate' : '',
          ...(Array.isArray(row.reads) ? row.reads.flatMap(raw => {
            const observation = fields(raw), request = fields(observation.request), response = fields(observation.response);
            if (request.tool !== 'covering_tests' && request.tool !== 'related_code') return [];
            if (response.isError === true) return [screenNames[request.tool] + ' could not be read. Run that read again in Evidence desk.'];
            return [readableScreenContext(request.tool, JSON.stringify({
              arguments: { path }, result: response.structuredContent,
            }))];
          }) : [])].filter(Boolean).join('\n');
      });
      return [files.length ? files.length + (files.length === 1 ? ' changed file' : ' changed files') : 'No changed files observed.',
        ...files, typeof result.tests_executed === 'number' ? 'Tests run: ' + result.tests_executed : '',
        typeof result.next_offset === 'number' ? 'More changed files were available at the time of the read.' : ''].filter(Boolean).join('\n');
    }
    const read = operation === 'related_code' ? 'related' : operation === 'covering_tests' ? 'tests' : 'map';
    const view = agentFactView({ read, tool: AGENT_TOOLS[read], arguments: args }, result);
    if (view.error) return unavailable;
    const facts = view.facts.filter(fact => !['Revision', 'Publication', 'Settings', 'Test-run catalog entry', 'Size'].includes(fact.label));
    return [view.headline, ...facts.map(fact => fact.label + ': ' + fact.value), view.text, view.note, ...view.cuts,
      ...view.sections.flatMap(section => section.rows.length ? [section.title, ...section.rows.map(row =>
        [row.title, row.location !== row.title ? row.location : '', ...row.tags, ...row.lines].filter(Boolean).join(' · '))] : [section.empty]),
    ].filter(Boolean).join('\n');
  } catch {
    return unavailable;
  }
}

export function indexedPassageIdentity(item: ContextItem | undefined): string | undefined {
  const origin = item?.evidence.origin;
  if (!origin || !('index_id' in origin)) return;
  return JSON.stringify([origin.index_id, origin.source_root_id, origin.source_relative_path,
    origin.publication.token, item?.evidence.lines ?? null]);
}

export function indexedSourceLabel(item: ContextItem): string {
  const { origin, lines } = item.evidence;
  if ('screen_context' in origin) return screenNames[origin.screen_context.operation] ?? 'Screen evidence';
  const span = lines ? ':' + lines.first + (lines.last !== lines.first ? '–' + lines.last : '') : '';
  return origin.source_relative_path + span;
}

type SelectionHit = Pick<SearchCitation, 'key' | 'indexId' | 'kind' | 'relative' | 'label'>;
export function selectionCoverage(query: string, coverage: readonly Pick<SearchCoverage, 'indexId' | 'name' | 'state' | 'reasons'>[], hits: readonly SelectionHit[], current?: SelectionHit) {
  const members = coverage.map(row => {
    const hit = current?.indexId === row.indexId && hits.includes(current) ? current : hits.find(item => item.indexId === row.indexId);
    const searched = row.state === 'complete' || row.state === 'partial';
    const detail = hit ? hit.kind + ' · ' + hit.relative + ' · ' + hit.label
      : row.reasons.map(searchCoverageReason).join(', ') || (searched ? 'No matching passage' : 'Index was not searched');
    return {id:row.indexId, name:row.name, detail, hit:hit?.key, searched, state:row.state};
  });
  members.sort((a,b)=>Number(b.searched)-Number(a.searched));
  return {query, members, searched:members.filter(row=>row.searched).length};
}
export type SelectionCoverage = ReturnType<typeof selectionCoverage>;

type Child<N> = N | string | null;
type View<N> = (tag: string, props: Record<string, unknown> | null, ...children: Child<N>[]) => N;

export function frozenAttachmentRows(attachment: string, rootName = (_index: string, root: string) => root) {
  if (!attachment) return [];
  try {
    const decoded = fields(JSON.parse(attachment));
    if (decoded.schema !== 'airk.workbench.attachment/1' || !Array.isArray(decoded.items)) return;
    const rows: {title: string; source: string; text: string; revision?: string; screenEvidence?: boolean}[] = [];
    for (const entry of decoded.items) {
      const {origin: raw, lines: span, text} = fields(entry);
      const origin = fields(raw), lines = fields(span);
      if (typeof text !== 'string') return;
      const path = string(origin.source_relative_path);
      const location = span ? ':' + String(lines.first) + '–' + String(lines.last) : '';
      const revision = string(fields(origin.publication).token);
      if (origin.screen_context) {
        const operation = fields(origin.screen_context).operation as ScreenOperation;
        const title = Object.hasOwn(screenNames, operation) ? screenNames[operation] : undefined;
        if (!title) return;
        rows.push({title, source: 'From this screen · ' + title, text: readableScreenContext(operation, text), screenEvidence: true});
        continue;
      }
      const source = [rootName(string(origin.index_id), string(origin.source_root_id)), path + location];
      const title = path.split('/').at(-1);
      if (!title || !source.every(Boolean) || !revision) return;
      rows.push({title, source: source.join(' · '), text, revision});
    }
    return rows;
  } catch { return; }
}

export function roleReviewComponents<N>(h: View<N>) {
  const { EmptyState, TechnicalDetails } = presentationComponents(h);
  function EmptyBrief(search: () => void): N {
    return EmptyState({
      title: 'No pinned evidence yet',
      description: 'Open a search result and select Pin to brief.',
      action: { label: 'Search the project', run: search },
    });
  }
  function Claims(options: { items: readonly ContextItem[]; roles: ClaimSelection; statements: Partial<Record<ClaimRole,string>>;
    origin(item: ContextItem): string; inspect(role: ClaimRole): void; search(): void }): N {
    const rows = selectedClaims(options.items, options.roles);
    const count = rows.filter(row => row.item).length;
    return h('div', { class:'wk-claims' }, ...rows.map(({role,item}) => {
      const statement = item && (options.statements[role.id] || evidenceText(item.evidence).trim().split('\n')[0]);
      return h('button', { type:'button', class:'wk-claim wk-claim-'+role.id, key:role.id, onClick:()=>options.inspect(role.id) },
        h('span', {class:'wk-eyebrow'}, role.label),
        h('strong', {class:'wk-claim-title'}, item?.title ?? 'Choose a cited source'),
        item ? h('small', null, options.origin(item)) : null,
        statement ? h('span', {class:'wk-claim-excerpt'}, statement) : null);
    }),
      count === 0 ? EmptyState({
        title: 'Choose a cited passage to start comparing claims',
        description: 'Search the project and add a passage to context, or choose a source already in context.',
        action: { label: 'Search the project', run: options.search },
      }) : h('p', {role:'status'}, count === 1
        ? 'Choose another cited source to compare with this passage.'
        : 'Compare what the selected passages support.'));
  }
  function ContextItems(items: readonly ContextItem[], open: (item: ContextItem)=>void, root: (item: ContextItem)=>string): N {
    return h('div',{class:'wk-context-items'},...items.filter(item=>!item.evidence.removed).map(item =>
      h('button',{type:'button',key:item.key,class:'wk-context-item',onClick:()=>open(item)},
        h('span',{class:'wk-badge'},'screen_context' in item.evidence.origin?'From screen':'From search'),
        h('strong',null,item.title),h('code',null,root(item)+' · '+indexedSourceLabel(item)),
        h('span',{class:'wk-context-excerpt'},'screen_context' in item.evidence.origin
          ? readableScreenContext(item.evidence.origin.screen_context.operation, evidenceText(item.evidence)).split('\n')[0]
          : item.evidence.edit==='original' && item.excerpt ? item.excerpt : evidenceText(item.evidence)))));
  }
  function Packet(title: string, attachment: string, digest: string, bytes: number, budget: number, included: number,
      rootName: (index: string, root: string)=>string, edit: () => void,
      snapshotStatus?: (position: number)=>string | undefined, destination?: { destination: string; folder?: string }): N {
    const rows = frozenAttachmentRows(attachment, rootName) ?? [];
    const hasScreenEvidence = rows.some(row => row.screenEvidence);
    const evidenceTitle = hasScreenEvidence ? 'Evidence to send' : 'Exact evidence attachment';
    const readable = rows.map((row, position) => {
      const notice = snapshotNotice(snapshotStatus?.(position));
      return h('div',{key:position},h('p',null,row.source,row.revision ? ' · ' + indexedVersion(row.revision) : null),
        notice ? h('span',{class:'wk-badge wk-pending'},notice) : null,h('pre',{class:'wk-packet-text'},row.text));
    });
    return h('section',{class:'wk-card wk-task wk-packet','aria-label':evidenceTitle},
      h('div',{class:'wk-eyebrow'},'Outgoing message'),h('h2',null,title),
      destination ? h('dl',{class:'wk-packet-destination'},
        h('dt',null,'Recipient'),h('dd',null,destination.destination),
        h('dt',null,'Working folder'),h('dd',null,destination.folder || 'Folder unavailable')) : null,
      h('div',{class:'wk-packet-meta'},h('h3',null,evidenceTitle),h('span',{class:'wk-badge'},bytes.toLocaleString()+' of '+budget.toLocaleString()+' bytes · UTF-8')),
      ...readable, !attachment ? h('p',null,'No evidence will be attached.') : !readable.length ? h('p',null,'The attachment is available in Details.') : null,
      hasScreenEvidence ? h('p', null, 'Open Details to inspect the exact outgoing attachment.') : null,
      TechnicalDetails({ value: { attachment, sha256: digest }, filename: 'airk-outgoing-evidence.json' }),
      h('div',{class:'wk-source-actions'},
        h('button',{type:'button',class:'wk-primary',onClick:edit},'Edit selection'),h('span',{class:'wk-badge'},included === 1 ? '1 item kept' : included+' items kept')));
  }
  function Selection(options: { observation:SelectionCoverage; project:string; search():void; open(key:string):void; setup(id:string):void; busy:boolean }) {
    const {observation: view} = options;
    const count = view.searched+' of '+view.members.length+' indexes searched';
    return h('section',{class:'wk-card wk-task wk-selection','aria-label':'Local project search'},
      h('span',{class:'wk-eyebrow'},'Local search'),h('h2',null,'Where does “'+view.query+'” come from?'),
      h('div',{class:'wk-selection-query'},h('code',null,options.project+' / Header search'),
        h('div',null,h('mark',null,view.query),h('button',{type:'button',class:'wk-primary',disabled:options.busy,onClick:options.search},'Search again')),
        h('small',null,'The query stays available during index setup.')),
      h('ul',{class:'wk-selection-members'},...view.members.map(row=>
        h('li',{key:row.id},h('strong',null,row.name),row.hit ? h('button',{type:'button',class:'wk-link',disabled:options.busy,onClick:()=>options.open(row.hit!)},row.detail) : h('span',null,row.detail),
          h('span',{class:'wk-badge '+(row.searched?'wk-write':'wk-pending')},searchFolderStatus(row.state))))),
      h('div',{class:'wk-source-actions'},...view.members.filter(row=>!row.searched).map(row=>
        h('button',{key:row.id,type:'button',class:'wk-primary',onClick:()=>options.setup(row.id)},'Index setup · '+row.name)),
        h('span',{class:'wk-badge'},count)));
  }
  function LocalSearch(observation: SelectionCoverage): N {
    return h('section',{class:'wk-selection-note','aria-label':'Local search'},
      h('h3',null,'Workbench · local search'),h('p',null,'Opened from the project search box. No agent has run for this search.'),
      h('h3',null,'Search coverage'),h('p',null,observation.members.map(row=>row.name+' · '+(row.searched?'searched':row.detail)).join('. ')),
      h('h3',null,'After indexing'),h('p',null,'Run “'+observation.query+'” again to check newly published sources.'));
  }
  return {Claims,ContextItems,EmptyBrief,Packet,Selection,LocalSearch};
}
