// SPDX-License-Identifier: Apache-2.0
import type { WorkbenchContextSelection, WorkbenchScoringStatus } from './generated/i3';

const object = (value: unknown): Record<string, unknown> => value && typeof value === 'object'
    && !Array.isArray(value) ? value as Record<string, unknown> : {};

const oneOf = (value: unknown, choices: readonly string[]) => typeof value === 'string' && choices.includes(value);

export function nativeScoringStatus(value: unknown): WorkbenchScoringStatus | undefined {
    const status = object(value), route = object(status.active_route);
    if (status.schema !== 'airk.workbench.scoring-status/2' || typeof status.model !== 'string' || !status.model
        || typeof status.model_revision !== 'string' || !/^[a-f0-9]{40}$/.test(status.model_revision)
        || typeof status.catalog_sha256 !== 'string' || !/^[a-f0-9]{64}$/.test(status.catalog_sha256)
        || typeof status.configuration_revision !== 'string' || !/^(absent|[a-f0-9]{16})$/.test(status.configuration_revision)
        || typeof status.search_enabled !== 'boolean' || typeof status.screen_context_enabled !== 'boolean' || typeof status.ordinary_retrieval !== 'boolean'
        || !oneOf(status.verification, ['unchecked', 'verified', 'missing', 'integrity_failed'])
        || !(status.target === null || oneOf(status.target, ['x86_64-pc-windows-msvc', 'x86_64-unknown-linux-gnu', 'aarch64-apple-darwin', 'x86_64-apple-darwin']))
        || !(status.active_route === null || oneOf(route.backend, ['cpu', 'cuda', 'd3d12', 'vulkan', 'metal'])
            && oneOf(route.vendor, ['nvidia', 'radeon', 'intel', 'apple', 'other'])
            && oneOf(route.availability, ['unavailable', 'unverified', 'verified']))) return undefined;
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
    const route = status.active_route;
    const backend = { cpu: 'CPU', cuda: 'NVIDIA CUDA', d3d12: 'WebGPU (D3D12)', vulkan: 'WebGPU (Vulkan)', metal: 'Metal' };
    return [
        ['Built-in model', status.model],
        ['Revision', status.model_revision],
        ['Verification', verify[status.verification]],
        ['Active route', !route ? 'No active route' : route.backend === 'cpu' ? 'CPU' : backend[route.backend] + ' · shape helpers on CPU'],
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
            && scoring.ranked_item_ids.length <= 8 && typeof scoring.ordinary_count === 'number'
            && Number.isSafeInteger(scoring.ordinary_count) && scoring.ordinary_count >= scoring.ranked_item_ids.length
            && typeof scoring.profile_sha256 === 'string' && /^[a-f0-9]{64}$/.test(scoring.profile_sha256))) {
        throw new Error('Screen context selection does not match this preview.');
    }
    return value as WorkbenchContextSelection;
}

export function contextScoringLines(selection: WorkbenchContextSelection | null | undefined,
    title: (id: string) => string | undefined): string[] {
    if (!selection) return [];
    const { scoring, ordinary_selected_item_ids } = selection;
    const names = (ids: string[]) => ids.map(id => {
        const label = title(id);
        return label ? label + ' (' + id + ')' : id;
    }).join(', ') || 'None';
    const ordinary = 'Unscored selection: ' + names(ordinary_selected_item_ids) + '.';
    if (scoring.state === 'disabled') return ['Screen context scoring is off.', ordinary];
    if (scoring.state === 'ordinary') {
        const reason = scoring.reason === 'timed_out' ? 'missed its deadline (timed_out)' : 'was unavailable (' + scoring.reason + ')';
        return ['Using the unscored selection because local scoring ' + reason + '.', ordinary];
    }
    return ['Scored ' + scoring.ranked_item_ids.length + ' of ' + scoring.ordinary_count
        + ' eligible screen items, in relevance order: ' + names(scoring.ranked_item_ids) + '.', ordinary];
}
