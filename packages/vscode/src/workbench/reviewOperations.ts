// SPDX-License-Identifier: Apache-2.0
import type { CaseSelection, CaseWitness, DispositionEvidence, ProjectDispositionOutcome, ProjectDispositionRequest, WindowSelection } from '../generated/i2';
import type { ContextDraft } from './contracts';
import { confirmedDisposition, dispositionLabels } from './searchProjection';
import type { CaseInputs, ReviewMessage, ReviewProject } from './reviewIntents';

export interface ReviewContext {project: ReviewProject; selection: WindowSelection; items: readonly ContextDraft[];
    /** AIRK has not confirmed that this window can still read the items. */
    unconfirmed?: boolean}
type NativeAction = ProjectDispositionRequest['request'];
type Witness = {run:string; index:string; receipt:CaseWitness; qualified?:string};

/** A retired scope can acknowledge its write without reopening any cited evidence. */
export function retiredReviewWrite(reply: ProjectDispositionOutcome): ProjectDispositionOutcome {
    if (reply.status === 'saved') {
        return { ...reply, capture: null, evidence: [], evidence_omitted: reply.evidence_omitted || reply.evidence.length > 0 };
    }
    if (reply.status === 'case_accepted') return { ...reply, evidence: { ...reply.evidence, locator: null } };
    return reply;
}

export class ScopedReviewOperations {
    private witness?: Witness;
    private summary?: {id:string; index:string; details:Set<string>; case:boolean};
    private binding?: string;
    private saving?: symbol;
    private generation = 0;

    constructor(private readonly port: {
        current(project: string): ReviewContext | undefined;
        confirm(title:string, detail:string): PromiseLike<boolean>;
        call(project:string, request:ProjectDispositionRequest): Promise<ProjectDispositionOutcome>;
    }) {}

    hasPendingWrite(): boolean { return this.saving !== undefined; }
    clear(): void { this.generation++; this.witness=undefined; this.summary=undefined; this.binding=undefined; }

    private context(message: ReviewMessage): ReviewContext {
        const context = this.port.current(message.project);
        if (!context || context.project.binding !== message.scope || !context.selection.project_ids.includes(message.project)
            || !context.selection.index_ids.includes(message.index) || !context.project.members.some(member=>member.id===message.index)) {
            throw Error('The selected project or index changed. Reopen the review.');
        }
        return context;
    }

    private citation(context:ReviewContext, id:string): DispositionEvidence {
        if (context.unconfirmed) throw Error('AIRK has not confirmed that this window can still read the selected evidence. Open Context and check again.');
        const items=context.items.filter(item=>item.nativeId===id && !item.removed);
        const item=items[0], origin=item?.origin;
        if (items.length!==1 || !origin || !('index_id' in origin) || !origin.project_ids.includes(context.project.id)
            || !context.selection.index_ids.includes(origin.index_id) || item.revision!==origin.publication.token
            || !context.project.members.some(member=>member.id===origin.index_id && member.roots.some(root=>root.id===origin.source_root_id))) {
            throw Error('The selected citation is no longer in the live project context.');
        }
        return {id,excerpt:item.text,locator:{index_id:origin.index_id,source_root_id:origin.source_root_id,source_relative_path:origin.source_relative_path,
            publication:origin.publication.token,lines:item.lines,content_sha256:item.sourceHash??null}};
    }

    private checkedCase(message:ReviewMessage, context:ReviewContext, run:string, inputs:CaseInputs): CaseSelection {
        const witness=this.witness;
        if (!witness || witness.run!==run || witness.index!==message.index) throw Error('Inspect this witnessed run before checking its inputs.');
        const {locator}=this.citation(context,inputs.source);
        if (locator.index_id!==message.index) throw Error('Select a fixture from the recording index.');
        return {project_id:message.project, format:'manuscript_docx', build:{...witness.receipt.build,artifact_sha256:inputs.build},
            fixture:{...locator,publication:witness.receipt.fixture.publication,lines:null,content_sha256:inputs.fixture}, assertions:[
                {expect:'present',literal_sha256:inputs.present},{expect:'absent',literal_sha256:inputs.absent},
            ]};
    }

