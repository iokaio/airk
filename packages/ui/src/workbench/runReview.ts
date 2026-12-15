// SPDX-License-Identifier: Apache-2.0
import { digestText } from './digestText';
import type { MissingReviewInput } from './reviewHost';
import { shownExcerpt, type ContextItem } from './composeDraft';
import { nativeRoot, rootKey } from './search';

export type RunFlow = 'patch' | 'worksheet' | 'hold';
export const runLabels = {
  patch: {page:'Review a change against its evidence', subtitle:'Compare the candidate and governing definition with the checks on the tested revision.', section:'Change review', rail:'Change reports', source:'Governing definition', log:'Indexed test log', disposition:'Offer the patch for code review', action:'Record change review'},
  worksheet: {page:'Check expected output', subtitle:'Use distinct text sentinels and inspect the indexed output from the earlier run.', section:'QA worksheet', rail:'Conflicts', source:'Earlier worksheet', log:'Indexed output', disposition:'Earlier output', action:'Open output log'},
  hold: {page:'Check a recorded run’s result', subtitle:'Compare the agent’s account with the recorded command and the evidence attached to it.', section:'Run review', rail:'Run activity', source:'Earlier worksheet', log:'Indexed retest activity', disposition:'Hold sign-off', action:'Record run review'},
} as const;

type ReportRoot = {index:string; root:string};
export type TurnReport = {scope:string; click:string; text:string; agent:string; root?:ReportRoot};

export function reportRoot(members:readonly {id:string;roots:readonly {id:string;path:string;missing:boolean}[]}[], cwd?:string): ReportRoot|undefined {
  const directory=cwd && nativeRoot(cwd);
  if (!directory) return;
  const matches=members.flatMap(member=>member.roots.flatMap(root=>{
    const path=nativeRoot(root.path);
    return !root.missing && path && rootKey(path)===rootKey(directory) ? [{index:member.id,root:root.id}] : [];
  }));
  return matches.length===1 ? matches[0] : undefined;
}
export type RunDraft = {
  title:string; source:string; log:string; candidate:string; scope:string; followup:string; author:string;
  present:string; absent:string; presentLabel:string; absentLabel:string; followupLabel:string;
};
/** Source arguments are admitted passage identities, or undefined for a missing choice. */
export function missingRunInputs(flow: RunFlow, draft: RunDraft, selection: {
  saveIndex: boolean; source?: string; log?: string; candidate?: string;
}): MissingReviewInput[] {
  const { saveIndex, source, log, candidate } = selection;
  if (flow === 'worksheet') return log ? [] : [{ field: 'log', message: 'Choose the indexed output log.' }];

  const missing: MissingReviewInput[] = [];
  if (!draft.title.trim()) missing.push({ field: 'title', message: 'Enter a review title.' });
  if (!source) missing.push({ field: 'source', message: 'Choose the governing source.' });
  if (!log) missing.push({ field: 'log', message: 'Choose the run log.' });
  else if (log === source) missing.push({ field: 'log', message: 'Choose a different log from the governing source.' });
  if (flow === 'patch') {
    if (!candidate) missing.push({ field: 'candidate', message: 'Choose the candidate file.' });
    else if (candidate === source || candidate === log) missing.push({ field: 'candidate', message: 'Choose a candidate file distinct from the source and log.' });
  }
  if (!draft.scope.trim()) missing.push({ field: 'scope', message: 'Describe the build, fixture and review scope.' });
  if (!draft.followup.trim()) missing.push({ field: 'followup', message: 'Enter the open follow-up.' });
  if (!draft.author.trim()) missing.push({ field: 'author', message: 'Enter who is recording the review.' });
  if (!saveIndex) missing.push({ field: 'index', message: 'Choose where to save the review.' });
  return missing;
}

export const emptyRunDraft: RunDraft = {title:'',source:'',log:'',candidate:'',scope:'',followup:'',author:'',present:'',absent:'',presentLabel:'',absentLabel:'',followupLabel:''};

/** A client can attribute a log to its turn, but only a native witness can supply a typed test receipt. */
export function logAttribution(log: ContextItem, report?: TurnReport): string {
  const { origin } = log.evidence;
  const hash = log.sourceHash;
  if (!report?.root || !('index_id' in origin) || !hash || !/^[0-9a-f]{64}$/.test(hash)
      || origin.index_id !== report.root.index || origin.source_root_id !== report.root.root) {
    return 'Indexed source';
  }
  const reference = 'Run log: ' + origin.source_relative_path + ' · SHA-256 ' + hash;
  return report.text.split('\n').some(line => line.trim() === reference) ? 'Client reported' : 'Indexed source';
}

