// SPDX-License-Identifier: Apache-2.0
import type { Disposition, DispositionEvidence, ProjectDispositionOutcome, ProjectDispositionRequest, WindowScopeSelection } from '../../../contracts-gen/i3';
import { evidenceText, type ContextItem } from './composeDraft';

export const dispositionLabels: Record<Disposition, string> = {
  request_owner_approval: 'Save recommendation',
  offer_patch: 'Offer patch',
  hold_sign_off: 'Save hold decision',
  accept_wording: 'Accept wording',
};

/** Keep the native publication and source-relative identity of each selected passage. */
export function dispositionEvidence(items: readonly ContextItem[], selection: WindowScopeSelection): DispositionEvidence[] {
  const result: DispositionEvidence[] = [];
  for (const { evidence, sourceHash } of items) {
    if (evidence.removed) continue;
    const { origin } = evidence;
    if (!('index_id' in origin)) throw Error('A saved citation requires an indexed source. Remove the screen item or select its source.');
    if (!selection.index_ids.includes(origin.index_id) || !origin.project_ids.some(id => selection.project_ids.includes(id))) {
      throw Error('A selected passage belongs to a different scope. Select it again in this project.');
    }
    result.push({ id: evidence.id, excerpt: evidenceText(evidence), locator: {
      index_id: origin.index_id, source_root_id: origin.source_root_id, source_relative_path: origin.source_relative_path,
      publication: origin.publication.token, lines: evidence.lines, content_sha256: sourceHash ?? null,
    } });
  }
  return result;
}

export function dispositionMessage(code: string): string {
  switch (code) {
    case 'workbench_disposition_out_of_scope': return 'One or more citations are outside the current project. Review the selected evidence.';
    case 'workbench_disposition_snapshot_mismatch': return 'The selected citation differs from its recorded source.';
    case 'workbench_disposition_scope_changed': return 'The project scope changed. Reopen the record in the current scope.';
    case 'workbench_disposition_citation_missing': return 'The cited record or source is unavailable.';
    case 'workbench_disposition_citation_expired': return 'The cited record expired.';
    case 'multi_index_export_unavailable': return 'This item cites evidence in another index. Portable download is unavailable. Reopen it in its project to inspect the evidence.';
    default: return code;
  }
}

export function snapshotWarningText(warnings: readonly { status: string }[]): string {
  const changed = warnings.filter(warning => warning.status === 'changed').length;
  const unverified = warnings.length - changed;
  return [changed ? `${changed} ${changed === 1 ? 'source' : 'sources'} changed since this preview.` : '',
    unverified ? `Could not verify ${unverified} ${unverified === 1 ? 'source' : 'sources'}.` : ''].filter(Boolean).join(' ');
}

export function snapshotNotice(status: string | undefined | null): string | undefined {
  if (status === 'changed') return 'May be out of date';
  if (status === 'could_not_verify') return 'May be out of date · Could not verify';
  return undefined;
}

export const recordId = (value: unknown): value is string =>
  typeof value === 'string' && /^[0-9a-f]{32}$/.test(value) && value !== '0'.repeat(32);

/** Match the native outcome to the specific operation and its project, index and record. */
export function confirmedDisposition(project: string, request: ProjectDispositionRequest, reply: ProjectDispositionOutcome): ProjectDispositionOutcome {
  switch (reply?.status) {
    case 'missing':
    case 'expired':
      return reply;
    case 'recording_off':
      if (request.request.action === 'save' || request.request.action === 'accept_case') return reply;
      break;
    case 'found':
      if (reply.id === request.id && request.request.action === 'reopen') return reply;
      break;
    case 'saved':
      if (reply.id === request.id && request.request.action === 'save') return reply;
      break;
    case 'case_unavailable':
      if (['read_case_run','qualify_case','accept_case','reopen_case','read_case_detail'].includes(request.request.action)) return reply;
      break;
    case 'case_qualified':
      if (request.request.action === 'qualify_case' && reply.run_id === request.request.run_id) return reply;
      break;
    case 'case_accepted':
      if (request.request.action === 'accept_case' && reply.id === request.id && reply.run_id === request.request.run_id) return reply;
      break;
    case 'case_found':
      if (request.request.action === 'reopen_case' && reply.id === request.id && recordId(reply.evidence_id)) return reply;
      break;
    case 'case_run_detail':
      if (reply.receipt.project_id === project && reply.receipt.fixture.index_id === request.index_id && recordId(reply.run_id)
          && ((request.request.action === 'read_case_run' && reply.run_id === request.request.run_id)
          || (request.request.action === 'read_case_detail' && request.request.record_id !== request.id))) return reply;
      break;
    case 'note_detail':
      if (request.request.action === 'read_case_detail' && request.request.record_id === request.id && reply.id === request.id) return reply;
      if (request.request.action === 'read_detail' && reply.id === request.request.record_id) return reply;
      break;
    case 'evidence_detail':
      if (request.request.action === 'read_detail' && reply.id === request.request.record_id) return reply;
      break;
  }
  throw Error('The service did not confirm the requested record.');
}
