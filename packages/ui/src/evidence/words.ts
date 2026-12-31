// SPDX-License-Identifier: Apache-2.0
// The words for every value a reply can hold. Codes, IDs and operation names
// never reach the user, so an unknown value gets a plain general sentence.
import type { HostFailure, RefreshFolder, RefreshPhase, RefreshState, ScopeList } from './host';
import { isRoot, positionText } from './locator';
import type {
  ChangeRole, Claim, ClaimBasis, ClaimGap, ContentStaleness, CoverageGap, EvidenceOperation, FolderFreshness, FreshnessReason, HitKind, IndexFreshness,
  MatchMode, MissingEvidence, MissingKind, ProfileFocus, Property, ReadStatus, Relation, Relationship, RelationshipFocus,
  RelationTarget, ResolvingCheck, ResultCategory, ResultFilters, ResultOrder, ResultTotal, SearchResult, SourceCheckState,
  Subject, Support, UnavailableKind, LocationRequest,
} from './wire';

export const plural = (count: number, one: string, many = `${one}s`): string =>
  `${count.toLocaleString('en-US')} ${count === 1 ? one : many}`;
export function listOf(items: readonly string[]): string {
  if (items.length < 2) return items[0] ?? '';
  return `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`;
}

export const ORDERS: Record<ResultOrder, string> = {
  best: 'Best match', code_first: 'Code first', documents_first: 'Documents first', category: 'By category', path: 'File path',
};
export const CATEGORIES: Record<ResultCategory, string> = {
  code: 'Code', tests: 'Tests', documents: 'Documents', configuration: 'Configuration', misc: 'Miscellaneous',
};
export const MATCHES: Record<MatchMode, string> = { terms: 'These words', phrase: 'This phrase', exact: 'Exactly this text' };
export const HITS: Record<HitKind, string> = { definition: 'Definitions', reference: 'References', file: 'File names', text: 'Text' };
export const MAP_FOCUS: Record<RelationshipFocus, string> = {
  callers: 'Callers', callees: 'Called code', tests: 'Tests', contracts: 'Requirements and contracts', consumers: 'Consumers', trace: 'Trace',
};
export const SECTIONS: Record<ProfileFocus, string> = {
  locations: 'Locations', stack: 'Stack', components: 'Components', interfaces: 'Interfaces', dependencies: 'Dependencies',
  deployment: 'Deployment', tests: 'Tests', guidance: 'Guidance', requirements: 'Requirements',
};
export const BASES: Record<ClaimBasis, string> = {
  observed: 'Observed', documented: 'Documented', inferred: 'Inferred', unknown: 'Unknown',
};

/** Exact totals only when known. */
export function totalText(total: ResultTotal, one: string, many = `${one}s`): string {
  if (total.kind === 'exact') return plural(total.count, one, many);
  if (total.kind === 'at_least') return `At least ${plural(total.count, one, many)}`;
  return 'Total unknown';
}
/** True when something that the user selected was not examined. */
export const isCut = (status: ReadStatus): boolean => status.coverage !== 'complete' || (status.coverage_gaps?.length ?? 0) > 0;

export type Listing = { rows: number; total: ResultTotal | null; more: boolean; cut: boolean; stale: boolean };
/** Where a list ends. A missing next page alone never proves that everything is listed. */
export function listingText({ rows, total, more, cut, stale }: Listing): string {
  if (stale) return 'Earlier results: the index has changed since';
  if (more) return 'More results available';
  if (cut) return 'The list ends here, but not everything was examined';
  if (total?.kind === 'exact') return total.count === rows ? 'All results listed' : `${rows} of ${total.count.toLocaleString('en-US')} listed, no further pages`;
  return total?.kind === 'at_least' ? 'No further pages, but more may match' : 'No further pages, and the total is unknown';
}
export const WHOLE_WORD_TIP = 'Search matches whole words. Try the full word.';
/** True when an empty Find result came from a plain terms or exact search (not phrase, expression or file names). */
export function wholeWordTipApplies(tab: 'overview' | 'find' | 'map', findMode: 'plain' | 'expression', operation: EvidenceOperation | undefined): boolean {
  if (tab !== 'find' || findMode === 'expression' || operation?.op !== 'search') return false;
  const { kind, match } = operation.input;
  return kind !== 'file' && (match === 'terms' || match === 'exact');
}
/** An empty list. Nothing searched, exact zero, a cut read, a lower bound and an unknown total are five different answers. */
export function emptyText(what: 'match' | 'evidence', total: ResultTotal | null, { cut, searched, wholeWords = false }: { cut: boolean; searched: boolean; wholeWords?: boolean }): { title: string; text: string } {
  if (!searched) return { title: 'Nothing was searched', text: '' };
  const [none, some, listed] = what === 'match' ? ['No matches', 'matches', 'No match is listed'] : ['No related evidence found', 'relationships', 'No relationship is listed'];
  if (total && total.kind !== 'unknown' && total.count > 0) return { title: listed, text: `AIRK counted ${total.kind === 'at_least' ? 'at least ' : ''}${total.count.toLocaleString('en-US')} ${some} but could list none here. Search fewer locations.` };
  if (cut) return { title: `${listed} so far`, text: 'Some of it was not examined, so there may be more.' };
  if (total?.kind !== 'exact') return { title: listed, text: 'AIRK does not know how many there are.' };
  return { title: none, text: what === 'match' ? (wholeWords ? WHOLE_WORD_TIP : '') : 'This does not prove that nothing depends on it.' };
}

