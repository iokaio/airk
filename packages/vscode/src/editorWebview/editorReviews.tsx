// SPDX-License-Identifier: Apache-2.0
import { Fragment, h, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import type { ProjectDispositionRequest, ProjectDispositionOutcome } from '../../../contracts-gen/i3';
import { createCaseReview } from '../../../ui/src/workbench/caseScreen';
import { browserId, type ContextItem } from '../../../ui/src/workbench/composeDraft';
import { createProjectDispositions } from '../../../ui/src/workbench/dispositionScreen';
import { createEditorialReview } from '../../../ui/src/workbench/editorialScreen';
import { reviewLabels, type ReviewFlow, type ReviewStep } from '../../../ui/src/workbench/editorialReview';
import { reviewPresentation, type ReviewHost } from '../../../ui/src/workbench/reviewHost';
import { createRunEvidenceReview } from '../../../ui/src/workbench/runEvidenceScreen';
import { reportRoot, runLabels, type RunFlow, type TurnReport } from '../../../ui/src/workbench/runReview';
import { recordScope, type RecordRead, type KnownSpace } from '../../../admin/src/recordReads';
import { RecordedActivity, readRecordedTrail, type RecordedSession } from '../../../admin/src/RecordedActivity';
import type { ComposerState } from '../workbench/contracts';
import type { ReviewIntent, ReviewListMessage, ReviewListResult, ReviewMessage, ReviewProject } from '../workbench/reviewIntents';

export type ReviewView = {page:'editorial';flow:ReviewFlow;step:ReviewStep} | {page:'run';flow:RunFlow} | {page:'case'} | {page:'records'};
export function reviewKey(view: ReviewView) {
    return view.page === 'run' || view.page === 'editorial' ? view.flow : view.page;
}
export function reviewTitle(view: ReviewView) {
    if (view.page==='editorial') return reviewLabels(view.flow,view.step);
    if (view.page==='run') return runLabels[view.flow];
    return view.page==='case' ? {page:'Reopen the receipt and sign off the tested case',subtitle:'Open the witnessed output and record a decision for this build and fixture.'}
        : {page:'Review decisions',subtitle:'Save or reopen a decision and inspect its evidence.'};
}

/** The reply of the last turn, when it is complete and about the folders of this project. It is what the agent says, not what AIRK observed. */
export function agentReport({ turn, transcript, submission, earlierScope }: ComposerState, project: ReviewProject): TurnReport | undefined {
    if (!submission || earlierScope || turn?.phase !== 'terminal' || turn.terminal_kind !== 'completed' || !transcript?.text || transcript.gap
        || submission.preview.request?.skill?.name === 'Help chat') return;
    const { id, workingDirectory } = submission.client;
    return { scope: project.binding, click: turn.receipt.click_id, text: transcript.text, agent: id, root: reportRoot(project.members, workingDirectory) };
}

type Send=(message:ReviewMessage | ReviewListMessage)=>void;
function intentFor(req:ProjectDispositionRequest['request'],items:readonly ContextItem[]): ReviewIntent {
    switch(req.action) {
        case 'save': return {action:req.action,author:req.author,text:req.text,disposition:req.disposition,items:req.evidence.map(item=>item.id)};
        case 'read_case_run': return {action:req.action,run:req.run_id};
        case 'reopen': case 'reopen_case': return {action:req.action};
        case 'read_detail': case 'read_case_detail': return {action:req.action,record:req.record_id};
        case 'qualify_case': case 'accept_case': {
            const locator=req.case.fixture;
            const item=items.find(item=>{
                const origin=item.evidence.origin;
                return !item.evidence.removed && 'index_id' in origin && origin.index_id===locator.index_id
                    && origin.source_root_id===locator.source_root_id && origin.source_relative_path===locator.source_relative_path
                    && origin.publication.token===locator.publication;
            });
            const [first,last]=req.case.assertions;
            if (!item || !locator.content_sha256 || first?.expect!=='present' || last?.expect!=='absent') throw Error('Select the indexed fixture and both assertions.');
            const inputs={source:item.evidence.id,build:req.case.build.artifact_sha256,fixture:locator.content_sha256,
                present:first.literal_sha256,absent:last.literal_sha256};
            return req.action==='accept_case' ? {action:req.action,run:req.run_id,inputs,author:req.author,text:req.text}
                : {action:req.action,run:req.run_id,inputs};
        }
    }
}

const element=(tag:string,props:Record<string,unknown>|null,...children:ComponentChildren[])=>h(tag,props,...children);
export function editorReviewHost(project: ReviewProject | (() => ReviewProject), items:()=>readonly ContextItem[],
    send: (message: Parameters<Send>[0] | { type: 'management.open'; screen: 'records' }) => void,
    reviewWork?: ReviewHost<JSX.Element, ReviewProject>['reviewWork']) {
    const selected = () => typeof project === 'function' ? project() : project;
    const pending=new Map<string,{resolve(value:ProjectDispositionOutcome):void;reject(reason:Error):void;timer?:number;scope:string}>();
    const lists = new Map<string, { resolve(value: ReviewListResult): void; reject(reason: Error): void }>();
    const listeners=new Set<()=>void>();
    const call = (index: string, id: string, intent: ReviewIntent) => {
        const ticket = browserId();
        return new Promise<ProjectDispositionOutcome>((resolve, reject) => {
            const timedOut = () => {
                pending.delete(ticket);
                reject(Error('AIRK did not return the review result.'));
            };
            const { binding: scope, id: project } = selected();
            // A person confirms a save in VS Code's own dialog. The extension limits the rest of the work and always replies.
            const waitsForPerson = intent.action === 'save' || intent.action === 'accept_case';
            const timer = waitsForPerson ? undefined : window.setTimeout(timedOut, 35000);
            pending.set(ticket, {resolve, reject, timer, scope});
            send({type:'review.call', ticket, scope, project, index, id, intent});
        });
    };
    const host:ReviewHost<JSX.Element,ReviewProject>={
        h:element, fragment:(...children)=>h(Fragment,null,...children), component:(view,props)=>h(view,props),
        hooks:{useState,useRef,useLayoutEffect},workbench:reviewPresentation<JSX.Element>(element),
        admission: recordScope, composerIndexes:project=>project.members,
        projectSelection:(project,indexes)=>({namespace:project.namespace,expected_catalog_revision:project.revision,project_ids:[project.id],index_ids:indexes}),
        verifyReviewWrites: true, reviewWork,
        onSessionChange:listener=>{listeners.add(listener);return ()=>listeners.delete(listener);},
        projectDisposition:(id,request)=>{
            if (id!==selected().id) throw Error('The project changed.');
            return call(request.index_id, request.id, intentFor(request.request, items()));
        },
        openRecordSettings: () => send({ type: 'management.open', screen: 'records' }),
        openCitation: async (index, note, citation) => { await call(index, note, {action:'open_source', record:citation}); },
    };
    const list = (index: string, cursor?: string) => new Promise<ReviewListResult>((resolve, reject) => {
        const ticket = browserId();
        lists.set(ticket, { resolve, reject });
        const { binding: scope, id: project } = selected();
        send({ type: 'review.list', ticket, scope, project, index, ...(cursor && { cursor }) });
    });
    function receive(event:MessageEvent) {
        const row=event.data;
        if (row?.type === 'review.list.result' && row.scope === selected().binding) {
            const pendingList = lists.get(row.ticket);
            if (!pendingList) return;
            lists.delete(row.ticket);
            if (typeof row.error === 'string') pendingList.reject(Error(row.error));
            else pendingList.resolve(row.result);
            return;
        }
        if (row?.type!=='review.result') return;
        const call=pending.get(row.ticket);
        if (!call || row.scope !== call.scope) return;
        pending.delete(row.ticket);
        window.clearTimeout(call.timer);
        if (typeof row.error === 'string') call.reject(Object.assign(Error(row.error), { noSave: row.noSave === true }));
        else call.resolve(row.result);
    }
    return {editorial:createEditorialReview(host),run:createRunEvidenceReview(host),case:createCaseReview(host),records:createProjectDispositions(host), list, call,
        listen:()=>{window.addEventListener('message',receive);return ()=>{
            window.removeEventListener('message',receive);
            for (const call of pending.values()) {
                window.clearTimeout(call.timer);
                call.reject(Error('The review closed.'));
            }
            pending.clear();
            for (const request of lists.values()) request.reject(Error('The review closed.'));
            lists.clear();
            for (const listener of listeners) listener();
            listeners.clear();
        };}};
}

export function EditorReview(props:{view:ReviewView; project:ReviewProject; items:readonly ContextItem[];
    send: Parameters<typeof editorReviewHost>[2]; search():void;
    owner(name:string):void; activity(value:JSX.Element|undefined):void; next():void;
    add(item:ContextItem):boolean; update(item:ContextItem):void; report?:TurnReport;
    openRecord?(id: string): void; findDecisions?(): void; onSaved?(): void; visible?: boolean; offline?: boolean; witness?: { project: KnownSpace; read: RecordRead };
    reviewWork?: ReviewHost<JSX.Element, ReviewProject>['reviewWork'] }) {
    const items=useRef(props.items); items.current=props.items;
    const selected = useRef(props.project); selected.current = props.project;
    const views=useMemo(()=>editorReviewHost(()=>selected.current,()=>items.current,props.send,props.reviewWork),[props.project.id]);
    useLayoutEffect(views.listen,[views]);
    const [session, setSession] = useState<RecordedSession & { admission: string }>();
    const [visited, retainSession] = useState<RecordedSession[]>([]);
    const admission = recordScope(props.project);
    const sessionKey = (row: RecordedSession) => row.index + '/' + row.id;
    function selectSession(next: RecordedSession) {
        setSession({ ...next, admission });
        retainSession(previous => previous.some(row => sessionKey(row) === sessionKey(next)) ? previous : [...previous, next]);
    }
    const common={project:props.project,items:props.items,search:props.search,add:props.add,update:props.update,openRecord:props.openRecord};
    if (props.view.page==='editorial') return h(views.editorial,{...common,flow:props.view.flow,step:props.view.step,next:props.next,ownerChanged:props.owner});
    if (props.view.page==='run') return h(views.run,{...common,flow:props.view.flow,report:props.report});
    if (props.view.page === 'case') {
        const witness = props.witness;
        if (!witness) return null;
        return <>
            {props.findDecisions && <button type="button" onClick={props.findDecisions}>Find saved decisions</button>}
            <RecordedActivity project={witness.project} readTool={witness.read} chooseSession={selectSession} visible={props.visible} paused={props.offline}/>
            {visited.map(row => {
                const active = !!props.visible && !!session && sessionKey(session) === sessionKey(row);
                const admitted = session?.admission === admission
                    && props.project.members.some(member => member.id === row.index && member.roots.length);
                return <div key={sessionKey(row)} hidden={!active}>
                    {h(views.case, { ...common, active, report: props.activity,
                        witnessedRuns: { index: row.index, session: row.id, admitted, async read(binding, cursor) {
                            if (!active || !admitted || props.offline || binding.project !== witness.project.id || binding.index !== row.index || binding.session !== row.id)
                                throw Error('Choose the current recorded session.');
                            const { trail } = await readRecordedTrail(witness.project, row, { kinds: ['case_witness'], cursor }, witness.read);
                            return trail.result;
                        } } })}
                </div>;
            })}
        </>;
    }
    return h(views.records,{project:props.project,items:props.items,newDecision:true,onSaved:props.onSaved});
}
