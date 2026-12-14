// SPDX-License-Identifier: Apache-2.0
// Presentation of the graphical Workbench. Hosts retain the controls, native receipts and event routing.
import type { TurnRequest } from '../../../contracts-gen/workbench_packet';
import type { ContextItem } from './composeDraft';
import { indexedSourceLabel } from './roleReview';
import { fields, nativeRoot, rootKey, rootWriteAccess, type OutlineHeading, type WriteAccess } from './search';

export type RoleRoot = { id: string; name: string; path: string };
export function agentDisplayName(id: string): string {
  const names: Record<string,string> = {claude:'Claude Code',codex:'Codex',copilot:'GitHub Copilot',grok:'Grok',agy:'Google Antigravity'};
  return names[id] ?? id;
}
export function agentDestination(agent: string, destination: string): string {
  return [...new Set([agent.trim(), destination.trim()].filter(Boolean))].join(' · ');
}

export function conversationRoots(roots: readonly RoleRoot[], access: WriteAccess) {
  const key = (path: string) => { const root = nativeRoot(path); return root && rootKey(root); };
  const folder = key(access.folder);
  const write = folder ? roots.find(root=>key(root.path)===folder) : undefined;
  return { writeName: write?.name ?? access.folder, reads: roots.filter(root=>access.readOnly || !folder || key(root.path)!==folder)
    .map(root=>({...root, badge:rootWriteAccess(root.path,access)})) };
}

