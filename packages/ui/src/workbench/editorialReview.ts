// SPDX-License-Identifier: Apache-2.0
import { digestText } from './digestText';
import type { MissingReviewInput } from './reviewHost';

/** Draft material comes from the reviewer. Source identity stays on the selected context item. */
export type ReviewFlow = 'architecture' | 'wording';
export type ReviewStep = 'draft' | 'decision';
export interface ReviewDraft {
  subject: string;
  firstTitle: string;
  firstText: string;
  firstWork: string;
  secondTitle: string;
  secondText: string;
  secondWork: string;
  owner: string;
  rationale: string;
  revisions: string;
  author: string;
  source: string;
  editedSource: string;
  openIssue: string;
}
export const blankReview: ReviewDraft = {
  subject: '', firstTitle: '', firstText: '', firstWork: '', secondTitle: '', secondText: '', secondWork: '', owner: '', rationale: '', revisions: '', author: '', source: '', editedSource: '', openIssue: '',
};

export function missingEditorialInputs(step: ReviewStep, draft: ReviewDraft, governingSource: boolean, saveIndex: boolean, editedSource?: 'missing' | 'same'): MissingReviewInput[] {
  const missing: MissingReviewInput[] = [];
  if (!draft.subject.trim()) missing.push({ field: 'subject', message: 'Enter the question or section.' });
  if (!draft.firstText.trim()) missing.push({ field: 'firstText', message: 'Describe the first option or current wording.' });
  if (!draft.secondText.trim()) missing.push({ field: 'secondText', message: 'Describe the alternative or proposed wording.' });
  if (!draft.owner.trim()) missing.push({ field: 'owner', message: 'Enter the decision owner or evidence summary.' });
  if (!draft.rationale.trim()) missing.push({ field: 'rationale', message: 'Describe the rationale or scope of the evidence.' });
  if (!governingSource) missing.push({ field: 'source', message: 'Choose a governing source from this project.' });
  if (editedSource) missing.push({ field: 'editedSource', message: editedSource === 'same'
    ? 'Choose an edited source distinct from the governing source.'
    : 'Choose the edited source from this project.' });
  if (step === 'decision') {
    if (!draft.author.trim()) missing.push({ field: 'author', message: 'Enter who is recording the review.' });
    if (!saveIndex) missing.push({ field: 'index', message: 'Choose where to save the review.' });
  }
  return missing;
}

export function reviewLabels(flow: ReviewFlow, step: ReviewStep) {
  if (flow === 'architecture') return {
    page: step === 'draft' ? 'Compare two options and record a decision' : 'Record the recommendation',
    subtitle: step === 'draft' ? 'Compare both options against the governing source.' : 'Keep the recommendation, governing source and decision authority together.',
    eyebrow: step === 'draft' ? 'Architecture decision' : 'Decision draft',
    first: 'Recommendation', second: 'Alternative', note: 'Authority', owner: 'Decision owner',
    action: step === 'draft' ? 'Review draft' : 'Save recommendation', disposition: 'request_owner_approval' as const,
  };
  return {
    page: step === 'draft' ? 'Review documentation wording' : 'Approve a sentence a reader can verify',
    subtitle: step === 'draft' ? 'Redline the documentation against the governing passage.' : 'Keep the governing source and the evidence for this revision available.',
    eyebrow: step === 'draft' ? 'Writer’s draft' : 'Editorial review',
    first: 'Current wording', second: 'Proposed wording', note: step === 'draft' ? 'Margin note' : 'Evidence note', owner: 'Evidence summary',
    action: step === 'draft' ? 'Review draft' : 'Accept wording', disposition: 'accept_wording' as const,
  };
}

export function reviewNote(flow: ReviewFlow, draft: ReviewDraft): string {
  const labels = reviewLabels(flow,'decision');
  return [draft.subject, labels.first+' · '+draft.firstTitle, draft.firstText, draft.firstWork, labels.second+' · '+draft.secondTitle,
    draft.secondText, draft.secondWork, labels.owner+' · '+draft.owner, draft.rationale, draft.openIssue.trim() && 'Open follow-up · '+draft.openIssue.trim(), draft.revisions].filter(Boolean).join('\n\n');
}

