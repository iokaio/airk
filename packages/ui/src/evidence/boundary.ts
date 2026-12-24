// SPDX-License-Identifier: Apache-2.0
// What the views accept from a host. A reply that breaks these rules is not
// shown, so no odd path reaches a preview, the clipboard or an editor.
import { sameFile, type Source } from './locator';
import { isRecord } from './state';
import type { EvidenceOperation, EvidenceReadReply, LocationTreeReply, ReadContext, ReadInput, ReadOutput } from './wire';

/** The service's rule for a path inside a source root: relative, with `/`, and without a step upwards. */
export const relativePath = (path: string): boolean => path === '' || path.length <= 4_096 && !/[\\:\0]/.test(path)
  && path.split('/').every(part => part !== '' && part !== '.' && part !== '..');
/** The same for a path that a request can carry: `.` or `@alias` for a root. */
const spelledPath = (path: string): boolean => path === '.' || relativePath(path.replace(/^@/, ''));

function soundLocations(value: unknown): boolean {
  if (Array.isArray(value)) return value.every(soundLocations);
  if (!isRecord(value)) return true;
  if ('source_root_id' in value) {
    return typeof value.index_id === 'string' && typeof value.source_root_id === 'string' && typeof value.path === 'string' && relativePath(value.path);
  }
  return Object.values(value).every(soundLocations);
}
const soundContext = (context: unknown): boolean => isRecord(context) && typeof context.scope === 'string' && Array.isArray(context.publications);
const soundStatus = (status: unknown): boolean => isRecord(status) && Array.isArray(status.members) && isRecord(status.selection) && Array.isArray(status.selection.include);

export function soundReply(reply: EvidenceReadReply, operation: EvidenceOperation): boolean {
  const { status, context, result } = reply as Partial<EvidenceReadReply>;
  if (!soundStatus(status) || !soundContext(context) || !result || result.op !== operation.op || !isRecord(result.output) || !soundLocations([status, result])) return false;
  switch (result.op) {
    case 'search': return Array.isArray(result.output.results) && result.output.results.every(row => typeof row.path === 'string' && spelledPath(row.path));
    case 'overview': return Array.isArray(result.output.claims) && Array.isArray(result.output.sections);
    case 'map': return Array.isArray(result.output.relationships);
    default: return true;
  }
}
export const soundTree = (reply: LocationTreeReply): boolean => soundStatus(reply.status) && Array.isArray(reply.rows) && soundLocations([reply.status, reply.rows])
  && reply.rows.every(row => typeof row.path === 'string' && spelledPath(row.path));

export function sameContext(a: ReadContext, b: ReadContext): boolean {
  const own = ({ scope, publications }: ReadContext) => JSON.stringify([scope, publications.map(item => JSON.stringify([item.index_id, item.revision])).sort()]);
  return own(a) === own(b);
}
/**
 * True when a preview answers for this very file at this revision. The request names every folder of the search. The
 * service reads one folder and names it, so each folder that it names must be as it was sent.
 */
export function answersFor(output: ReadOutput, reply: EvidenceReadReply, sent: ReadContext, input: ReadInput, source: Source): boolean {
  const { scope, publications } = reply.context, was = new Map(sent.publications.map(item => [item.index_id, item.revision]));
  if (scope !== sent.scope || !publications.every(item => was.get(item.index_id) === item.revision)) return false;
  if (!publications.some(item => item.index_id === source.at.index_id && item.revision === source.revision)) return false;
  return output.kind === 'code' ? sameFile(output.at, source.at) && output.citation.revision === source.revision
    : output.path === input.path && output.revision === source.revision;
}