type View<N> = (tag: string, attributes: Record<string,unknown>|null, ...children:(N|string|null)[]) => N;
export function roleSurfaceComponents<N>(h: View<N>) {
  const badge = (name: string, write = false) => h('span',{class:'wk-badge'+(write?' wk-write':'')},name);
  function Boundaries(options: {permission:N; access:WriteAccess; roots:readonly RoleRoot[]; client:boolean; help:boolean}) {
    const { access } = options, { writeName, reads } = conversationRoots(options.roots,access);
    return h('div',{class:'wk-boundaries'},options.permission,
      h('div',null,h('span',null,access.readOnly?'Write access':access.enforced?'Writes to':'Intended write folder'),
        ' ',h('strong',{title:access.folder},access.readOnly?'Read only':writeName||'Choose a folder'),' ',
        writeName && !access.readOnly ? badge(access.enforced?'writable':'intended',true) : null),
      h('div',null,h('span',null,'Reads'),' ',...(options.help?['Release documentation only']:reads.length
        ? reads.map(root=>h('span',{key:root.id},h('strong',null,root.name),' ',badge(root.badge),' ')) : ['No other indexed folders'])),
      options.client && !access.readOnly && !access.enforced ? h('p',{class:'wk-write-note'},'This client can write elsewhere.') : null);
  }
  function Summary(agent:string,skill:string,context:string,attachment:string,waiting:boolean) {
    if (waiting && !agent) return h('div', { class: 'wk-context-summary' },
      h('h3', null, 'Start a conversation'),
      h('p', null, 'Choose an agent and review the message and excerpts before sending.'));
    return h('div',{class:'wk-context-summary'},h('h3',null,'Current screen context'),
      h('p',null,agent?'Prepared locally from the index for '+agent+'. Preview the turn before sending.':'Prepared locally from the index. Select a client to preview the turn.'),
      h('dl',null,...[['Screen skill',skill||'None selected'],['Screen context',context],['Agent client',agent||'No client selected'],['Attachment',attachment]]
        .flatMap(([key,value])=>[h('dt',null,key),h('dd',null,value)])),waiting?h('strong',null,'Waiting for your message'):null);
  }
  function Composer(options:{prompt:N; context:N; bytes:string; edit():void; attach?:()=>void; instructions:N; folder:N; permission:string; boundary:string; actions:N}) {
    return h('div',{class:'wb-compose-controls'},options.prompt,
      h('div',{class:'wk-context-choice'},options.context,h('span',null,'· '+options.bytes),
        h('button',{type:'button',onClick:options.edit},'Edit'),
        options.attach?h('button',{type:'button',class:'wk-attach',onClick:options.attach},'+ Attach source'):null),
      options.instructions,options.folder,h('span',{class:'wk-link'},options.permission),
      options.boundary?h('p',{class:'wk-write-note'},options.boundary):null,options.actions);
  }
  function SearchForm(options:{input:N; scored:boolean; busy:boolean; submit():void}) {
    return h('form',{class:'wb-form',onSubmit:(event:Event)=>{event.preventDefault();options.submit();}},
      h('div',{class:'wb-search-input'},options.input,options.scored ? badge('Locally scored') : null,
        h('button',{type:'submit','data-help-action':'search','aria-disabled':options.busy||undefined},options.busy?'Searching…':'Search')));
  }
  function SearchResult(row:{id:string;title:string;fileKind:string;locator:string;excerpt:string;collected:boolean;disabled:boolean;
    selected?:boolean;score?:string;open():void;context():void}) {
    return h('li',{key:row.id,'data-result-id':row.id,class:'wb-citation wk-result'+(row.collected?' wk-in-context':'')},
      h('span',{class:'wk-file-kind'},row.fileKind==='DOCX'?'DOC':row.fileKind),
      h('button',{type:'button',class:'wk-result-title','data-help-action':'open-citation','aria-current':row.selected?'true':undefined,disabled:row.disabled,onClick:row.open},row.title),
      h('div',{class:'wk-result-tools'},
        row.score ? h('span',{class:'wk-badge wk-score',title:row.score,tabIndex:0},row.score.split(' · ')[0]) : null,
        h('button',{type:'button',class:'wk-result-inspect',disabled:row.disabled,onClick:row.open},'Inspect passage')),
      h('code',{class:'wb-locator'},row.locator),
      h('button',{type:'button',class:'wk-result-add','aria-pressed':row.collected,disabled:row.disabled,onClick:row.context},
        row.collected?'✓ In context':'+ Add to context'),h('span',{class:'wk-result-excerpt',title:row.excerpt},row.excerpt));
  }
  function Outlines(rows: readonly OutlineHeading[]) {
    return h('details', null, h('summary', null, 'Indexed source outlines'),
      h('ul', null, ...rows.map((row, position) => h('li', { key: position },
        h('strong', null, row.title), ' · ' + row.index + ' · ' + row.file + ' · ' + row.location))));
  }
  function PacketSummary(request: TurnRequest, agent: string, billing?: string) {
    return h('section',{class:'wk-context-summary wk-packet-summary','aria-label':'Outgoing turn'},
      h('h3',null,'You · message draft'),h('p',null,request.prompt),
      h('h3',null,'Agent destination'),h('p',null,[agentDestination(agent, request.destination), billing?'Billing · '+billing:'Billing unknown'].filter(Boolean).join(' · ')+'. Send sends the reviewed message and evidence to this destination.'),
      h('h3',null,'Workbench session'),h('p',null,request.history.length ? 'Curated history · '+request.history.length+' messages' : 'Fresh session. No prior messages selected.'),
      ...request.history.map((entry,index)=>h('div',{key:index},h('strong',null,entry.role),h('pre',{class:'wb-compose-text'},entry.text))),
      h('p',null,'Visible skill · ',h('strong',null,request.skill?.name ?? 'None')),
      request.skill?h('details',null,h('summary',null,'Outgoing instructions'),h('pre',{class:'wb-compose-text'},request.skill.text)):null);
  }
  function OmissionRecord(omissions: unknown, items: readonly ContextItem[], rootLabel: (item: ContextItem)=>string,
      restore: (item: ContextItem)=>void) {
    const entries = Array.isArray(omissions) ? omissions.map(fields) : undefined;
    return h('section',{class:'wk-card wk-source','aria-label':'Excluded from this message'},
      h('div',{class:'wk-eyebrow'},'Excluded from this message'),
      ...(!entries ? [h('p',null,'Omission record unavailable.')] : !entries.length ? [h('p',null,'No evidence was omitted.')] :
        entries.map((entry,i)=>{
          const item = items.find(row=>row.evidence.id===entry.item_id);
          const reason = entry.reason==='user_removed' ? 'Removed from this turn' : entry.reason==='budget' ? 'Outside the attachment budget' :
            entry.reason==='secret_redaction' ? 'Sensitive content redacted · '+(typeof entry.secret_rule==='string'?entry.secret_rule.replaceAll('_',' '):'redacted') : 'Omission reason unavailable';
          return h('div',{key:i},h('strong',null,item?rootLabel(item)+' · '+indexedSourceLabel(item):'Context item'),h('p',null,reason),
            item?.evidence.removed && entry.reason==='user_removed' ? h('button',{type:'button',onClick:()=>restore(item)},'Restore removed item') : null);
        })));
  }
  return { Boundaries, Summary, Composer, SearchForm, SearchResult, OmissionRecord, PacketSummary, Outlines };
}
