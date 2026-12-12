// SPDX-License-Identifier: Apache-2.0
import type { DispositionEvidence, EvidenceDraft, EvidenceEdit, QualifiedOrigin, ScreenOperation, WindowScopeSelection } from '../../../contracts-gen/i3';

const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true });
export const textBytes = (text: string): number => encoder.encode(text).length;

export type ContextItem = {
  key: string;
  title: string;
  evidence: EvidenceDraft;
  excerpt?: string;
  sourceHash?: string;
};

export function browserId(): string {
  return crypto.randomUUID().replaceAll('-', '');
}

export function contextItem(key: string, title: string, origin: QualifiedOrigin, text: string,
    lines: EvidenceDraft['lines'], pinned = false): ContextItem {
  return {
    key, title,
    evidence: {
      id: browserId(), origin, lines, original_text: text,
      edit: 'original', pinned, removed: false,
    },
  };
}

export function screenContextItem(operation: ScreenOperation, readScope: string, original: string): ContextItem {
  const labels: Record<ScreenOperation, string> = {
    review_changes: 'Changed-file review', covering_tests: 'Covering tests',
    related_code: 'Related code', session_map: 'Session map',
  };
  const key = browserId();
  return {
    key, title: labels[operation],
    evidence: {
      id: key, origin: { screen_context: { operation, read_scope_id: readScope } },
      lines: null, original_text: original, edit: 'original', pinned: false, removed: false,
    },
  };
}

export function evidenceText(evidence: EvidenceDraft): string {
  const edit = evidence.edit;
  if (edit === 'original') return evidence.original_text;
  if ('replace' in edit) return edit.replace;
  return decoder.decode(encoder.encode(evidence.original_text).subarray(edit.trim.start, edit.trim.end));
}

/** Keep the selected text and recorded source identity for each saved citation. */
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

export function evidenceState(evidence: EvidenceDraft): string {
  if (evidence.removed) return 'Removed';
  if (evidence.edit === 'original') return 'Original';
  return 'trim' in evidence.edit ? 'Trimmed' : 'Edited';
}

function originalOffset(text: string, position: number): number | undefined {
  let original = 0;
  for (let visible = 0; visible < position; visible++) {
    if (original === text.length) return undefined;
    original += text[original] === '\r' && text[original + 1] === '\n' ? 2 : 1;
  }
  const before = text.charCodeAt(original - 1), after = text.charCodeAt(original);
  if (before >= 0xd800 && before <= 0xdbff && after >= 0xdc00 && after <= 0xdfff) return undefined;
  return original;
}

/** Textarea offsets count UTF-16 code units after newline normalization. Rust trims original UTF-8 bytes. */
export function trimSelection(text: string, first: number, last: number): Extract<EvidenceEdit, { trim: { start: number; end: number } }> | undefined {
  if (!Number.isInteger(first) || !Number.isInteger(last) || first < 0 || first >= last) return undefined;
  const start = originalOffset(text, first), end = originalOffset(text, last);
  return start !== undefined && end !== undefined
    ? { trim: { start: textBytes(text.slice(0, start)), end: textBytes(text.slice(0, end)) } }
    : undefined;
}
