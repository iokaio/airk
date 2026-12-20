// SPDX-License-Identifier: Apache-2.0
// Interpret what AIRK reported about saved sources, without reading live source files.
type Fields = Record<string, unknown>;
const fields = (value: unknown): Fields =>
  value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Fields : {};

export function nativeVerification(raw:unknown):Fields|undefined {
    const value=fields(raw);
    return value.schema==='airk.saved-source-verification/1'&&value.method==='sha256-full-saved-source/1'
        &&Array.isArray(value.sources)&&value.sources.length<=256&&Array.isArray(value.references)&&value.references.length<=4096
        &&Array.isArray(value.origins)&&value.origins.length<=32?value:undefined;
}
export function savedSourceObservation(raw: unknown): { state: 'verified' | 'incomplete' | 'not_checked' | 'unavailable'; label: string } {
    const value=nativeVerification(raw);
    if(!value)return { state: 'unavailable', label: 'Saved-source verification unavailable.' };
    const counts=fields(value.counts),sources=Array.isArray(value.sources)?value.sources.map(fields):[];
    const at=value.observed_to_unix_ms;
    const dated=Number.isSafeInteger(at)&&Number(at)>=0&&Number(at)<=8640000000000000&&Number.isSafeInteger(value.observed_from_unix_ms)&&Number(value.observed_from_unix_ms)>=0&&Number(value.observed_from_unix_ms)<=Number(at);
    const date=dated?new Date(Number(at)).toISOString():'unknown time';
    const references=Array.isArray(value.references)?value.references.map(fields):[];
    const origins=Array.isArray(value.origins)?value.origins.map(fields):[];
    const referenceIds=new Set(references.map(reference=>reference.id));
    const matched=Number.isSafeInteger(counts.matched_sources)&&Number(counts.matched_sources)>=0?Number(counts.matched_sources):0;
    const total=Number.isSafeInteger(counts.requested_sources)&&Number(counts.requested_sources)>=0?String(counts.requested_sources):'unknown';
    const validMatch=dated&&value.status==='verified'&&value.requirements_satisfied===true&&value.inventory_complete===true
        &&value.all_references_accounted===true&&value.source_rows_omitted===0&&value.publication_fence==='current'
        &&matched>0&&matched===sources.length&&matched===counts.requested_sources&&counts.unchecked_sources===0&&counts.checked_sources===matched&&counts.mismatched_sources===0
        &&counts.references===references.length&&referenceIds.size===references.length&&new Set(sources.map(source=>source.id)).size===sources.length
        &&references.every(reference=>sources.some(source=>source.id===reference.source_id&&Array.isArray(source.reference_ids)&&source.reference_ids.includes(reference.id)))
        &&new Set(origins.map(origin=>origin.id)).size===origins.length
        &&sources.every(source=>source.state==='matched'&&origins.some(origin=>origin.id===source.origin_id&&typeof origin.publication==='string'&&origin.publication.startsWith('airk-r1:'))
            &&Number.isSafeInteger(source.observed_from_unix_ms)&&Number.isSafeInteger(source.observed_to_unix_ms)
            &&Number(source.observed_from_unix_ms)>=Number(value.observed_from_unix_ms)&&Number(source.observed_to_unix_ms)>=Number(source.observed_from_unix_ms)&&Number(source.observed_to_unix_ms)<=Number(at)
            &&typeof source.original_root==='string'&&/^(?:\/|[A-Za-z]:[\\/]|\\\\)/.test(source.original_root)
            &&typeof source.source_relative_path==='string'&&source.source_relative_path.length>0&&!/[\\:\u0000]/.test(source.source_relative_path)&&source.source_relative_path.split('/').every(part=>!['','.','..'].includes(part))
            &&typeof source.expected_hash==='string'&&/^[0-9a-f]{64}$/.test(source.expected_hash)&&source.expected_hash===source.observed_hash
            &&Array.isArray(source.reference_ids)&&source.reference_ids.length>0&&source.reference_ids.every(id=>referenceIds.has(id)));
    if(validMatch)return { state: 'verified', label: `Saved sources verified at ${date}: ${matched} referenced source${matched===1?'':'s'} matched the indexed bytes.` };
    if(value.status==='not_applicable'&&counts.references===0&&counts.requested_sources===0&&references.length===0&&sources.length===0&&value.inventory_complete===true)return { state: 'not_checked', label: `No returned saved-source references to verify (${date}).` };
    return { state: 'incomplete', label: `Saved-source check at ${date}: ${matched} of ${total} referenced sources matched; verification incomplete.` };
}

export type FreshnessState = 'current' | 'refreshing' | 'changes_detected' | 'unknown';
/** One folder's report of whether its index accounts for the saved files, and the check that it rests on. */
export interface FolderFreshness {
    readonly state: FreshnessState;
    readonly reason?: string;
    /** When AIRK made this observation. */
    readonly checkedAt?: number;
    /** When a complete scan last accounted for every saved file. */
    readonly lastFullCheckAt?: number;
}
const UNCONFIRMED: Readonly<Record<string, string>> = {
    never_indexed: 'the folder has not been indexed yet',
    unwatched: 'AIRK is not watching the folder for changes',
    polled: 'AIRK checks the folder from time to time instead of watching it',
    watch_gap: 'AIRK may have missed changes since its last full check',
    reconciliation_failed: 'the latest full check failed',
    reconciliation_interrupted: 'the latest full check did not finish',
    reconciliation_pending: 'a full check is still needed',
    paused: 'indexing is paused',
    evidence_unavailable: 'the service has no check that it can report',
};
const instant = (value: unknown): number | undefined =>
    Number.isSafeInteger(value) && Number(value) > 0 && Number(value) <= 8640000000000000 ? Number(value) : undefined;

/** A report without the date of its check cannot say that an index is up to date. */
export function folderFreshness(raw: unknown): FolderFreshness {
    const value=fields(raw),checkedAt=instant(value.checked_unix_ms),lastFullCheckAt=instant(value.last_reconciled_unix_ms);
    const state=value.state==='refreshing'||value.state==='changes_detected'||(value.state==='current'&&checkedAt!==undefined)?value.state:'unknown';
    return { state, ...(typeof value.reason==='string'&&Object.hasOwn(UNCONFIRMED,value.reason)?{ reason: value.reason }:{}),
        ...(checkedAt!==undefined?{ checkedAt }:{}), ...(lastFullCheckAt!==undefined?{ lastFullCheckAt }:{}) };
}

const when = (at: number): string => new Date(at).toLocaleString('en-US', { dateStyle: 'medium', timeStyle: 'short' });

/** The claim, when it was checked, and why it is not stronger. */
export function freshnessText(freshness: FolderFreshness): string {
    const checked=freshness.checkedAt===undefined?'':` (checked ${when(freshness.checkedAt)})`;
    if(freshness.state==='current')return `Up to date${checked}`;
    if(freshness.state==='refreshing')return `May be out of date${checked}: saved changes are being indexed`;
    if(freshness.state==='changes_detected')return `May be out of date${checked}: saved changes are waiting to be indexed`;
    const why=[freshness.reason===undefined?'':UNCONFIRMED[freshness.reason],
        freshness.lastFullCheckAt===undefined?'':`last full check ${when(freshness.lastFullCheckAt)}`].filter(Boolean).join('; ');
    return `Couldn’t confirm whether the index is up to date${checked}${why&&': '+why}`;
}
