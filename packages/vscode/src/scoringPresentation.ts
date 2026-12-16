// SPDX-License-Identifier: Apache-2.0
import type { ScoredSearchPosition, WorkbenchContextSelection, WorkbenchScoringStatus, WorkbenchSearchScoring } from './generated/i3';

const object = (value: unknown): Record<string, unknown> => value && typeof value === 'object'
    && !Array.isArray(value) ? value as Record<string, unknown> : {};

const oneOf = (value: unknown, choices: readonly string[]) => typeof value === 'string' && choices.includes(value);

export function nativeScoringStatus(value: unknown): WorkbenchScoringStatus | undefined {
    const status = object(value);
    if (status.schema !== 'airk.workbench.scoring-status/3' || typeof status.model !== 'string' || !status.model
        || typeof status.model_revision !== 'string' || !/^[a-f0-9]{40}$/.test(status.model_revision)
        || typeof status.catalog_sha256 !== 'string' || !/^[a-f0-9]{64}$/.test(status.catalog_sha256)
        || typeof status.configuration_revision !== 'string' || !/^(absent|[a-f0-9]{16})$/.test(status.configuration_revision)
        || typeof status.search_enabled !== 'boolean' || typeof status.screen_context_enabled !== 'boolean' || typeof status.ordinary_retrieval !== 'boolean'
        || !oneOf(status.verification, ['unchecked', 'verified', 'missing', 'integrity_failed'])
        || !(status.target === null || oneOf(status.target, ['x86_64-pc-windows-msvc', 'x86_64-unknown-linux-gnu', 'aarch64-apple-darwin', 'x86_64-apple-darwin']))
        || !(status.availability === null || oneOf(status.availability, ['unavailable', 'unverified', 'verified']))) return undefined;
    return value as WorkbenchScoringStatus;
}

export const VERIFIED_SCORING_LABEL = "Verified: matches this build's fingerprints";
export const SCORING_RELEVANCE = 'Reranking results may vary with the query, indexed content, and scoring model.';

export function scoringStatusFacts(status: WorkbenchScoringStatus): [string, string][] {
    const verify = {
        verified: VERIFIED_SCORING_LABEL,
        unchecked: 'Pending file verification',
        missing: 'Built-in files missing',
        integrity_failed: 'Failed: files differ from this build',
    } satisfies Record<WorkbenchScoringStatus['verification'], string>;
    return [
        ['Built-in model', status.model],
        ['Verification', verify[status.verification]],
        ['CPU scorer', status.availability === null ? 'Idle' : { verified: 'Ready', unverified: 'Unverified', unavailable: 'Unavailable' }[status.availability]],
        ['Search reranking', (status.search_enabled ? 'on' : 'off') + ' (default on)'],
        ['Screen context selection', (status.screen_context_enabled ? 'on' : 'off') + ' (default on)'],
    ];
}

export function scoringStatusLines(status: WorkbenchScoringStatus): string[] {
    return [...scoringStatusFacts(status).map(([label, value]) => label + ' ' + value), SCORING_RELEVANCE];
}

/** Match native item identities against the draft that produced this preview. */
export function nativeContextSelection(value: unknown, draftIds?: ReadonlySet<string>): WorkbenchContextSelection | undefined {
    if (value == null) return undefined;
    const selection = object(value), scoring = object(selection.scoring);
    const ids = (v: unknown): v is string[] => Array.isArray(v) && new Set(v).size === v.length
        && v.every(id => typeof id === 'string' && /^[a-f0-9]{32}$/.test(id) && (!draftIds || draftIds.has(id)));
    if (!ids(selection.ordinary_selected_item_ids) || !(scoring.state === 'disabled'
        || scoring.state === 'ordinary' && typeof scoring.reason === 'string' && /^[a-z_]{1,40}$/.test(scoring.reason)
        || scoring.state === 'scored' && ids(scoring.ranked_item_ids) && scoring.ranked_item_ids.length > 0
            && typeof scoring.ordinary_count === 'number' && Number.isSafeInteger(scoring.ordinary_count)
            // The scored prefix may stop early at the time limit (decision 86).
            && scoring.eligible_count === Math.min(10, scoring.ordinary_count)
            && scoring.ranked_item_ids.length <= scoring.eligible_count
            && scoredTokens(scoring.scored_query_tokens, 256)
            && (scoring.truncated == null || Array.isArray(scoring.truncated)
                && ids(scoring.truncated.map(row => object(row).item_id))
                && scoring.truncated.every(row => (scoring.ranked_item_ids as unknown[]).includes(object(row).item_id)
                    && object(row).scored_passage_tokens != null && scoredTokens(object(row).scored_passage_tokens, 509)))
            && typeof scoring.profile_sha256 === 'string' && /^[a-f0-9]{64}$/.test(scoring.profile_sha256))) {
        throw new Error('Screen context selection does not match this preview.');
    }
    return value as WorkbenchContextSelection;
}