const REASONS: Record<FreshnessReason, string> = {
  never_indexed: 'never indexed', unwatched: 'not watched for changes', polled: 'later changes may be missing',
  watch_gap: 'some change events were missed', reconciliation_failed: 'the last check failed',
  reconciliation_interrupted: 'the last check was interrupted', reconciliation_pending: 'the first check is still due',
  paused: 'indexing is paused', files_in_use: 'some files are in use by another program', evidence_unavailable: 'the last check cannot be read',
};
export function ago(then: number, now: number): string {
  const seconds = Math.floor((now - then) / 1000);
  if (seconds < 60) return 'just now';
  if (seconds < 3600) return `${Math.floor(seconds / 60)} min ago`;
  if (seconds < 172_800) return `${plural(Math.floor(seconds / 3600), 'hour')} ago`;
  return `${plural(Math.floor(seconds / 86_400), 'day')} ago`;
}

export const folderName = (status: ReadStatus, index: string | null | undefined): string =>
  status.members.find(member => member.index_id === index)?.name ?? 'A folder';
/**
 * What was left out: the exclusions of the reply, then those of the request that the reply cannot show. A folder that is
 * excluded as a whole is no longer part of the selection, so the service names it neither as a member nor as an exclusion.
 */
export function exclusions(status: ReadStatus, asked: LocationRequest | undefined, scopes: ScopeList | null): { folder: string; path: string }[] {
  const named = (folder: string) => { const id = /^(?:folder:)?(idx_[0-9a-f]+)$/.exec(folder)?.[1]; return id === undefined ? folder.replace(/^folder:/, '') : scopes?.folders.find(item => item.id === id)?.name ?? 'Another folder'; };
  const gone = (asked?.exclude ?? []).flatMap(({ folder, path }) => folder == null || status.members.some(member => member.name === named(folder)) ? [] : [{ folder: named(folder), path: path === '.' ? '' : path }]);
  return [...(status.selection.exclude ?? []).map(at => ({ folder: folderName(status, at.index_id), path: at.path })), ...gone];
}

/** A time of the day, with its date when that is not today. */
export function clockTime(at: number, now: number): string {
  const then = new Date(at), time = then.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
  return then.toDateString() === new Date(now).toDateString() ? time : `${then.toLocaleDateString()} ${time}`;
}
/**
 * A folder whose last finished check is all that AIRK can vouch for: watching is off (`unwatched`), or the watcher cannot
 * prove that it saw every later save (`polled`, as for every watched folder on a Mac). The service calls the state
 * `unknown`, because nothing accounts for the time since that check. For a reader that is a dated index and no fault:
 * the words give the age of the check. They never say that the index is current, and never that later changes are
 * ignored: a watched folder is checked again when a change is noticed.
 */
const dated = (folder: FolderFreshness): boolean =>
  // A report about a part of a folder gets no date: the check that is dated was of the whole folder.
  folder.state === 'unknown' && folder.describes === 'folder' && (folder.reason === 'unwatched' || folder.reason === 'polled') && typeof folder.last_reconciled_unix_ms === 'number';
const DATED = { unwatched: 'Watching off', polled: 'Later changes may be missing' } as const;
/**
 * The oldest finished check when every folder in the answer is dated. Copied text gives an absolute time.
 * `several` says that it is the oldest of more than one, and `off` that watching is off for each.
 */
export function datedSince(status: ReadStatus): { at: number; several: boolean; off: boolean } | null {
  const folders = status.folders ?? [];
  if (isCut(status) || status.index_freshness !== 'unknown' || folders.length === 0 || !folders.every(dated)) return null;
  return { at: Math.min(...folders.map(folder => folder.last_reconciled_unix_ms!)), several: folders.length > 1, off: folders.every(folder => folder.reason === 'unwatched') };
}
export type FreshnessWords = { state: IndexFreshness; tone: 'good' | 'warn' | 'none'; parts: string[] };
/**
 * The freshness line. Mixed folders name the folder that limits the answer, never an average. A read that left something
 * out says so first. While the service is `away` nothing is known about now, so the line gives the time of the last check.
 */
export function freshnessWords(status: ReadStatus, now: number, away = false): FreshnessWords | null {
  const state = status.index_freshness;
  if (!state) return null;
  const cut = isCut(status);
  const folders = status.folders ?? [];
  const limiting = folders.filter(folder => folder.state === state);
  const last = limiting.every(folder => folder.describes === 'folder' && typeof folder.last_reconciled_unix_ms === 'number')
    ? limiting.map(folder => folder.last_reconciled_unix_ms!)
    : [];
  // The time of the last finished check. A check can finish without replacing the index, so this is not "indexed".
  const indexed = last.length ? `${last.length > 1 && new Set(last).size > 1 ? 'Oldest check' : 'Last checked'} ${ago(Math.min(...last), now)}` : null;
  const parts: string[] = [], checked = folders.every(folder => folder.describes === 'folder') ? folders.map(folder => folder.checked_unix_ms) : [];
  const calm = !cut && state === 'unknown' && indexed !== null && limiting.length > 0 && limiting.every(dated);
  if (away) {
    const times = calm ? last : checked;
    parts.push(times.length ? `Last check ${clockTime(Math.min(...times), now)}` : 'From the last check');
  }
  if (state === 'current') {
    parts.push('Index current');
    if (checked.length && !away) parts.push(`checked ${ago(Math.min(...checked), now)}`);
  } else if (state === 'refreshing') parts.push('Refreshing', 'Showing earlier results');
  else if (state === 'changes_detected') {
    const counts = limiting.map(folder => folder.changes);
    const known = counts.length > 0 && counts.every(count => typeof count === 'number');
    if (!away && indexed) parts.push(indexed);
    parts.push(known ? `${plural(counts.reduce((sum, count) => sum + count, 0), 'change')} detected` : 'Changes detected');
  } else if (calm) {
    // Several folders with different limits get the weaker statement, which holds for each of them.
    const off = limiting.every(folder => folder.reason === 'unwatched');
    if (!away) parts.push(indexed!);
    if (!off || new Set(last).size > 1) parts.push(DATED.polled);
    if (off) parts.push(DATED.unwatched);
  } else {
    parts.push('Freshness unknown');
    if (limiting.length > 0 && limiting.every(folder => folder.reason === 'never_indexed')) {
      const scanIncomplete = new Set((status.coverage_gaps ?? []).flatMap(gap => gap.reason === 'scan_incomplete' ? [gap.index_id] : []));
      parts.push(limiting.every(folder => folder.index_id != null && scanIncomplete.has(folder.index_id)) ? 'Partial index' : 'Never indexed');
    }
    else if (!away && indexed) parts.push(indexed);
  }
  if (folders.length > 1 && limiting.length > 0 && limiting.length < folders.length) {
    parts.push(listOf(limiting.map(folder => folderName(status, folder.index_id))));
  }
  if (cut) parts.unshift('Partly searched');
  return { state, tone: calm && !cut ? 'none' : state !== 'current' || cut ? 'warn' : away ? 'none' : 'good', parts };
}
const STATES: Record<IndexFreshness, string> = {
  current: 'Index current', changes_detected: 'Changes detected', refreshing: 'Refreshing', unknown: 'Freshness unknown',
};
function shortDuration(ms: number): string {
  const secs = Math.max(0, Math.floor(ms / 1_000));
  if (secs < 60) return `${secs}s`;
  if (secs < 3_600) {
    const mins = Math.floor(secs / 60), rem = secs % 60;
    return rem === 0 ? `${mins}m` : `${mins}m ${rem}s`;
  }
  const hours = Math.floor(secs / 3_600), mins = Math.floor((secs % 3_600) / 60);
  return mins === 0 ? `${hours}h` : `${hours}h ${mins}m`;
}

