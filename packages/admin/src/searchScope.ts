// SPDX-License-Identifier: Apache-2.0
import { isCatalogId, isDigest } from './operations';

type Rec = Record<string, unknown>;
const rec = (value: unknown): Rec => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Rec : {};
const label = (value: unknown): string => typeof value === 'string' ? value : '';

export function searchBody(value: unknown): Rec {
  const outer = rec(value), result = outer.status === 'tool_result' ? rec(outer.result) : outer;
  if (Object.keys(rec(result.structuredContent)).length) return rec(result.structuredContent);
  const content = Array.isArray(result.content) ? result.content.map(rec) : [];
  const text = content.find(part => part.type === 'text' && typeof part.text === 'string');
  if (text) { try { return rec(JSON.parse(String(text.text))); } catch { /* Full original result is retained below. */ } }
  return result;
}

/** Exact owning canonical scope locations, never a scan of arbitrary evidence. */
export interface ReturnedScopeBinding {scopeIdentity:string;catalogRevision:number;indexIds:readonly string[];projectIds:readonly string[]}
const nativeIds = (value:unknown,prefix:'idx_'|'prj_'):value is string[] => Array.isArray(value)&&value.length>0&&value.length<=32&&value.every(id=>typeof id==='string'&&isCatalogId(prefix,id))&&new Set(value).size===value.length;
export const sameIds=(left:unknown,right:readonly string[],prefix:'idx_'|'prj_')=>nativeIds(left,prefix)&&left.length===right.length&&left.every(id=>right.includes(id));
export function returnedSearchScopeMatches(original: unknown, expected: ReturnedScopeBinding, restored=false): boolean {
  if (!isDigest(expected.scopeIdentity)||!Number.isSafeInteger(expected.catalogRevision)||!nativeIds([...expected.indexIds],'idx_')||!nativeIds([...expected.projectIds],'prj_')) return false;
  const sourceMatches=(value:unknown)=>{const source=rec(value);return source.owner==='admin'&&source.scope_identity===expected.scopeIdentity&&source.catalog_revision===expected.catalogRevision;};
  const observationMatches=(value:unknown,ids:readonly string[])=>{const observation=rec(value);return sourceMatches(observation.selection)&&Array.isArray(observation.members)&&sameIds(observation.members.map(member=>rec(member).index_id),ids,'idx_');};
  const value=searchBody(original);
  if(value.schema!=='airk.combined-read/1')return observationMatches(value.scope_observation,expected.indexIds);
  const selected=rec(value.selection),vector=rec(value.publication_vector);
  // SelectedScopeObservation.selection is the A2 source; vector.authority is
  // the distinct native combined-selection-authority digest, never that selection.
  if(!sourceMatches(selected.selection)
    ||!sameIds(selected.index_ids,expected.indexIds,'idx_')||!sameIds(selected.project_ids,expected.projectIds,'prj_')
    ||!Array.isArray(value.members)||!sameIds(value.members.map(member=>rec(member).index_id),expected.indexIds,'idx_')
    ||!isDigest(label(vector.authority))||!Array.isArray(vector.members)||!sameIds(vector.members.map(member=>rec(member).index_id),expected.indexIds,'idx_'))return false;
  if(Object.hasOwn(value,'scope_observation')&&!observationMatches(value.scope_observation,expected.indexIds))return false;
  return value.members.every(raw=>{const member=rec(raw),body=searchBody(member.result);
    if(Object.hasOwn(body,'scope_observation'))return observationMatches(body.scope_observation,[String(member.index_id)]);
    return !restored||member.outcome!=='complete'||member.is_error===true;
  });
}
export interface ScopedReadObservation {raw:Rec;logical:Rec;request:unknown;scopeIdentity:string}
export interface ScopedReadCapture {readonly indexIds:readonly string[];readonly backingBinding?:string;checkCurrent():void;read(tool:string,args:Rec):Promise<ScopedReadObservation>}
