// SPDX-License-Identifier: Apache-2.0
import { readResultBody, WORKBENCH_MAX_STEP_REPORTS } from './nativeMetadataCodec';

export type Value = Record<string, unknown>;

export const object = (v: unknown): Value => v && typeof v === 'object' && !Array.isArray(v) ? v as Value : {};

const stepReports=(envelope:Value):unknown[]=>Array.isArray(envelope.steps)?envelope.steps.slice(0,WORKBENCH_MAX_STEP_REPORTS):[];

export function evidenceRows(envelope:Value):Value[] {
    if(envelope.schema!=='airk.combined-read/1' && Array.isArray(envelope.evidence))return envelope.evidence.map(object);
    const pointer=(root:Value,path:unknown):unknown=>{
        if(typeof path!=='string'||path.length>4096||!path.startsWith('/'))return;
        let value:unknown=root;
        for(const escaped of path.slice(1).split('/')){
            if(/~[^01]|~$/.test(escaped))return;
            const key=escaped.replaceAll('~1','/').replaceAll('~0','~'),row=object(value);
            if(Array.isArray(value)){if(!/^(0|[1-9][0-9]*)$/.test(key)||Number(key)>=value.length)return;value=value[Number(key)];}
            else {if(!Object.hasOwn(row,key))return;value=row[key];}
        }
        return value;
    };
    const combined=(value:Value,step:string):Value[]=>{
        if(value.schema!=='airk.combined-read/1'||!Array.isArray(value.ranking)||value.ranking.length>100)return [];
        return value.ranking.flatMap(raw=>{
            const rank=object(raw),selected=pointer(value,rank.result_pointer),row=typeof selected==='string'?{path:selected}:object(selected),origin=object(rank.origin);
            const memberPath=typeof rank.result_pointer==='string'?/^\/members\/(0|[1-9][0-9]*)\/result(?:\/structuredContent)?(?:\/|$)/.exec(rank.result_pointer):undefined;
            const member=memberPath&&Array.isArray(value.members)?object(value.members[Number(memberPath[1])]):undefined;
            if(!member||member.index_id!==rank.index_id||member.outcome!=='complete'
                || !(typeof selected==='string' || selected && typeof selected==='object' && !Array.isArray(selected)))return [];
            if(typeof origin.index_id!=='string'||!/^idx_[0-9a-f]{32}$/.test(origin.index_id)||origin.index_id!==rank.index_id
                ||!Array.isArray(origin.project_ids)||origin.project_ids.length>32
                ||origin.project_ids.some(id=>typeof id!=='string'||!/^prj_[0-9a-f]{32}$/.test(id)))return [];
            return [{...row,step,origin,publication:object(origin.publication).token,result_pointer:rank.result_pointer}];
        });
    };
    if(envelope.schema==='airk.combined-read/1')return combined(envelope,'');
    return stepReports(envelope).flatMap(raw=>{const step=object(raw);return combined(object(step.result),String(step.id??''));});
}

export function combinedReadDetails(envelope:Value):Array<{step:string;result:Value}> {
    const verification=readResultBody(envelope.member_verification),checks=['airk.combined-verification/1','airk.combined-read/1'].includes(String(verification.schema))?[{step:'Returned-source verification',result:verification}]:[];
    if(envelope.schema==='airk.combined-read/1')return [{step:'',result:envelope},...checks];
    return [...stepReports(envelope).flatMap(raw=>{const step=object(raw),result=readResultBody(step.result);return result.schema==='airk.combined-read/1'?[{step:String(step.id??''),result}]:[];}),...checks];
}

export function canonical(value: unknown): string {
    const sorted = (v: unknown): unknown => Array.isArray(v) ? v.map(sorted) : v && typeof v === 'object'
        ? Object.fromEntries(Object.entries(v).sort(([a],[b]) => a<b?-1:a>b?1:0).map(([k,item]) => [k,sorted(item)])) : v;
    return JSON.stringify(sorted(value),null,2);
}
