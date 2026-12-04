// SPDX-License-Identifier: Apache-2.0
import type { Disposition, DispositionEvidence, WindowScopeSelection } from '../../../contracts-gen/i3';
import type { ContextItem } from './composeDraft';

export const dispositionLabels: Record<Disposition, string> = {
  request_owner_approval: 'Save recommendation',
  offer_patch: 'Offer patch',
  hold_sign_off: 'Save hold decision',
  accept_wording: 'Accept wording',
};

/** Keep the native publication and source-relative identity of each selected passage. */
export function dispositionEvidence(items: readonly ContextItem[], selection: WindowScopeSelection): DispositionEvidence[] {
  const result: DispositionEvidence[] = [];
  for (const { evidence } of items) {
    if (evidence.removed) continue;
    const { origin } = evidence;
    if (!('index_id' in origin)) throw Error('A saved citation requires an indexed source. Remove the screen item or select its source.');
    if (!selection.index_ids.includes(origin.index_id) || !origin.project_ids.some(id => selection.project_ids.includes(id))) {
      throw Error('A selected passage belongs to a different scope. Select it again in this project.');
    }
    result.push({ id: evidence.id, locator: {
      index_id: origin.index_id, source_root_id: origin.source_root_id, source_relative_path: origin.source_relative_path,
      publication: origin.publication.token, lines: evidence.lines, content_sha256: null,
    } });
  }
  return result;
}

export function dispositionMessage(code: string): string {
  switch (code) {
    case 'workbench_disposition_out_of_scope': return 'One or more citations are outside the current project. Review the selected evidence.';
    case 'workbench_disposition_stale_publication': return 'An index changed after selection. Find the passage again before saving.';
    case 'workbench_disposition_publication_unavailable': return 'The indexed publication is unavailable. Reopen the project and check its indexes.';
    case 'workbench_disposition_scope_changed': return 'The project scope changed. Reopen the record in the current scope.';
    case 'workbench_disposition_citation_missing': return 'The cited record or source is unavailable.';
    case 'workbench_disposition_citation_expired': return 'The cited record expired.';
    case 'multi_index_export_unavailable': return 'This note cites more than one index. Portable download is unavailable. Reopen the note in its project to inspect its citations.';
    default: return code;
  }
}
