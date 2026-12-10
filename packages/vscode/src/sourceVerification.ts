// SPDX-License-Identifier: Apache-2.0
export {readResultBody} from './nativeMetadataCodec';
/** Dated native observations remain inert evidence; viewing/exporting never checks a file. */
import { object, type Value } from './evidenceRows';

export function nativeVerification(raw:unknown):Value|undefined {
    const value=object(raw);
    return value.schema==='airk.saved-source-verification/1'&&value.method==='sha256-full-saved-source/1'
        &&Array.isArray(value.sources)&&value.sources.length<=256&&Array.isArray(value.references)&&value.references.length<=4096
        &&Array.isArray(value.origins)&&value.origins.length<=32?value:undefined;
}
export function verificationLabel(raw:unknown):string {
    const value=nativeVerification(raw);
    if(!value)return 'Saved-source verification unavailable.';
    const counts=object(value.counts),sources=Array.isArray(value.sources)?value.sources.map(object):[];
    const at=value.observed_to_unix_ms;
    const dated=Number.isSafeInteger(at)&&Number(at)>=0&&Number(at)<=8640000000000000&&Number.isSafeInteger(value.observed_from_unix_ms)&&Number(value.observed_from_unix_ms)>=0&&Number(value.observed_from_unix_ms)<=Number(at);
    const date=dated?new Date(Number(at)).toISOString():'unknown time';
    const references=Array.isArray(value.references)?value.references.map(object):[];
    const origins=Array.isArray(value.origins)?value.origins.map(object):[];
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
    if(validMatch)return `Saved sources verified at ${date}: ${matched} referenced source${matched===1?'':'s'} matched the indexed bytes.`;
    if(value.status==='not_applicable'&&counts.references===0&&counts.requested_sources===0&&references.length===0&&sources.length===0&&value.inventory_complete===true)return `No returned saved-source references to verify (${date}).`;
    return `Saved-source check at ${date}: ${matched} of ${total} referenced sources matched; verification incomplete.`;
}

/** Classify only a source bound to this exact native file-info result. No host bytes are read. */
export function nativeSavedSourceState(raw:unknown,expectedHash:string,publication:string|undefined):'matches_index'|'changed_since_index'|'missing'|'unchecked'{
    const info=object(raw),location=object(info.source),receipt=nativeVerification(info.source_verification);
    if(!receipt||!publication||info.content_hash!==expectedHash||!/^[0-9a-f]{64}$/.test(expectedHash)||typeof location.root!=='string'||typeof location.relative_path!=='string')return 'unchecked';
    const origins=(receipt.origins as unknown[]).map(object),sources=(receipt.sources as unknown[]).map(object);
    const targets=sources.filter(source=>source.expected_hash===expectedHash&&source.original_root===location.root&&source.source_relative_path===location.relative_path
        &&origins.some(origin=>origin.id===source.origin_id&&origin.publication===publication));
    if(targets.length!==1)return 'unchecked';
    const target=targets[0];
    if(target.state==='matched'&&verificationLabel(receipt).startsWith('Saved sources verified at '))return 'matches_index';
    if(target.state==='mismatch')return 'changed_since_index';
    return target.state==='missing'?'missing':'unchecked';
}
