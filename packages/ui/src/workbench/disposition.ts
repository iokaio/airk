// SPDX-License-Identifier: Apache-2.0
import { presentError } from '../errorCatalog';
import type { Disposition, ProjectDispositionOutcome, ProjectDispositionRequest } from '../../../contracts-gen/i3';

export const dispositionLabels: Record<Disposition, string> = {
  request_owner_approval: 'Save recommendation',
  offer_patch: 'Offer patch',
  hold_sign_off: 'Save hold decision',
  accept_wording: 'Accept wording',
};

export function dispositionMessage(code: string): string {
  switch (code) {
    case 'workbench_disposition_out_of_scope': return 'One or more citations are outside the current project. Review the selected evidence.';
    case 'workbench_disposition_snapshot_mismatch': return 'The selected citation differs from its recorded source.';
    case 'workbench_disposition_scope_changed': return 'The project scope changed. Reopen the record in the current scope.';
    case 'workbench_disposition_citation_missing': return 'The cited record or source is unavailable.';
    case 'workbench_disposition_citation_expired': return 'The cited record expired.';
    case 'multi_index_export_unavailable': return 'This item cites evidence in another index. Portable download is unavailable. Reopen it in its project to inspect the evidence.';
    default: {
      if (!/^[a-z][a-z0-9_]*_[a-z0-9_]+$/.test(code)) return code;
      const problem = presentError({ code }, { action: 'opening or saving this review', dispatch: 'read' });
      return problem.message + ' ' + problem.nextStep;
    }
  }
}

export function snapshotWarningText(warnings: readonly { index_id: string; status: string }[],
    sourceName: (index: string) => string | undefined): string {
  const sources = (status: string) => warnings.filter(warning => warning.status === status)
    .map(warning => sourceName(warning.index_id) ?? warning.index_id);
  const changed = sources('changed'), unverified = sources('could_not_verify');
  return [changed.length ? `${changed.length} ${changed.length === 1 ? 'source' : 'sources'} changed since this preview. ${changed.join(', ')}.` : '',
    unverified.length ? `Could not verify ${unverified.join(', ')}.` : ''].filter(Boolean).join(' ');
}

export function snapshotNotice(status: string | undefined | null): string | undefined {
  if (status === 'changed') return 'May be out of date';
  if (status === 'could_not_verify') return 'May be out of date · Could not verify';
  return undefined;
}

/** A time that a page can show. Anything else shows as no time. */
export const savedTime = (value: unknown): number | undefined =>
  typeof value === 'number' && Number.isSafeInteger(value) && value > 0 && value <= 8.64e15 ? value : undefined;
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
