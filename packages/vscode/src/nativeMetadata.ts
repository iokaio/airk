// SPDX-License-Identifier: Apache-2.0
/** Node API compatibility facade; all validation/materialization lives in the shared pure owner. */
import {NativeMetadataProjectionCacheBase} from './nativeMetadataCodec';
import {nativeMetadataOwner} from './nativeMetadataOwner';
export {NATIVE_HEADER_REFERENCE} from './nativeMetadataCodec';
export const nativeHeaderTemplateDigest=nativeMetadataOwner.nativeHeaderTemplateDigest;
export const hasNativeMetadataReferences=nativeMetadataOwner.hasNativeMetadataReferences;
export const materializeNativeMetadata=nativeMetadataOwner.materializeNativeMetadata;
/** The same restoration for an answer that a person waits for. The reason why it cannot be confirmed goes with the error, not into its words. */
export function confirmedNativeMetadata(payload:Parameters<typeof materializeNativeMetadata>[0]):ReturnType<typeof materializeNativeMetadata> {
    try{return materializeNativeMetadata(payload);}
    catch(error){throw new Error('AIRK gave an answer that this window could not confirm. Try again.',{cause:error});}
}
export class NativeMetadataProjectionCache extends NativeMetadataProjectionCacheBase {
    constructor(){super(nativeMetadataOwner);}
}