    private action(message:ReviewMessage, context:ReviewContext): NativeAction {
        const intent=message.intent;
        switch (intent.action) {
            case 'save': return {action:'save',disposition:intent.disposition,author:intent.author,text:intent.text,
                evidence:intent.items.map(id=>this.citation(context,id))};
            case 'reopen': case 'reopen_case': return {action:intent.action};
            case 'read_detail': case 'read_case_detail': case 'open_source': {
                const prior=this.summary;
                if (!prior || prior.id!==message.id || prior.index!==message.index || !prior.details.has(intent.record)
                    || prior.case!==(intent.action==='read_case_detail')) throw Error('Reopen the saved record before reading its details.');
                if (intent.action === 'open_source' && intent.record === message.id) throw Error('Choose a source citation.');
                return {action:intent.action === 'open_source' ? 'read_detail' : intent.action, record_id:intent.record};
            }
            case 'read_case_run':
                if (message.id!==intent.run) throw Error('The run address changed.');
                return {action:intent.action,run_id:intent.run};
            case 'qualify_case': case 'accept_case': {
                const selection=this.checkedCase(message,context,intent.run,intent.inputs);
                if (intent.action==='qualify_case') {
                    if (message.id!==intent.run) throw Error('The run address changed.');
                    return {action:intent.action,run_id:intent.run,case:selection};
                }
                if (this.witness?.qualified!==JSON.stringify(selection)) throw Error('Check these exact case inputs before accepting.');
                return {action:intent.action,run_id:intent.run,case:selection,author:intent.author,text:intent.text};
            }
        }
    }

    async perform(message:ReviewMessage): Promise<ProjectDispositionOutcome> {
        if (this.saving && ['save', 'accept_case', 'reopen', 'reopen_case'].includes(message.intent.action)) {
            throw Error('A review save is awaiting confirmation. Check Records when it finishes.');
        }
        const original=this.context(message);
        const key=JSON.stringify([message.scope,message.project,original.selection]);
        if (this.binding!==key) { this.clear(); this.binding=key; }
        const epoch=this.generation;
        const current=()=>{
            const context=this.context(message);
            if (epoch!==this.generation || JSON.stringify([message.scope,message.project,context.selection])!==key) throw Error('The review scope changed.');
            return context;
        };
        const action=this.action(message,original);
        const request={selection:original.selection,index_id:message.index,id:message.id,request:action};
        let saving:symbol|undefined;
        try {
            if (action.action==='save' || action.action==='accept_case') {
                this.saving=saving=Symbol();
                const member=original.project.members.find(row=>row.id===message.index)!;
                const title=action.action==='save'?'Save this review in '+member.name+'?':'Accept this witnessed case in '+member.name+'?';
                const references=action.action==='save'?action.evidence.map(item=>item.locator.source_relative_path):[action.case.fixture.source_relative_path];
                const decision=action.action==='save' ? dispositionLabels[action.disposition] : 'Accept the selected test run';
                const detail=[original.project.name,decision,'Author · '+action.author,action.text,...references].join('\n');
                if (!await this.port.confirm(title, detail)) throw Error('Save cancelled.');
            }
            if (JSON.stringify(this.action(message,current()))!==JSON.stringify(action)) throw Error('The evidence changed. Review it again.');
            const witnessedCase = this.witness?.receipt.case_id;
            const result=await this.port.call(message.project,request);
            const reply=confirmedDisposition(message.project,request,result);
            if (reply.status==='case_accepted' && reply.case_id!==witnessedCase) throw Error('The service returned a different case receipt.');
            try { current(); }
            catch (error) {
                if (saving) return retiredReviewWrite(reply);
                throw error;
            }
            if (action.action==='read_case_run') {
                this.witness=reply.status==='case_run_detail' ? {run:reply.run_id,index:message.index,receipt:reply.receipt} : undefined;
            } else if (action.action==='qualify_case' && this.witness?.run===action.run_id && this.witness.index===message.index) {
                this.witness.qualified=reply.status==='case_qualified' && reply.case_id===this.witness.receipt.case_id ? JSON.stringify(action.case) : undefined;
            } else if (action.action==='reopen' || action.action==='reopen_case') {
                this.summary=reply.status==='found' ? {id:reply.id,index:message.index,case:false,
                    details:new Set([reply.id,...reply.citations.filter(c=>c.status==='available').map(c=>c.id)])} :
                    reply.status==='case_found' ? {id:reply.id,index:message.index,case:true,details:new Set([reply.id,reply.evidence_id])} : undefined;
            }
            return reply;
        } finally {
            if (saving && this.saving===saving) this.saving=undefined;
        }
    }
}