export function folderFreshnessText(folder: FolderFreshness, now: number): string {
  const parts = dated(folder) ? [DATED[folder.reason as keyof typeof DATED]]
    : [typeof folder.changes !== 'number' ? STATES[folder.state] ?? 'Freshness unknown' : `${plural(folder.changes, 'change')} detected`];
  // A check that has just finished accounts for the saved files, also where watching cannot prove it later.
  if (folder.reason && !dated(folder) && !(folder.state === 'current' && folder.reason === 'polled')) parts.push(REASONS[folder.reason] ?? 'reason unknown');
  if (folder.describes === 'folder' && typeof folder.last_reconciled_unix_ms === 'number') parts.push(`last checked ${ago(folder.last_reconciled_unix_ms, now)}`);
  if (folder.job) {
    const job = folder.job;
    const work = job.work ?? null;
    const unit = job.unit ?? null;
    const activity = work === 'applying_exclusion' || job.activity === 'applying_exclusion' ? 'applying an exclusion'
      : work === 'folder_settings' || (work === null && job.kind === 'configure') ? 'updating folder settings'
      : work === 'checking' || (work === null && (job.kind === 'verify' || job.kind === 'inspect' || job.kind === 'plan_inspect')) ? 'checking the index'
      : work === 'cleaning_up' || (work === null && job.kind === 'maintain') ? 'cleaning up'
      : work === 'recovering' || (work === null && job.kind === 'recover') ? 'recovering the index'
      : work === null && job.kind === 'repair' ? 'repairing the index'
      : job.phase ? (PHASES[job.phase] ?? 'working') : null;
    if (activity) parts.push(activity);
    if (job.processed > 0 || typeof job.total === 'number') {
      const unitPhrase = unit === 'files_found' ? 'file found'
        : unit === 'files_read' ? 'file read'
        : unit === 'changes_prepared' ? 'change prepared'
        : unit === 'changes_committed' ? 'change saved'
        : unit === 'excluded_files_removed' ? (job.phase === 'publishing' ? 'excluded file removed' : 'excluded file processed')
        : unit === 'objects_checked' ? 'object checked'
        : unit === 'objects_reclaimed' ? 'object reclaimed'
        : job.activity === 'applying_exclusion'
          ? (job.phase === 'publishing' ? 'excluded file removed' : 'excluded file processed')
        : job.phase === 'discovering' ? 'file found'
        : job.phase === 'extracting' ? 'file read'
        : job.phase === 'verifying' ? 'file checked'
        : job.phase === 'retiring' ? 'file cleaned up'
        : 'file done';
      const [noun, verb] = unitPhrase.split(/ (?=[^ ]+$)/) as [string, string];
      parts.push(typeof job.total !== 'number' ? `${plural(job.processed, noun)} ${verb}`
        : `${job.processed} of ${plural(job.total, noun)} ${verb}`);
    }
    if (typeof job.elapsed_ms === 'number') parts.push(`running for ${shortDuration(job.elapsed_ms)}`);
    if (job.stalled || (typeof job.unpaused_idle_ms === 'number' && job.unpaused_idle_ms >= 30_000)) {
      parts.push(`no progress for ${shortDuration(job.unpaused_idle_ms ?? 0)}`);
    }
  }
  if (folder.failure) parts.push(gitFailureText(folder.failure) ?? 'the last refresh failed; see Diagnostics');
  return parts.join(' · ');
}