type Child<N> = N | string | null;
type View<N> = (tag:string, props:Record<string, unknown> | null, ...children:Child<N>[])=>N;

export function reviewStatus(flow: ReviewFlow, step: ReviewStep, ready: boolean, saved: boolean): string | undefined {
  if (step !== 'decision' || !ready) return;
  if (flow === 'architecture') return 'Awaiting owner';
  return saved ? 'Wording accepted' : 'Ready for editorial approval';
}

export function editorialComponents<N>(h:View<N>) {
  function Review(options:{flow:ReviewFlow;step:ReviewStep;draft:ReviewDraft;action:N;editor:N;feedback:N;status?:string}) {
    const {flow,step,draft} = options, labels = reviewLabels(flow,step);
    const architecture = flow==='architecture', deciding = step==='decision';
    const block=(title:string, type:string, text:string, tone:string)=>h('article',{class:'wk-review-choice '+tone},
      h('h3',null,title),h('span',{class:'wk-badge'},type),h('p',null,text));
    const draftBlock = (heading:string, text:string, work:string, tone:string)=>h('article',{class:'wk-review-choice '+tone},
      h(architecture?'h3':'span',architecture?null:{class:'wk-eyebrow'},heading),h('p',null,text),work?h('strong',{class:'wk-work-required'},work):null);
    return h('section',{class:'wk-card wk-task wk-review '+(deciding?'wk-decision':'wk-drafting'),'aria-label':labels.eyebrow},
      h('div',{class:'wk-eyebrow'},labels.eyebrow),h('h2',null,draft.subject || (architecture?'Compare two options':'Review the guide sentence')),
      h('div',{class:'wk-review-choices '+(deciding?'wk-review-pair':'wk-review-stack')},
        !deciding ? draftBlock(architecture ? draft.firstTitle || labels.first : labels.first,draft.firstText,draft.firstWork,architecture?'wk-remedy':'wk-earlier') : block(draft.firstTitle || labels.first,architecture?'Recommended':'Replace',draft.firstText || 'Enter the recommendation or current wording.',architecture?'wk-remedy':'wk-earlier'),
        !deciding ? draftBlock(architecture ? draft.secondTitle || labels.second : 'Proposed wording',draft.secondText,draft.secondWork,architecture?'wk-alternative':'wk-wording') : block(draft.secondTitle || labels.second,architecture?'Alternative':'Proposed wording',draft.secondText || 'Enter the alternative or proposed wording.',architecture?'wk-alternative':'wk-wording')),
      h('div',{class:'wk-review-note'},h('span',{class:'wk-eyebrow'},!deciding && architecture?'Decision owner':labels.note),
        deciding || architecture ? h('h3',null,draft.owner || labels.owner) : null,architecture && deciding && draft.owner.trim() ? h('span',{class:'wk-badge wk-pending'},'Decision pending') : null,
        !architecture && deciding && draft.openIssue.trim() ? h('span',{class:'wk-badge wk-pending'},draft.openIssue.trim()+' open') : null,
        !deciding && architecture ? null : h('p',null,draft.rationale || (architecture?'A recommendation needs a decision from the owner.':'Cite the governing text and describe what the tested case covered.'))),
      h('div',{class:'wk-review-controls'},options.action,options.status ? h('span',{class:'wk-badge wk-review-status'},options.status) : null,options.editor),options.feedback);
  }
  function ConversationMessage(role:'user'|'assistant', text:string, agent:string) {
    return h('article',{class:role==='user'?'wk-chat-message wk-chat-user':'wk-chat-message'},h('strong',null,role==='user'?'You':agent+' · agent statement'),h('p',role==='assistant'?{role:'log','aria-label':'Agent reply'}:null,...(role==='assistant'?digestText(h,text):[text])));
  }
  return {Review,ConversationMessage};
}
