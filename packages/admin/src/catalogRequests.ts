// SPDX-License-Identifier: Apache-2.0
// The rows of a catalog page, and the rules of a saved group.
type Rec = Record<string, unknown>;
const rec = (value: unknown): Rec | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Rec) : null;
const str = (value: unknown): string | null => (typeof value === 'string' ? value : null);
const num = (value: unknown): number | null => (typeof value === 'number' && Number.isFinite(value) ? value : null);
const arr = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);
export type Item = { kind: string; value: Rec };
export function itemOf(value: unknown): Item | null {
  const r = rec(value);
  const kind = str(r?.kind);
  const inner = rec(r?.value);
  return kind !== null && inner !== null ? { ...r, kind, value: inner } : null;
}
/** One rule of a saved project. `review` says why its owner must look at it again. */
export type GroupRule = { at: { index_id: string; source_root_id: string; path: string }; mode: 'subtree' | 'repository' | 'exclude'; review: string | null };
export type GroupRuleDraft = Pick<GroupRule, 'at' | 'mode'>;

/** The rules of one index in a project, or null when AIRK gave something else. */
export function groupRules(member: Rec): GroupRule[] | null {
  const rules = arr(member.rules).map((value): GroupRule | null => {
    const rule = rec(value), at = rec(rule?.at), mode = rule?.mode;
    const index_id = str(at?.index_id), source_root_id = str(at?.source_root_id), path = str(at?.path);
    return index_id === null || index_id !== member.index_id || source_root_id === null || path === null
      || (mode !== 'subtree' && mode !== 'repository' && mode !== 'exclude') ? null
      : { at: { index_id, source_root_id, path }, mode, review: str(rule?.review) };
  });
  return rules.length > 0 && rules.every(rule => rule !== null) ? rules : null;
}

/**
 * Every rule of a project, to send back with one change. The whole set is replaced at once, so null when
 * `members` is not the complete set at the revision that `project` names: a rule would be lost without a word.
 */
export function allRules(project: Rec, members: readonly Rec[]): GroupRuleDraft[] | null {
  const rules: GroupRuleDraft[] = [];
  for (const member of members) {
    const own = member.project_id === project.id && member.revision === project.scope_revision ? groupRules(member) : null;
    if (own === null) return null;
    rules.push(...own.map(({ at, mode }) => ({ at, mode })));
  }
  return rules.length === num(rec(project.group)?.rules) ? rules : null;
}