/** `scopes` names a folder that did not answer: the reply lists only those that did. */
export function gapText(gap: CoverageGap, status: ReadStatus, scopes: ScopeList | null): string {
  const named = (index: string) => status.members.some(member => member.index_id === index) ? folderName(status, index) : scopes?.folders.find(folder => folder.id === index)?.name ?? 'A folder';
  switch (gap.reason) {
    // Which one it is stays unsaid when the reply names no folder that this page knows.
    case 'member_unavailable': return gap.cause === 'policy_applying'
      ? `${named(gap.index_id)}. ${POLICY_APPLYING_TEXT}`
      : `${named(gap.index_id)} ${gap.cause === 'not_indexed' ? 'has no index yet, so it was not searched' : 'could not be read'}.`;
    case 'scan_incomplete': return `${named(gap.index_id)} is only partly indexed.`;
    case 'repository_uncertain': return `AIRK could not tell which repository holds ${isRoot(gap.at) ? 'the files' : gap.at.path} in ${named(gap.at.index_id)}.`;
    case 'extraction_failed': return `${plural(gap.files, 'file')} in ${named(gap.index_id)} could not be read.`;
    case 'unsupported_format': return typeof gap.files !== 'number'
      ? `${named(gap.index_id)} may hold files in formats that AIRK does not read.`
      : `${plural(gap.files, 'file')} in ${named(gap.index_id)} ${gap.files === 1 ? 'has a format' : 'have formats'} that AIRK does not read.`;
    case 'generated_files': return typeof gap.files !== 'number'
      ? `Files in ${named(gap.index_id)} that a program wrote, such as logs or installed packages, are not in the index.`
      : `${plural(gap.files, 'file')} in ${named(gap.index_id)} that a program wrote, such as logs or installed packages, ${gap.files === 1 ? 'is' : 'are'} not in the index.`;
    case 'left_out_for_size': {
      const paths = gap.paths ?? [];
      const more = (gap.folders ?? 0) - paths.length;
      const names = paths.length ? `: ${paths.join(', ')}${more > 0 ? ` and ${more} more` : ''}` : '';
      return `${typeof gap.folders !== 'number' ? 'Some folders' : plural(gap.folders, 'folder')} in ${named(gap.index_id)} ${gap.folders === 1 ? 'was' : 'were'} left out because the index was over a size limit${names}.`;
    }
    case 'files_in_use': {
      const folder = named(gap.index_id);
      if (typeof gap.files !== 'number') return `${folder} has files in use by another program.`;
      const verb = gap.files === 1 ? 'is' : 'are';
      if (gap.stale_files === gap.files) return `${plural(gap.files, 'file')} in ${folder} ${verb} in use by another program (kept earlier content may be out of date).`;
      if (gap.stale_files === 0) return `${plural(gap.files, 'file')} in ${folder} ${verb} in use by another program (not indexed yet).`;
      if (typeof gap.stale_files === 'number') return `${plural(gap.files, 'file')} in ${folder} ${verb} in use by another program (${plural(gap.stale_files, 'file')} with kept earlier content that may be out of date).`;
      return `${plural(gap.files, 'file')} in ${folder} ${verb} in use by another program.`;
    }
    case 'skipped_links': {
      const folder = named(gap.index_id);
      if (typeof gap.links !== 'number') return `AIRK does not follow links. Some links in ${folder} were skipped.`;
      if (gap.links === 1) {
        return gap.directories === 1
          ? `AIRK does not follow links. 1 link to a folder in ${folder} was skipped.`
          : `AIRK does not follow links. 1 link in ${folder} was skipped.`;
      }
      if (gap.directories === gap.links) return `AIRK does not follow links. ${plural(gap.links, 'link')} to folders in ${folder} were skipped.`;
      if (gap.directories === 1) return `AIRK does not follow links. ${plural(gap.links, 'link')} in ${folder} were skipped, 1 of them to a folder.`;
      if (typeof gap.directories === 'number' && gap.directories > 0) return `AIRK does not follow links. ${plural(gap.links, 'link')} in ${folder} were skipped, ${gap.directories.toLocaleString('en-US')} of them to folders.`;
      return `AIRK does not follow links. ${plural(gap.links, 'link')} in ${folder} were skipped.`;
    }
    case 'renamed_import': return `A file in ${named(gap.index_id)} imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses.`;
    case 'time_budget': return 'The time limit ended the read before everything was examined.';
    case 'size_budget': return 'The size limit ended the read before everything was examined.';
    case 'depth_limit': return 'Only the strongest matches were ranked. More may exist.';
    case 'restricted': return 'Part of the requested area is not available to this read.';
    default: return 'Part of the selected locations was not examined.';
  }
}

export const CHECKS: Record<SourceCheckState, string> = {
  matched: 'Source verified', mismatch: 'Source changed since indexing', missing: 'Source file is missing',
  unreadable: 'Source could not be read', file_in_use: 'File in use; indexed content may be out of date',
  out_of_scope: 'Source is no longer in this folder',
  changed_during_check: 'Source changed during the check', budget_exhausted: 'Not checked: a limit was reached',
  publication_expired: 'Not checked: the index moved on', unsupported: 'Not checked: format not supported',
};
/** What to say beside a place whose check is not "matched", or whose indexed content may be out of date because the file is in use. Null when there is nothing to say. */
export const checkText = (check: SourceCheckState | null, staleness?: ContentStaleness | null): string | null => {
  if (check === 'matched') return null;
  if (check === 'file_in_use') return CHECKS.file_in_use;
  if (staleness === 'file_in_use' && check !== 'mismatch' && check !== 'missing' && check !== 'changed_during_check' && check !== 'publication_expired') {
    return CHECKS.file_in_use;
  }
  return check === null ? 'Source not checked' : CHECKS[check] ?? 'Source not checked';
};
/** Counts only checks whose result is "matched", one for each distinct source. No check at all says so. */
export function verifiedText(checks: readonly (SourceCheckState | null)[]): string {
  if (checks.every(check => check === null)) return 'Sources not checked';
  const matched = checks.filter(check => check === 'matched').length;
  return matched === checks.length ? `${plural(matched, 'source')} verified`
    : `${matched} of ${plural(checks.length, 'source')} verified`;
}

/** Why a search row is here, from the native hit kind. */
export function matchReason(row: SearchResult): string {
  const named = row.definition ? ` in ${row.definition.name}` : '';
  switch (row.hit) {
    case 'definition': return row.definition ? `Defines ${row.definition.name}` : 'Definition';
    case 'reference': return `Reference${named}`;
    case 'file': return 'Match in the file name';
    case 'text': return row.citation && 'WorksheetRow' in row.citation.location ? 'Match in worksheet text' : `Match in text${named}`;
    default: return 'Match';
  }
}

