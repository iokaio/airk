// SPDX-License-Identifier: Apache-2.0
export {readResultBody} from './nativeMetadataCodec';
/** Dated native observations remain inert evidence; viewing/exporting never checks a file. */
import { object } from './evidenceRows';
import { nativeVerification, savedSourceObservation } from './savedSourceObservation';

export { nativeVerification };
export const verificationLabel = (raw: unknown): string => savedSourceObservation(raw).label;

/** Classify only a source bound to this exact native file-info result. No host bytes are read. */
export function nativeSavedSourceState(raw:unknown,expectedHash:string,publication:string|undefined):'matches_index'|'changed_since_index'|'missing'|'unchecked'{
    const info=object(raw),location=object(info.source),receipt=nativeVerification(info.source_verification);
    if(!receipt||!publication||info.content_hash!==expectedHash||!/^[0-9a-f]{64}$/.test(expectedHash)||typeof location.root!=='string'||typeof location.relative_path!=='string')return 'unchecked';
    const origins=(receipt.origins as unknown[]).map(object),sources=(receipt.sources as unknown[]).map(object);
    const targets=sources.filter(source=>source.expected_hash===expectedHash&&source.original_root===location.root&&source.source_relative_path===location.relative_path
        &&origins.some(origin=>origin.id===source.origin_id&&origin.publication===publication));
    if(targets.length!==1)return 'unchecked';
    const target=targets[0];
    if(target.state==='matched'&&savedSourceObservation(receipt).state==='verified')return 'matches_index';
    if(target.state==='mismatch')return 'changed_since_index';
    return target.state==='missing'?'missing':'unchecked';
}