export function worksheetPassages(selected:ContextItem|undefined,items:readonly ContextItem[]) {
  const selectedOrigin=selected?.evidence.origin;
  if (!selectedOrigin || !('index_id' in selectedOrigin)) return [];
  return items.filter(item=>{
    const origin=item.evidence.origin;
    return !item.evidence.removed && 'index_id' in origin && origin.index_id===selectedOrigin.index_id
      && origin.source_root_id===selectedOrigin.source_root_id && origin.source_relative_path===selectedOrigin.source_relative_path
      && origin.publication.token===selectedOrigin.publication.token;
  });
}

export function worksheetCheck(passages:readonly string[], literal:string, expect:'present'|'absent') {
  if (!literal || !passages.some(text=>text.includes(literal))) return {state:'Unverified', detail:'The selected passage does not establish presence or absence.'};
  return {state:expect==='present'?'Passed':'Failed',detail:'Found in the selected output passage.'};
}

/** Keep the indexed command and its reported results together. The disclosure retains every original line. */
export function activityExcerpt(text: string): string {
  const lines = text.split('\n').map(line => line.trim()).filter(Boolean);
  const observations = lines.filter(line => /^(?:Command:|Exit(?: status:| \d)|Tested |Client reported |Sentinel observations attached:)/i.test(line));
  const summary = observations.some(line => /^Command:/i.test(line)) && observations.some(line => /^Exit/i.test(line))
    ? observations : lines;
  return summary.slice(0, 5).join('\n');
}

type Child<N> = N|string|null;
type View<N> = (tag:string,props:Record<string,unknown>|null,...children:Child<N>[])=>N;
export function runReviewComponents<N>(h:View<N>) {
  function RunReview(options:{flow:RunFlow;draft:RunDraft;report?:TurnReport;log?:ContextItem;output:readonly ContextItem[];candidate?:string;
      ready:boolean;saved:boolean;action:N;settings:N;feedback:N}) {
    const {flow,draft,report,log}=options, labels=runLabels[flow];
    const text=log ? shownExcerpt(log, log.evidence.original_text) : '';
    const witness=log?logAttribution(log,report):undefined;
    const chip=(label:string,pending=false)=>h('span',{class:'wk-badge '+(label==='Failed'?'wk-case-error':pending?'wk-pending':'wk-review-status')},label);
    const row=(name:string,literal:string,expect:'present'|'absent')=>{
      const check=worksheetCheck(options.output.map(item=>item.evidence.original_text),literal,expect);
      return h('li',null,h('strong',null,name),h('div',null,h('code',null,literal||'Select a sentinel'),h('p',null,check.detail)),chip(check.state,check.state!=='Passed'));
    };
    const worksheet=flow==='worksheet';
    return h('section',{class:'wk-card wk-task wk-review wk-decision wk-run-review','data-flow':flow,'aria-label':labels.section},
      h('div',{class:'wk-eyebrow'},labels.section),h('h2',null,draft.title||labels.section),
      worksheet ? h('div',null,h('p',null,draft.scope||'Select the worksheet and its corresponding output.'),
        h('ul',{class:'wk-selection-members wk-worksheet'},row(draft.presentLabel || 'Expected present',draft.present,'present'),row(draft.absentLabel || 'Expected absent',draft.absent,'absent'),
          draft.followup?h('li',null,h('strong',null,draft.followupLabel || 'Outside this check'),h('span',null,draft.followup),chip('Open',true)):null))
      : h('div',{class:'wk-review-choices wk-review-pair'},
        h('article',{class:'wk-review-choice'},h('h3',null,'Agent report'),chip('Agent statement'),
          h('p',null,...digestText(h,report?.text.split('\n')[0]||'No completed agent reply in this scope.'))),
        h('article',{class:'wk-review-choice wk-wording'},h('h3',null,'Recorded activity'),chip(witness||labels.log),
          h('p',{class:'wk-run-log'},...digestText(h,text ? activityExcerpt(text):'Select an indexed log.')),
          log?h('details',null,h('summary',null,labels.log),h('pre',null,text)):null)),
      !worksheet?h('div',{class:'wk-review-note'},h('span',{class:'wk-eyebrow'},flow==='patch'?'Developer disposition':'QA disposition'),
        h('h3',null,labels.disposition),draft.followup ? chip(flow==='patch'?'Consumer check open':'Verification pending',true):null,
        options.candidate?h('p',null,'Candidate · ',h('code',null,options.candidate)):null,
        h('p',null,draft.scope),h('p',null,draft.followup)):null,
      h('div',{class:'wk-review-controls'},options.action,options.ready && !worksheet ? chip(options.saved?'Review note saved':flow==='patch'?'Ready for code review':'Sign-off on hold'):null,options.settings),
      options.feedback);
  }
  return {RunReview};
}