export const ROLES: Record<ChangeRole, string> = {
  edit_site: 'Edit site', requirement: 'Requirement', test: 'Test', possible_consumer: 'Possible consumer', compatibility: 'Compatibility',
};
const SUPPORT: Record<Support, string> = {
  definition: 'definition', assignment: 'assignment', call: 'call', read: 'read', import: 'import', reference: 'reference',
  source_check: 'Source check', documented_definition: 'definition', candidate: 'naming match', shared_field: 'shared field', missing: 'Unknown',
};
/** `Observed assignment`, `Documented definition`, `Source check`, `Inferred from shared field`. */
export function supportText(row: Relationship): string {
  if (row.support === 'source_check' || row.support === 'missing') return SUPPORT[row.support];
  const support = SUPPORT[row.support] ?? 'evidence';
  return row.basis === 'inferred' ? `Inferred from ${support}` : `${BASES[row.basis] ?? 'Unknown'} ${support}`;
}
const RELATIONS: Record<Relation, string> = {
  contains: 'contains', depends_on: 'depends on', references: 'refers to', imports: 'imports', calls: 'calls', declares: 'declares',
  produces: 'produces', consumes: 'consumes', mentions: 'mentions', tests: 'tests', documents: 'documents', supersedes: 'replaces',
};
export const relationText = (relation: Relation): string => RELATIONS[relation] ?? 'relates to';
export function subjectText(subject: Subject): string {
  if (!subject.location || subject.kind !== 'document_part') return subject.name;
  const position = positionText(subject.location);
  return subject.name.includes(position) ? subject.name : `${subject.name} (${position})`;
}
export function targetText(target: RelationTarget): string {
  if (target.state === 'resolved') return subjectText(target.subject);
  if (target.state === 'outside_selection') return 'something outside the selected locations';
  return target.candidates?.length ? `${target.written}, which could be ${listOf(target.candidates.map(subjectText))}`
    : `${target.written}, which AIRK could not resolve`;
}
/** One sentence from the native relationship. It adds no judgement of its own. */
export function relationshipText(row: Relationship): string {
  const [missing] = row.missing;
  if (row.support === 'missing') return missing ? missingText(missing) : 'No evidence settles this.';
  const sentence = `${subjectText(row.subject)} ${relationText(row.relation)} ${targetText(row.target)}`;
  return `${sentence}${row.condition === null ? '' : ` when ${row.condition}`}.${row.role === 'test' ? ' Test not run.' : ''}`;
}
const MISSING: Record<MissingKind, string> = {
  definition: 'No definition was found', unique_definition: 'More than one definition fits', target_end: 'The other end is outside the selection',
  consumer: 'No consumer was found', end_to_end_test: 'No end-to-end test was found', test: 'No test was found',
  assertion: 'No assertion was found', requirement: 'No requirement was found', binding: 'The name could not be tied to one definition',
  condition: 'The condition is not settled', trace_step: 'A step of the trace is missing', coverage: 'Part of the selection was not examined',
  line_out_of_range: 'The requested line is past the end of the file',
  renamed_import: 'A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses',
};
const RESOLVE: Record<ResolvingCheck, string> = {
  qualify_target: 'Name the folder or file of the target.', widen_selection: 'Search more locations.', consumer_check: 'Check the consumer.',
  end_to_end_test: 'Run an end-to-end test.', test_assertion: 'Consider adding a test before you change this code.',
  requirement_review: 'Find the document that governs this code, or confirm there is none.',
  read_test: 'Read the test.', read_source: 'Read the source.', narrow_request: 'Search fewer locations.',
  folder_status: 'See which folder gave no evidence.', choose_valid_line: 'Choose a line within the file.',
};
/** The gap says why the evidence is missing, and the same evidence can be missing for several reasons. */
const UNREAD: Partial<Record<ClaimGap, string>> = {
  budget: 'A limit ended the read first', outside_selection: 'It may be outside the selected locations', unsupported_format: 'It may be in a format that AIRK does not read',
};
const SOUGHT: Record<MissingKind, string> = {
  definition: 'A definition', unique_definition: 'The one definition', target_end: 'The other end', consumer: 'A consumer', end_to_end_test: 'An end-to-end test', test: 'A test',
  assertion: 'An assertion', requirement: 'A requirement', binding: 'What the name refers to', condition: 'The condition', trace_step: 'A step of the trace', coverage: 'Part of the selection',
  line_out_of_range: 'The line', renamed_import: 'Uses under a renamed import',
};
/** Title and body when an empty Map change result is due to a requested line past the end of the file. */
function lineOutOfRangeParts(item: MissingEvidence): { title: string; text: string } {
  if (item.line_limit) {
    const { path, total_lines } = item.line_limit;
    if (total_lines === 0) return { title: `The indexed copy of ${path} has no lines`, text: 'Choose another file or target, or refresh the index if the file changed.' };
    if (total_lines === 1) return { title: `The indexed copy of ${path} has only 1 line`, text: 'Choose line 1, or refresh the index if the file changed.' };
    return { title: `The indexed copy of ${path} has only ${total_lines} lines`, text: `Choose a line from 1 to ${total_lines}, or refresh the index if the file changed.` };
  }
  return { title: MISSING.line_out_of_range, text: RESOLVE[item.check] ?? '' };
}
export function missingText(item: MissingEvidence, status?: ReadStatus | null): string {
  if (item.evidence === 'line_out_of_range') {
    const { title, text } = lineOutOfRangeParts(item);
    return text ? `${title}. ${text}` : `${title}.`;
  }
  if (item.evidence === 'renamed_import' && item.renamed_import) {
    const place = status && status.members.length > 1
      ? `${folderName(status, item.renamed_import.at.index_id)}:${item.renamed_import.at.path}`
      : item.renamed_import.at.path;
    return `${MISSING.renamed_import}. See ${place}, line ${item.renamed_import.line}.`;
  }
  const { gap, evidence, check } = item;
  const unread = UNREAD[gap], what = SOUGHT[evidence] ?? 'Some evidence';
  const said = unread ? `${what} was not settled. ${unread}` : gap === 'conflicting' ? `${what} is not settled: the sources disagree` : MISSING[evidence] ?? 'Some evidence is missing';
  return `${said}. ${RESOLVE[check] ?? ''}`.trim();
}
export function lineOutOfRangeEmpty(missing: readonly MissingEvidence[]): { title: string; text: string } | null {
  const found = missing.find(item => item.evidence === 'line_out_of_range');
  return found ? lineOutOfRangeParts(found) : null;
}