export function contextScoringLines(selection: WorkbenchContextSelection | null | undefined,
    title: (id: string) => string | undefined): string[] {
    if (!selection) return [];
    const { scoring, ordinary_selected_item_ids } = selection;
    const names = (ids: string[]) => ids.map((id, position) => title(id) || 'Excerpt ' + (position + 1)).join(', ') || 'None';
    const ordinary = 'Unscored selection: ' + names(ordinary_selected_item_ids) + '.';
    if (scoring.state === 'disabled') return ['Screen context scoring is off.', ordinary];
    if (scoring.state === 'ordinary') {
        const reason = scoring.reason === 'timed_out' ? 'did not finish in time' : 'was unavailable';
        return ['Using the unscored selection because local scoring ' + reason + '.', ordinary];
    }
    const notes = scoringCoverageNotes('screen_context', scoring.ranked_item_ids.length, scoring.eligible_count,
        (scoring.truncated ?? []).map(row => [names([row.item_id]), row.scored_passage_tokens]), scoring.scored_query_tokens);
    return [['Scored ' + scoring.ranked_item_ids.length + ' of ' + scoring.ordinary_count
        + ' eligible screen items, in relevance order: ' + names(scoring.ranked_item_ids) + '.', ...notes].join(' '), ordinary];
}

/** An absent count, or a whole number of scored tokens within the model input. */
export function scoredTokens(value: unknown, most: number): boolean {
    return value == null || typeof value === 'number' && Number.isSafeInteger(value) && value >= 1 && value <= most;
}

/**
 * The coverage disclosures shown with a scored result (decision 86). The
 * sentences match the native owner, `coverage_notes` in airk-core.
 */
export function scoringCoverageNotes(purpose: 'search' | 'screen_context', scored: number, eligible: number,
    shortened: readonly (readonly [string, number])[], queryTokens?: number | null): string[] {
    const notes: string[] = [];
    if (scored < eligible) {
        notes.push('Scored ' + scored + ' of the first ' + eligible + (purpose === 'search'
            ? ' results before the time limit; the rest are in ordinary order.'
            : ' screen items before the time limit; the rest are unscored.'));
    }
    if (shortened.length) {
        notes.push('Long passages were scored on their first tokens: '
            + shortened.map(([name, tokens]) => name + ' (' + tokens + ' tokens)').join(', ') + '.');
    }
    if (queryTokens != null) notes.push('The query was scored on its first ' + queryTokens + ' tokens.');
    return notes;
}

/**
 * Why results are in index order, for the closed Details line of a search. A reply says nothing about scoring while
 * the setting is off, so the setting itself is read then. A search by document name never uses the model.
 */
export function unscoredReason(kind: string, scoring: WorkbenchSearchScoring | undefined, status: WorkbenchScoringStatus | undefined): string | undefined {
    if (!scoring) return kind !== 'documents' && status?.search_enabled === false ? 'local scoring is off' : undefined;
    if (scoring.state !== 'ordinary') return undefined;
    return scoring.reason === 'timed_out' ? 'scoring did not finish in time'
        : scoring.reason === 'insufficient_host_memory' ? 'scoring needs more memory' : 'local scoring was unavailable';
}

export const unscoredSentence = (reason: string): string => 'Showing index order because ' + reason + '.';

export function searchScoringSummary(scoring: WorkbenchSearchScoring): string {
    if (scoring.state === 'ordinary') return unscoredSentence(unscoredReason('passages', scoring, undefined)!);
    const count = scoring.scored.length;
    return count + ' of ' + scoring.ordinary_count + ' passages scored'
        + (count < scoring.eligible_count ? ' before the time limit.' : '.');
}

/** The per-result disclosure beside a score, or nothing when the whole passage was scored. */
export function searchScoreLabel(position: ScoredSearchPosition, decimals: number): string {
    return 'Relevance ' + position.score.toFixed(decimals) + ' · position before scoring ' + position.ordinary_rank
        + scoredPassageNote(position.scored_passage_tokens);
}
export function scoredPassageNote(tokens: number | null | undefined): string {
    return tokens == null ? '' : ' · scored on the first ' + tokens + ' tokens';
}
