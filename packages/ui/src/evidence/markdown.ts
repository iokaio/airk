// SPDX-License-Identifier: Apache-2.0
// The Markdown that the user previews and copies. The text on screen is the text
// that is copied. Indexed text is data: it is escaped or put in a code span.
import type { ScopeList } from './host';
import type { EvidenceRow } from './rows';
import { selectorPath, writtenCitationText, type Source } from './locator';
import type { Claim, ContentStaleness, IndexFreshness, Location, ProfileReply, ReadStatus, SourceCheckState } from './wire';
import { BASES, checkText, CHECKS, CLAIM_GAPS, claimText, datedSince, folderName, gapText, listOf, plural, SECTIONS, shortRevision, subjectText } from './words';

const visible = (text: string): string => text.replace(/[\u0000-\u001f\u007f-\u009f\u2028\u2029\u202a-\u202e\u2066-\u2069]/g,
  character => `\\u{${character.codePointAt(0)!.toString(16)}}`);
/** A code span that survives backticks inside the text. */
export function code(text: string): string {
  const shown = visible(text);
  const longest = Math.max(0, ...[...shown.matchAll(/`+/g)].map(run => run[0].length));
  const fence = '`'.repeat(longest + 1);
  const pad = longest > 0 || /^ .* $/.test(shown) ? ' ' : '';
  return `${fence}${pad}${shown || ' '}${pad}${fence}`;
}
/** Plain words around indexed names: punctuation that Markdown reads is escaped. */
export const plain = (text: string): string => visible(text).replace(/[\\`*_[\]<>#|~]/g, '\\$&');

function link(source: Source, folder: string): string {
  const path = [folder, ...source.at.path.split('/')].map(part => encodeURIComponent(part).replace(/[()'!*]/g,
    character => `%${character.charCodeAt(0).toString(16)}`)).join('/');
  const lines = source.location && 'Lines' in source.location ? source.location.Lines : null;
  return `${path}${lines ? `#L${lines.start}${lines.end === lines.start ? '' : `-L${lines.end}`}` : ''}`;
}
const inFolder = (at: Location, scopes: ScopeList | null): boolean => selectorPath(at, scopes) === at.path;
/** A relative link for a file of the folder itself. A file of an additional root gets its full name instead: such a link would point elsewhere. */
function reference(source: Source, folder: string, scopes: ScopeList | null): string {
  const text = code(writtenCitationText(source, scopes));
  return inFolder(source.at, scopes) ? `[${text}](${link(source, folder)})` : text;
}
const checked = (check: SourceCheckState | null, staleness?: ContentStaleness | null): string => checkText(check, staleness) ?? CHECKS.matched;

export type CitationSet = {
  title: string; where: string; status: ReadStatus; scopes: ScopeList | null; rows: readonly EvidenceRow[];
  /** Labels of the active filters. */
  filters: readonly string[];
  /** Where the list ends, from `listingText`. */
  listing: string; listed: number;
  /** Sentences about what is still open. */
  open: readonly string[];
};
const FRESH: Record<IndexFreshness, string> = {
  current: 'The index is current.', changes_detected: 'Files changed after indexing.', refreshing: 'A refresh was running. These are the earlier results.',
  unknown: 'It is not known whether the index is current.',
};
/**
 * The freshness sentences. A folder with a dated check gets the time of that check, in UTC, and no claim about now.
 * The text never says that later changes are ignored: a watched folder is checked again when a change is noticed.
 */
function freshSentence(status: ReadStatus): string | null {
  if (!status.index_freshness) return null;
  const since = datedSince(status);
  if (since === null) return FRESH[status.index_freshness] ?? FRESH.unknown;
  const at = `${new Date(since.at).toISOString().slice(0, 16).replace('T', ' ')} UTC`;
  return `${since.several ? `The oldest check of these folders was on ${at}` : `AIRK last checked this folder on ${at}`}${since.off && !since.several ? ', and watching is off' : ''}. Later changes may be missing.`;
}
export function citationsMarkdown({ title, where, status, scopes, rows, filters, listing, listed, open }: CitationSet): string {
  const facts = [plain(where), `${rows.length} selected of ${listed} listed`, filters.length ? plain(filters.join(', ')) : 'no filters', plain(listing.charAt(0).toLowerCase() + listing.slice(1))];
  const cited = [...new Set(rows.flatMap(row => [...row.source ? [row.source] : [], ...row.others].map(source => source.at.index_id)))];
  const gaps = (status.coverage_gaps ?? []).map(gap => gapText(gap, status, scopes));
  return [
    `## ${plain(title)}`, '', facts.join(' · '), '',
    ...rows.flatMap(row => [
      row.source
        ? `- ${row.label}: ${reference(row.source, row.folder, scopes)} in ${plain(row.folder)} · revision ${shortRevision(row.source.revision)}`
        : `- ${row.label}`,
      `  ${plain(row.reason)}. ${row.quoted ? code(row.text) : plain(row.text)}`,
      `  ${checked(row.check, row.staleness ?? null)}.`,
      ...row.others.map((other, index) => { const folder = folderName(status, other.at.index_id);
        return `  - Supported by ${reference(other, folder, scopes)} in ${plain(folder)} · revision ${shortRevision(other.revision)}. ${checked(row.otherChecks[index] ?? null, row.otherStaleness?.[index] ?? null)}.`; }),
    ]),
    '',
    ...(status.index_freshness ? [`**Freshness** ${freshSentence(status)}`, ''] : []),
    ...(gaps.length ? ['**Not examined**', '', ...gaps.map(gap => `- ${plain(gap)}`), ''] : []),
    ...(open.length ? ['**Open questions**', '', ...open.map(line => `- ${plain(line)}`), ''] : []),
    ...(cited.length ? ['**Revisions**', '', ...cited.map(index => {
      const member = status.members.find(candidate => candidate.index_id === index);
      return `- ${plain(folderName(status, index))}: ${code(member?.revision ?? 'unknown')}`;
    }), ''] : []),
  ].join('\n').replace(/\n+$/, '\n');
}

/** The size that the service gives its compact briefing. The copy keeps to it. */
export const BRIEF_BYTES = 4_096;
const bytes = (text: string): number => new TextEncoder().encode(text).length;
function claimLine(claim: Claim, scopes: ScopeList | null): string {
  const gaps = (claim.gaps ?? []).map(gap => CLAIM_GAPS[gap] ?? 'some evidence is missing');
  const cite = (sources: readonly Source[]) => sources.map(source => code(writtenCitationText(source, scopes))).join(', ');
  const cited = claim.citations?.length ? ` ${cite(claim.citations)}` : '', against = claim.counterevidence?.length ? ` Disputed by ${cite(claim.counterevidence)}.` : '';
  return `- ${plain(subjectText(claim.subject))}: ${plain(claimText(claim))}. ${BASES[claim.basis] ?? 'Unknown'}${gaps.length ? `, open: ${gaps.join('; ')}` : ''}.${cited}${against}`;
}
/**
 * The first page of the service's own briefing: its claims in its order, its gaps, and whether more exists. A
 * claim, a gap or a folder that does not fit is counted, never cut in the middle. Revisions are in Details.
 */
export function briefingMarkdown({ status, reply, more, where, scopes }: {
  status: ReadStatus; reply: ProfileReply; more: boolean; where: string; scopes: ScopeList | null;
}): string {
  const gaps = (status.coverage_gaps ?? []).map(gap => plain(gapText(gap, status, scopes)));
  const unsettled = reply.sections.filter(({ total }) => total.kind !== 'exact').map(({ section }) => (SECTIONS[section] ?? 'other').toLowerCase());
  const next = reply.next?.input.focus, names = status.members.map(member => plain(member.name));
  const write = (shown: number, told: number, named: number): string => {
    const lines: string[] = [], left = reply.claims.length - shown;
    let section: string | null = null;
    for (const claim of reply.claims.slice(0, shown)) {
      if (claim.section !== section) { section = claim.section; lines.push('', `**${SECTIONS[claim.section] ?? 'Other'}**`, ''); }
      lines.push(claimLine(claim, scopes));
    }
    return [`## Project briefing: ${plain(where)}`, '',
      `${listOf(named < names.length ? [...names.slice(0, named), plural(names.length - named, 'more folder')] : names)} · ${freshSentence(status) ?? 'Freshness not reported.'}`,
      ...lines, ...(reply.claims.length ? [] : ['', 'The service gave no facts for this briefing.']), '',
      ...(gaps.length ? [`**Not examined** ${[...gaps.slice(0, told), ...(told < gaps.length ? [`${plural(gaps.length - told, told ? 'more gap' : 'gap')} did not fit. Details on the page names every one.`] : [])].join(' ')}`, ''] : []), ...(unsettled.length ? [`**Not settled** ${listOf(unsettled)}.`, ''] : []),
      ...(left ? [`${plural(left, 'more fact')} of this briefing did not fit.`, ''] : []),
      more ? `More facts exist than this briefing shows.${next ? ` Read ${(SECTIONS[next] ?? 'the overview').toLowerCase()} next.` : ''}` : next ? `Read ${(SECTIONS[next] ?? 'the overview').toLowerCase()} next.` : left ? '' : 'This is the whole briefing.',
      'No tests ran.'].join('\n') + '\n';
  };
  let shown = reply.claims.length, told = gaps.length, named = names.length, text = write(shown, told, named);
  while (bytes(text) > BRIEF_BYTES) {
    // Gaps may take a quarter of the briefing before they push out a fact.
    if (told > 0 && (shown === 0 || bytes(gaps.slice(0, told).join(' ')) > BRIEF_BYTES / 4)) told--;
    else if (shown > 0) shown--;
    else if (named > 1) named--;
    else break;
    text = write(shown, told, named);
  }
  return text;
}