const PROPERTIES: Record<Property, string> = {
  language: 'Language', framework: 'Framework', sdk: 'SDK', declared_version: 'Declared version', resolved_version: 'Resolved version',
  entry_point: 'Entry point', build_target: 'Build target', test_command: 'Test command', test_file: 'Test file', prerequisite: 'Prerequisite',
  guidance_status: 'Guidance', requirement_id: 'Requirement', requirement_location: 'Place to look',
};
export const propertyText = (property: Property): string => PROPERTIES[property] ?? 'Property';
/** A document that may hold requirements. It is a place to look and never a requirement: AIRK did not read it here. */
export const isLead = ({ statement }: Claim): boolean => statement.kind === 'property' && statement.property === 'requirement_location';
export function claimText(claim: Claim): string {
  const { statement } = claim;
  if (isLead(claim)) return `May hold requirements. AIRK did not read it for this overview: ${claim.subject.at.path}`;
  if (statement.kind === 'property') return `${propertyText(statement.property)}: ${claim.basis === 'unknown' ? 'unknown' : statement.value}`;
  const condition = !statement.condition ? '' : ` when ${statement.condition}`;
  return `${relationText(statement.relation)} ${targetText(statement.target)}${condition}`;
}
export const CLAIM_GAPS: Record<ClaimGap, string> = {
  no_supporting_evidence: 'no supporting evidence', conflicting: 'the sources disagree', ambiguous: 'more than one reading fits',
  outside_selection: 'outside the selected locations', unsupported_format: 'in a format that AIRK does not read', budget: 'cut off by a limit',
};
export const UNAVAILABLE: Record<UnavailableKind, string> = {
  notes: 'speaker notes', chart: 'chart text', image_text: 'text in images', header: 'the column header', cells: 'some cells', formula: 'a formula',
};

export type FilterField = 'categories' | 'exclude_categories' | 'languages' | 'extensions' | 'exclude_extensions';
export type Chip = { field: FilterField; value: string; label: string };
/** One removable chip per active file filter. */
export function filterChips(filters: ResultFilters): Chip[] {
  const chips = (field: FilterField, values: readonly string[] | undefined, label: (value: string) => string): Chip[] =>
    (values ?? []).map(value => ({ field, value, label: label(value) }));
  const category = (value: string) => CATEGORIES[value as ResultCategory] ?? value;
  return [
    ...chips('categories', filters.categories, value => `Only ${category(value)}`),
    ...chips('exclude_categories', filters.exclude_categories, value => `Exclude ${category(value)}`),
    ...chips('languages', filters.languages, value => `Only ${value}`),
    ...chips('extensions', filters.extensions, value => `Only ${value}`),
    ...chips('exclude_extensions', filters.exclude_extensions, value => `Exclude ${value}`),
  ];
}
const HIDDEN: Record<ResultCategory, string> = {
  code: 'code', tests: 'tests', configuration: 'configuration', documents: 'documents', misc: 'other files',
};
/** The native notice that a filter hides evidence, or null. */
export function hiddenText(categories: readonly ResultCategory[] | undefined, active: number): string | null {
  if (!categories?.length) return null;
  return `${active === 1 ? 'This filter hides' : 'These filters hide'} ${listOf(categories.map(value => HIDDEN[value] ?? 'other files'))}.`;
}
const HIDDEN_ROLES: Record<ChangeRole, string> = {
  edit_site: 'edit sites', requirement: 'requirements', test: 'tests', possible_consumer: 'possible consumers', compatibility: 'compatibility questions',
};
export function hiddenRolesText(hidden: number, roles: readonly ChangeRole[], active: number): string | null {
  if (hidden === 0) return null;
  const what = roles.length ? ` ${listOf(roles.map(role => HIDDEN_ROLES[role] ?? 'other results'))}` : ` ${plural(hidden, 'result')}`;
  return `${active === 1 ? 'This filter hides' : 'These filters hide'}${what}.`;
}

export type Problem = {
  /** `revoked` clears evidence. `changed` keeps it, marked. */
  kind: 'revoked' | 'changed' | 'where' | 'input' | 'not_served' | 'failed';
  title: string; text: string; candidates?: string[];
  /** The candidate names the folder of a typed path, not a new base. */
  qualify?: true;
  action: 'retry' | 'where' | 'reload' | 'groups' | 'diagnostics' | 'refresh' | 'locate' | null;
};
const PLACES: Record<string, [string, string]> = {
  scope_required: ['Choose where to search', 'Your question is kept.'],
  scope_name_unknown: ['This folder or group is not available', 'It may have been renamed or removed. Choose where to search.'],
  scope_name_ambiguous: ['More than one folder or group has this name', 'Choose the one you mean.'],
  location_folder_required: ['More than one folder holds this path', 'Choose the folder you mean.'],
  location_malformed: ['AIRK cannot read these locations', 'Choose them again.'],
  location_not_found: ['A selected location is not in the index', 'It may have moved or been removed. Choose where to search.'],
  left_out_for_size: ['A selected location was left out of the index', 'The index was over a size limit, so AIRK left out this folder. Choose where to search, or change the exclusions of the folder in Admin.'],
  repository_not_found: ['A selected folder is not a repository', 'Choose the whole folder instead, or another repository.'],
  repository_unresolved: ['AIRK cannot tell where this repository ends', 'Choose the whole folder instead, or refresh the index.'],
  selection_empty: ['Nothing is left to search', 'The exclusions remove every selected location.'],
  brief_scope_too_large: ['These locations do not fit one briefing', 'Choose fewer locations, or read the overview on this page.'],
  agent_scope_too_large: ['Too many locations are selected', 'Choose fewer locations.'],
};
export const FOLDER_SAVE_TITLE = 'AIRK is saving a change to your folders or access';
export const FOLDER_SAVE_TEXT = 'Try again in a few seconds.';
export const FOLDER_LIST_CHANGED_TEXT = 'The folder list changed. Reload it, then try again.';
export const READ_INTERRUPTED_TITLE = 'The read was interrupted';
export const READ_INTERRUPTED_TEXT = 'Run a new read.';
export const START_FAILED_TITLE = 'AIRK could not start reading this folder';
export const START_FAILED_TEXT = 'On a Mac, check whether macOS is asking for access, then try again.';
export const POLICY_APPLYING_TEXT = 'AIRK is applying a change to this folder. Try again when its job has finished.';

