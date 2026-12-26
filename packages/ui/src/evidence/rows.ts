// SPDX-License-Identifier: Apache-2.0
// One list row for Find and for Map change. The order, the roles and the words
// for the match come from the reply. Nothing is ranked, merged or dropped here.
import type { IconName } from './icons';
import { citationKey, fileName, sameFile, type Source } from './locator';
import type {
  ChangeRole, CitedSource, ContentStaleness, Location, ReadStatus, Relationship, ResultCategory, SearchResult, SourceCheckState,
} from './wire';
import { folderName, matchReason, relationshipText, ROLES, supportText } from './words';

export type Tone = 'code' | 'document' | 'test' | 'consumer' | 'plain' | 'warn';
export type EvidenceRow = {
  /** The place in the list, counted from 0. The service decides it, and no two rows share one. */
  key: number;
  /** Everything that makes this row itself: the whole relationship with its guard, rule and citations, or the whole match. In memory only. */
  identity: string;
  /** The place that the row opens and cites, or null when the row states that evidence is missing. */
  source: Source | null;
  /** Every further place that supports the same row, in the order of the reply. */
  others: Source[];
  category: ResultCategory | null; role: ChangeRole | null;
  /** The role in a change map, or the file of a match. */
  label: string; tone: Tone; icon: IconName;
  /** What the row says. `quoted` text is code and keeps its own typeface. */
  text: string; quoted: boolean;
  folder: string; reason: string;
  /** The check of `source`, then one for each of `others`. Null when the reply reported none. */
  check: SourceCheckState | null; otherChecks: (SourceCheckState | null)[];
  /** Whether `source` or any of `others` came from kept content of an in-use file. */
  staleness: ContentStaleness | null; otherStaleness: (ContentStaleness | null)[];
};

const CATEGORY_LOOK: Record<ResultCategory, [Tone, IconName]> = {
  code: ['code', 'code'], tests: ['test', 'test'], configuration: ['plain', 'config'], documents: ['document', 'document'], misc: ['plain', 'file'],
};
const ROLE_LOOK: Record<ChangeRole, [Tone, IconName]> = {
  edit_site: ['code', 'code'], requirement: ['document', 'document'], test: ['test', 'test'], possible_consumer: ['consumer', 'branch'], compatibility: ['warn', 'warning'],
};
const SHEET = /\.xls[xm]?$/i;
/** The icon of a place. Markdown is a document, although it is stored and cited by lines as code is. */
export const sourceIcon = ({ at, location }: Pick<Source, 'at' | 'location'>): IconName => location === null || 'Lines' in location ? /\.(?:md|mdx|markdown)$/i.test(at.path) ? 'document' : 'code'
  : 'Slide' in location ? 'slide' : 'WorksheetRow' in location ? 'sheet' : 'document';
const iconFor = (icon: IconName, path: string): IconName => icon === 'document' && SHEET.test(path) ? 'sheet' : icon;

export function searchRow(result: SearchResult, checks: readonly CitedSource[], status: ReadStatus, key: number): EvidenceRow {
  const cited = result.citation ?? { at: result.at, revision: result.revision, content_hash: result.content_hash, location: null };
  // `path` is how a request names this file. It is taken from the reply, never put together here.
  const source: Source = { ...cited, spelled: result.path };
  const [tone, icon] = CATEGORY_LOOK[result.category] ?? CATEGORY_LOOK.misc;
  return {
    key, identity: JSON.stringify([citationKey(source), result.hit, result.text ?? null, result.definition ?? null]), source, others: [], otherChecks: [], otherStaleness: [], category: result.category, role: null,
    label: fileName(result.at.path), tone, icon: iconFor(icon, result.at.path),
    text: result.text ?? result.path, quoted: result.category !== 'documents', folder: folderName(status, result.at.index_id), reason: matchReason(result),
    check: checkOf(checks, result.at), staleness: result.staleness ?? null,
  };
}

export function mapRow(row: Relationship, checks: readonly CitedSource[], status: ReadStatus, key: number): EvidenceRow {
  const [source = null, ...more] = row.citations as Source[], others: Source[] = [...more, ...row.target_citations];
  const [tone, icon] = ROLE_LOOK[row.role] ?? ROLE_LOOK.compatibility;
  const at: Location = source?.at ?? row.subject.at;
  return {
    key, identity: JSON.stringify(row), source, others, category: null, role: row.role, label: ROLES[row.role] ?? 'Related', tone, icon: iconFor(icon, at.path),
    text: relationshipText(row), quoted: false, folder: folderName(status, at.index_id), reason: supportText(row),
    check: source && checkOf(checks, source.at), otherChecks: others.map(other => checkOf(checks, other.at)),
    staleness: null, otherStaleness: others.map(() => null),
  };
}
type Checked = { at: Location; check: SourceCheckState | null };
/** Both ends of every row, each with its own check. */
export const checksOf = (rows: readonly EvidenceRow[]): Checked[] => rows.flatMap(row => row.source
  ? [{ at: row.source.at, check: row.check }, ...row.others.map((other, index) => ({ at: other.at, check: row.otherChecks[index] ?? null }))] : []);
/** The reported check of one file. Two reports that disagree give the one that is not "matched". */
export function checkOf(checks: readonly Checked[] | null | undefined, at: Location): SourceCheckState | null {
  const found = (checks ?? []).filter(entry => sameFile(entry.at, at)).map(entry => entry.check);
  return found.find(check => check !== 'matched') ?? found[0] ?? null;
}
/** One state for each distinct file, so that a file behind several rows counts once. */
export function distinctChecks(entries: readonly Checked[]): (SourceCheckState | null)[] {
  const files = new Map<string, SourceCheckState | null>();
  for (const { at, check } of entries) {
    const file = JSON.stringify([at.index_id, at.source_root_id, at.path]), known = files.get(file);
    files.set(file, known === undefined || known === 'matched' ? check : known);
  }
  return [...files.values()];
}

export type SourceLink = { source: Source; label: 'compare' | 'referenced'; check: SourceCheckState | null };
/** The other ends worth comparing with the open row: every supporting place of its own, then rows whose support lies in this file. */
export function relatedSources(open: EvidenceRow, rows: readonly EvidenceRow[]): SourceLink[] {
  const seen = new Set(open.source ? [citationKey(open.source)] : []), links: SourceLink[] = [];
  const add = (source: Source, label: SourceLink['label'], check: SourceCheckState | null) => {
    const key = citationKey(source);
    if (!seen.has(key)) { seen.add(key); links.push({ source, label, check }); }
  };
  open.others.forEach((source, index) => add(source, open.role === 'requirement' ? 'referenced' : 'compare', open.otherChecks[index] ?? null));
  for (const row of rows) {
    if (row !== open && row.source && open.source && row.others.some(other => sameFile(other.at, open.source!.at))) add(row.source, 'compare', row.check);
  }
  return links;
}
