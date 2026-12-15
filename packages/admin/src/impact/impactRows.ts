// SPDX-License-Identifier: Apache-2.0
// The rows of an Impact result, and where each one can be read. A path on its own does not say which version of which
// folder it belongs to, so a row has a source only when the native reply names the version and the folder is not in doubt.
import { agentFactRequest, agentFactView, nativeRefusal, type AgentFactView } from '../../../vscode/src/agentFacts';
import { array, fields, relativePath, string, type SearchCitation } from '../../../ui/src/workbench/search';
import type { KnownSpace } from '../recordBrowser';

export type ImpactSource = SearchCitation;
export type ImpactRow = { title: string; location: string; why: string; kind: 'related' | 'test'; source?: ImpactSource };
export type ImpactRefusal = { path: string; error: Record<string, unknown> };

const line = (value: unknown) => typeof value === 'number' && Number.isSafeInteger(value) && value > 0 ? value : undefined;
const REVISION = /^airk-r1:[a-f0-9]{32}:(?:0|[1-9][0-9]{0,19}):[a-f0-9]{64}$/;

/** The folder and the indexed version that a reply was read from, if the reply settles both. */
function custody(project: KnownSpace, index: string, payload: Record<string, unknown>) {
    const member = project.members.find(entry => entry.id === index), roots = member?.roots ?? [];
    const revision = [payload.revision, fields(payload.publication).token].map(string).find(value => REVISION.test(value));
    const observed = fields(array(fields(payload.scope_observation).members).map(fields).find(entry => entry.index_id === index)).source_root_ids;
    if (!member || !revision || roots.length !== 1 || roots[0].missing) return undefined;
    return observed !== undefined && (array(observed).length !== 1 || array(observed)[0] !== roots[0].id) ? undefined : { member, root: roots[0].id, revision };
}

/** Where a row can be read: a place in one indexed version. Without lines it is the file. */
export function impactSource(project: KnownSpace, index: string, payload: Record<string, unknown>, input: { path: unknown; range?: unknown }): ImpactSource | undefined {
    const held = custody(project, index, payload), path = relativePath(input.path), range = fields(input.range);
    if (!held || !path) return undefined;
    const start = line(range.start), end = line(range.end) ?? start;
    if (input.range !== undefined && (!start || !end || end < start)) return undefined;
    const at = { start: start ?? 1, end: end ?? 1 };
    return { key: JSON.stringify([index, held.root, path, held.revision, at.start, at.end, null]), indexId: index, indexName: held.member.name, rootId: held.root,
        projects: [project.id], path, relative: path, revision: held.revision, range: at, title: path, label: '', kind: 'Passage', sourceState: 'document', text: '' };
}

/** The sources of the first section of a Related code reply, in the order in which the view shows its rows. */
export const relatedSources = (project: KnownSpace, index: string, payload: Record<string, unknown>): (ImpactSource | undefined)[] =>
    array(payload.locations).map(fields).map(entry => entry.range === undefined ? undefined : impactSource(project, index, payload, { path: entry.path, range: entry.range }));

/** Everything that the reads of the changed files found, with the reads that were refused. */
export function impactRows(project: KnownSpace, index: string, files: readonly Record<string, unknown>[]): { rows: ImpactRow[]; refused: ImpactRefusal[]; cuts: string[] } {
    const rows: ImpactRow[] = [], refused: ImpactRefusal[] = [], cuts = new Set<string>();
    for (const file of files) {
        for (const read of array(file.reads).map(fields)) {
            const response = fields(read.response), payload = fields(response.structuredContent), tool = string(fields(read.request).tool).replace(/^airk_/, '');
            const path = string(file.path), error = fields(payload.error);
            if (response.isError === true || nativeRefusal(payload)) {
                refused.push({ path, error });
                continue;
            }
            if (tool !== 'related_code' && tool !== 'covering_tests') continue;
            const view: AgentFactView = agentFactView(agentFactRequest({ read: tool === 'related_code' ? 'related' : 'tests', path }), payload);
            view.cuts.forEach(text => cuts.add(text));
            const sources = tool === 'related_code' ? relatedSources(project, index, payload) : [];
            view.sections.slice(0, tool === 'related_code' ? 2 : 1).forEach((section, position) => {
                const test = tool === 'covering_tests' || position === 1;
                section.rows.forEach((row, at) => rows.push({ title: row.title, location: row.location ?? row.title, kind: test ? 'test' : 'related',
                    why: [test ? 'Covers ' + path : '', ...row.lines].filter(Boolean).join(' · ') || row.tags.join(' · '), source: test ? undefined : sources[at] }));
            });
        }
    }
    const seen = new Set<string>();
    return { refused, cuts: [...cuts], rows: rows.filter(row => {
        const key = JSON.stringify([row.kind, row.location, row.title, row.why]);
        return !seen.has(key) && !!seen.add(key);
    }) };
}

/** How many other files the rows name, and which folders the read did not cover. */
export function impactSummary(rows: readonly ImpactRow[], changed: readonly string[], outside: readonly string[]): string {
    const files = new Set(rows.filter(row => row.kind === 'related').map(row => row.source?.path ?? row.location.replace(/:\d+(–\d+)?$/, '')));
    changed.forEach(path => files.delete(path));
    const found = files.size === 1 ? '1 related file found.' : (files.size || 'No') + ' related files found.';
    const names = outside.length > 3 ? outside.length + ' other folders' : outside.length < 2 ? outside.join('') : outside.slice(0, -1).join(', ') + ' and ' + outside.at(-1);
    return names ? `${found} ${names} ${outside.length === 1 ? 'was' : 'were'} outside this read scope.` : found;
}