const BUSY: Record<string, string> = {
  registry_busy: 'The service is busy', queue_full: 'The service is busy',
  catalog_connection_busy: 'The service is busy', catalog_clock_pending: 'The service is busy',
};
const detailsOf = (details: unknown): { kind?: unknown; names?: unknown; what?: unknown } =>
  typeof details === 'object' && details !== null ? details : {};
function candidatesOf(details: unknown): string[] {
  const { kind, names } = detailsOf(details);
  return kind === 'candidates' && Array.isArray(names) ? names.filter((name): name is string => typeof name === 'string') : [];
}

/** How long the service asks to wait, in words. */
const waitText = (milliseconds: number | undefined): string => milliseconds === undefined ? 'Try again in a moment.'
  : milliseconds <= 1_000 ? 'Try again in a second.' : `Try again in ${plural(Math.ceil(milliseconds / 1_000), 'second')}.`;
/** What a failed read means to the user. `what` names the reading, for example "Overview". */
export function problemOf(failure: HostFailure, what: string): Problem | null {
  switch (failure.kind) {
    case 'cancelled': return null;
    case 'not_served': return { kind: 'not_served', title: `${what} is not yet available`,
      text: 'The AIRK service on this computer does not serve it yet. Find still works.', action: null };
    case 'cut_off': return { kind: 'revoked', title: READ_INTERRUPTED_TITLE, text: READ_INTERRUPTED_TEXT, action: 'retry' };
    case 'signed_out': return { kind: 'revoked', title: 'This page is signed out', text: 'Run airk open workbench to open it again.', action: null };
    case 'unreachable': return { kind: 'failed', title: 'The service did not answer',
      text: 'If it is stopped, run airk service start. Then try again.', action: 'retry' };
    default: break;
  }
  const { code, retryable, retryAfterMs } = failure;
  if (code === 'catalog_admission_pending') return { kind: 'failed', title: FOLDER_SAVE_TITLE, text: FOLDER_SAVE_TEXT, action: 'retry' };
  if (code === 'policy_applying') return { kind: 'failed', title: 'AIRK is applying a change to this folder', text: 'Try again when its job has finished.', action: 'retry' };
  if (code === 'project_restart_backoff') return { kind: 'failed', title: START_FAILED_TITLE, text: START_FAILED_TEXT, action: 'retry' };
  if (code === 'read_interrupted') return { kind: 'revoked', title: READ_INTERRUPTED_TITLE, text: READ_INTERRUPTED_TEXT, action: 'retry' };
  if (code === 'catalog_revision_changed') return { kind: 'changed', title: 'The folder list changed', text: 'Reload it, then try again.', action: 'reload' };
  if (code === 'scoped_read_unavailable') return { kind: 'revoked', title: 'These locations are no longer available',
    text: 'Access was removed or the index is gone. The evidence was removed from this page.', action: 'where' };
  if (code === 'read_context_changed') return detailsOf(failure.details).what === 'scope'
    ? { kind: 'revoked', title: 'The selected locations changed', text: 'The earlier evidence was removed from this page.', action: 'reload' }
    : { kind: 'changed', title: 'The index changed', text: 'Load the current results.', action: 'reload' };
  if (code === 'stale_continuation') return { kind: 'changed', title: 'The index changed', text: 'Load the current results.', action: 'reload' };
  if (code === 'continuation_invalid' || code === 'continuation_mismatch') return { kind: 'changed',
    title: 'This list of results expired', text: 'Load the results again.', action: 'reload' };
  if (code === 'group_review_required') return { kind: 'where', title: 'This group needs review',
    text: 'A folder in the group changed. Review the group before you search it.', action: 'groups' };
  if (code === 'invalid_arguments') return { kind: 'input', title: 'AIRK cannot read this question',
    text: 'Change the question or the filters.', action: null };
  const place = PLACES[code];
  if (place) {
    const candidates = candidatesOf(failure.details);
    return { kind: 'where', title: place[0], text: place[1], action: 'where', ...(candidates.length ? { candidates } : {}),
      ...(code === 'location_folder_required' ? { qualify: true as const } : {}) };
  }
  if (code === 'index_unavailable') return { kind: 'failed', title: 'The index is not ready', text: `A first index may still be building. Diagnostics shows its progress.${retryable ? ` ${waitText(retryAfterMs)}` : ''}`, action: retryable ? 'retry' : 'diagnostics' };
  if (code === 'read_attempt_expired') return { kind: 'failed', title: 'The read ran out of time',
    text: 'Try again, or search fewer locations.', action: 'retry' };
  const busy = BUSY[code];
  if (busy && retryable) return { kind: 'failed', title: busy, text: waitText(retryAfterMs), action: 'retry' };
  if (retryable) return { kind: 'failed', title: `${what} did not finish`, text: `The service says that this can pass. ${waitText(retryAfterMs)}`, action: 'retry' };
  // The service says that the same request fails again, so no button offers it.
  return { kind: 'failed', title: `${what} failed`, text: 'The same request would fail again. Diagnostics shows the state of the service.', action: 'diagnostics' };
}
/** Why one source has no preview, and what to do about it. */
const SOURCE_PROBLEMS: Record<string, [string, string, Problem['action']]> = {
  source_missing: ['Original unavailable', 'The file was moved or deleted after it was indexed. Find it, then refresh the index.', 'locate'],
  source_unverified: ['Original not checked', 'AIRK could not compare the indexed text with the file, so the text is not shown.', 'retry'],
  stale: ['Saved file changed', 'The file changed after it was indexed. Refresh the index to read its current text.', 'refresh'],
  unsupported_format: ['No preview for this format', 'Open the original to read it.', null],
  use_file_tools: ['No preview for this file', 'Open the original to read it.', null],
  originating_index_required: ['AIRK cannot tell which folder holds this file', 'Search again, then open the result.', null],
  scope_refused: ['This file is outside the selected locations', 'Its text is not shown.', 'where'],
};
export function previewProblem(failure: HostFailure): Problem | null {
  const known = failure.kind === 'refused' ? SOURCE_PROBLEMS[failure.code] : undefined;
  return known ? { kind: 'failed', title: known[0], text: known[1], action: known[2] } : problemOf(failure, 'The preview');
}

const UNSUPPORTED_GIT_LAYOUT = 'AIRK cannot use exclusions with this Git folder layout yet, so it did not index the folder. Remove the exclusions of this folder to index it.';
const GIT_FAILURES = new Map([
  ['ignore_control_git_reference', 'AIRK could not check the Git link of this worktree or submodule, so it did not index the folder. Run git status there to see if the link is broken.'],
  ['ignore_control_git_layout', UNSUPPORTED_GIT_LAYOUT],
  ['ignore_control_git_name_equivalence', 'AIRK cannot use exclusions with this Git folder yet, because the names of its folders contain letters that AIRK cannot compare safely. AIRK did not index the folder.'],
  ['ignore_control_git_unreadable', 'AIRK could not read the Git files of this folder. Another program may be using them. Try again shortly.'],
]);

export const gitFailureText = (code: string | null): string | null => code === null ? null : GIT_FAILURES.get(code) ?? null;

/** Why a refresh did not end well, from the code of its job. Null when the code says nothing more. */
const JOB_FAILURES: Record<string, string> = {
  source_unavailable: 'its files could not be read', protected_source_boundary: 'it holds a location that AIRK must not read',
  project_unavailable: 'AIRK no longer has this folder', folder_missing: 'AIRK no longer has this folder',
};
export const jobFailureText = (code: string | null): string | null => code === null ? null : JOB_FAILURES[code] ?? null;
export const PHASES: Record<RefreshPhase, string> = {
  starting: 'starting', discovering: 'looking for files', extracting: 'reading files', preparing: 'preparing the index', publishing: 'saving the index',
  embedding: 'preparing for search', verifying: 'checking the index', recovering: 'recovering the index', retiring: 'cleaning up', finished: 'finishing',
};
export const REFRESH_STATES: Record<RefreshState, string> = {
  waiting: 'Waiting', asked: 'Starting', queued: 'Queued', running: 'Refreshing', done: 'Finished', failed: 'Failed', cancelled: 'Cancelled', unknown: 'Not known whether it ran',
};
/** One folder of a refresh. A number that the service did not report is not filled in. */
export function refreshText({ state, phase, processed, total, paused, stalled, work, unit, activity, elapsedMs, idleMs }: RefreshFolder): string {
  const parts = [REFRESH_STATES[state]];
  if (state === 'queued' && (work === 'applying_exclusion' || activity === 'applying_exclusion')) {
    parts.push('applying an exclusion');
  }
  if (state === 'running') {
    if (paused) parts.push('paused');
    else if (stalled || (typeof idleMs === 'number' && idleMs >= 30_000)) {
      parts.push(typeof idleMs === 'number' ? `no progress for ${shortDuration(idleMs)}` : 'no progress for a while');
    }
    if (work === 'applying_exclusion' || activity === 'applying_exclusion') parts.push('applying an exclusion');
    else if (phase) parts.push(PHASES[phase] ?? 'working');
    if (processed !== null && (processed > 0 || ((unit === 'files_read' || phase === 'extracting') && total !== null))) {
      if (unit === 'changes_prepared') {
        parts.push(`${plural(processed, 'change')} prepared`);
      } else if (unit === 'changes_committed') {
        parts.push(total === null ? `${plural(processed, 'change')} saved` : `${processed.toLocaleString('en-US')} of ${plural(total, 'change')} saved`);
      } else if (unit === 'excluded_files_removed') {
        const verb = phase === 'publishing' ? 'removed' : 'processed';
        parts.push(total === null ? `${plural(processed, 'excluded file')} ${verb}` : `${processed.toLocaleString('en-US')} of ${plural(total, 'excluded file')} ${verb}`);
      } else if (unit === 'objects_checked') {
        parts.push(total === null ? `${plural(processed, 'object')} checked` : `${processed.toLocaleString('en-US')} of ${plural(total, 'object')} checked`);
      } else if (unit === 'objects_reclaimed') {
        parts.push(`${plural(processed, 'object')} reclaimed`);
      } else {
        parts.push(total === null ? `${plural(processed, 'file')}, total not known yet` : `${processed.toLocaleString('en-US')} of ${plural(total, 'file')}`);
      }
    }
    if (typeof elapsedMs === 'number') parts.push(`running for ${shortDuration(elapsedMs)}`);
  }
  return parts.join(' · ');
}

/** Short enough to read. The full revision is in Details and in every copy. */
export const shortRevision = (revision: string): string => (/([0-9a-f]{7,})$/.exec(revision)?.[1] ?? revision).slice(0, 7);
