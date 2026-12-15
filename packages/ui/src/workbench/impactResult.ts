// SPDX-License-Identifier: Apache-2.0
// The rows of an Impact result, and where each one can be read. A path on its own does not say which version of which
// folder it belongs to, so a row has a source only when the native reply names the version and the folder is not in doubt.
import { agentFactRequest, agentFactView, nativeRefusal, type AgentFactView } from '../../../vscode/src/agentFacts';
import { presentError, type NativeDiagnostic } from '../errorCatalog';
import { presentationComponents } from '../presentation';
import type * as shown from './impactTypes';
import { array, fields, relativePath, string, type SearchCitation } from './search';

/** The project that was read, with the source folders of each index. */
export type ImpactProject = { readonly id: string; readonly members: readonly { readonly id: string; readonly name: string; readonly roots: readonly { readonly id: string; readonly missing?: boolean }[] }[] };
export type ImpactSource = SearchCitation;
export type ImpactTask = shown.ImpactTask;
export type ImpactRow = shown.ImpactRow<ImpactSource>;
export type ImpactView = shown.ImpactView<ImpactSource>;
export type ImpactRefusal = { path: string; error: Record<string, unknown> };

const line = (value: unknown) => typeof value === 'number' && Number.isSafeInteger(value) && value > 0 ? value : undefined;
const REVISION = /^airk-r1:[a-f0-9]{32}:(?:0|[1-9][0-9]{0,19}):[a-f0-9]{64}$/;

/** The folder and the indexed version that a reply was read from, if the reply settles both. */
function custody(project: ImpactProject, index: string, payload: Record<string, unknown>) {
    const member = project.members.find(entry => entry.id === index), roots = member?.roots ?? [];
    const revision = [payload.revision, fields(payload.publication).token].map(string).find(value => REVISION.test(value));
    const observed = fields(array(fields(payload.scope_observation).members).map(fields).find(entry => entry.index_id === index)).source_root_ids;
    if (!member || !revision || roots.length !== 1 || roots[0].missing) return undefined;
    return observed !== undefined && (array(observed).length !== 1 || array(observed)[0] !== roots[0].id) ? undefined : { member, root: roots[0].id, revision };
}

/** Where a row can be read: a place in one indexed version. Without lines it is the file. */
export function impactSource(project: ImpactProject, index: string, payload: Record<string, unknown>, input: { path: unknown; range?: unknown }): ImpactSource | undefined {
    const held = custody(project, index, payload), path = relativePath(input.path), range = fields(input.range);
    if (!held || !path) return undefined;
    const start = line(range.start), end = line(range.end) ?? start;
    if (input.range !== undefined && (!start || !end || end < start)) return undefined;
    const at = { start: start ?? 1, end: end ?? 1 };
    return { key: JSON.stringify([index, held.root, path, held.revision, at.start, at.end, null]), indexId: index, indexName: held.member.name, rootId: held.root,
        projects: [project.id], path, relative: path, revision: held.revision, range: at, title: path, label: '', kind: 'Passage', sourceState: 'document', text: '' };
}

/** The sources of the first section of a Related code reply, in the order in which the view shows its rows. */
export const relatedSources = (project: ImpactProject, index: string, payload: Record<string, unknown>): (ImpactSource | undefined)[] =>
    array(payload.locations).map(fields).map(entry => entry.range === undefined ? undefined : impactSource(project, index, payload, { path: entry.path, range: entry.range }));

/** Everything that the reads of the changed files found, with the reads that were refused. */
export function impactRows(project: ImpactProject, index: string, files: readonly Record<string, unknown>[]): { rows: ImpactRow[]; refused: ImpactRefusal[]; cuts: string[] } {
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
    const files = new Set(rows.filter(row => row.kind === 'related').map(row => row.source?.path ?? row.location.replace(/:\d+(–\d+)?$/, ''))), listed = files.size;
    changed.forEach(path => files.delete(path));
    const found = files.size === 1 ? '1 related file found.' : files.size ? files.size + ' related files found.'
        : `No related files found${listed ? ' outside the changed files' : ''}.`;
    const names = outside.length > 3 ? outside.length + ' other folders' : outside.length < 2 ? outside.join('') : outside.slice(0, -1).join(', ') + ' and ' + outside.at(-1);
    return names ? `${found} ${names} ${outside.length === 1 ? 'was' : 'were'} outside this read scope.` : found;
}

const changeNames: Record<string, string> = {
    modified: 'Modified', added: 'Added', deleted: 'Deleted', renamed: 'Renamed', untracked: 'Untracked', conflicted: 'Conflict',
};
export const CHANGE_KINDS: readonly (readonly [string, string])[] = Object.entries(changeNames).filter(([kind]) => kind !== 'renamed');

export const diagnosticOf = (error: Record<string, unknown>): NativeDiagnostic => ({ code: string(error.code), class: string(error.class), retryable: error.retryable === true,
    retry_after_ms: typeof error.retry_after_ms === 'number' ? error.retry_after_ms : undefined });

/** Why AIRK refused a read of `target`, and what to do about it. An agent tool that is off is turned on in one place only. */
export function impactRefusal(error: NativeDiagnostic, target: string): string {
    if (error.code === 'tool_disabled') {
        return `Impact checks are off for ${target}. In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings.`;
    }
    const result = presentError(error, { action: 'reading this evidence', target, area: 'evidence', dispatch: 'read' });
    return [result.message, result.nextStep, result.retryAfterSeconds ? 'Try again in ' + result.retryAfterSeconds + ' seconds.' : '']
        .filter(Boolean).join(' ');
}

function readUnavailable(file: Record<string, unknown>): boolean {
    return array(file.reads).some(read => {
        const response = fields(fields(read).response), status = fields(fields(response.structuredContent).read).status;
        return response.isError === true || typeof status === 'string' && status !== 'content' && status !== 'not_modified';
    });
}


/** `files` are those of every page that was read, and `reply` is the last page. */
export function impactView({ task, project, index, files, reply }: {
    task: ImpactTask; project: ImpactProject; index: string; files: readonly Record<string, unknown>[]; reply: Record<string, unknown>;
}): ImpactView {
    const name = project.members.find(member => member.id === index)?.name ?? 'the selected folder';
    const { rows, refused, cuts } = impactRows(project, index, files);
    const refusals = [...new Set(refused.map(({ path, error }) => impactRefusal(diagnosticOf(error), error.code === 'tool_disabled' ? name : path)))];
    const outside = project.members.filter(member => member.id !== index).map(member => member.name);
    const source = (file: Record<string, unknown>) => {
        const info = array(file.reads).map(fields).find(read => string(fields(read.request).tool).replace(/^airk_/, '') === 'file_info' && fields(fields(read.request).arguments).path === file.path);
        const payload = fields(fields(fields(info).response).structuredContent);
        return typeof payload.indexed_lines === 'number' && payload.indexed_lines > 0 ? impactSource(project, index, payload, { path: file.path }) : undefined;
    };
    return {
        task, rows, cuts: cuts.length > 0, proposed: reply.candidate_basis === 'static_candidates',
        ...(task === 'impact' ? { status: impactSummary(rows, files.map(file => string(file.path)), outside) }
            : task === 'tests' ? { status: rows.length ? 'Test candidates are listed below. None of them was run.' : 'No test candidates found.' } : {}),
        ...(typeof reply.total === 'number' ? { total: reply.total } : {}),
        files: files.map(file => ({ path: string(file.path), change: changeNames[string(fields(file.change).change)] ?? 'Change unavailable',
            observation: file.test_candidate === true ? 'Test candidate · Not run' : readUnavailable(file) ? 'Some checks unavailable' : 'Indexed evidence read', source: source(file) })),
        ...(reply.read_errors === true || files.some(readUnavailable) ? { problem: `Some files could not be read in ${name}. ${refusals.join(' ') || 'Check the paths, then read them again.'}` } : {}),
    };
}

type Child<N> = N | string | null;
type View<N> = (tag: string, attributes: Record<string, unknown> | null, ...children: Child<N>[]) => N;

export function impactResultComponents<N>(h: View<N>, text: (value: string) => Child<N> = value => value) {
    const ui = presentationComponents<N>(h);
    /** The tables of one read. `open` offers the file of a row that names a place in an indexed version. */
    function ImpactResult<S extends { readonly key: string; readonly path: string }>({ view, opening, open }: { view: shown.ImpactView<S>; opening?: string; open(source: S, lines: boolean): void }): N[] {
        const button = (source: S | undefined, lines: boolean) => !source ? '' : h('button', { type: 'button', class: 'wk-link', 'aria-label': 'Open file ' + source.path,
            disabled: opening !== undefined, onClick: () => open(source, lines) }, opening === source.key ? 'Opening file…' : 'Open file');
        const impact = view.task === 'impact';
        return [
            view.status ? h('p', { key: 'status', role: 'status', class: view.rows.length && !view.problem ? 'wk-said' : undefined }, view.status) : null,
            view.problem ? h('div', { key: 'problem', class: 'coverage', role: 'alert' }, view.problem) : null,
            view.task !== 'changes' && view.rows.length ? ui.CompactTable({
                label: impact ? 'Related files' : 'Covering tests', rows: view.rows.map((row, key) => ({ ...row, key })), key: row => String(row.key),
                columns: [
                    { label: impact ? 'Related file' : 'Test file', cell: row => h('span', null, text(row.location), ...(row.title !== row.location && !row.location.startsWith(row.title) ? [' · ', text(row.title)] : [])) },
                    { label: 'Why it appears', cell: row => text(row.why) },
                    { label: 'Source', cell: row => button(row.source, true) },
                ],
            }) : null,
            view.cuts && view.task !== 'changes' ? h('p', { key: 'cuts', role: 'status' }, 'Some evidence was omitted or could not be checked. See Details for the limits of this result.') : null,
            view.total !== undefined ? h('p', { key: 'shown' }, `Showing ${view.files.length} of ${view.total} supplied files.`) : null,
            ui.CompactTable({
                label: 'Changed files', rows: view.files, key: file => file.path,
                columns: [
                    { label: 'File', cell: file => text(file.path || 'Unavailable file') },
                    { label: 'Change', cell: file => file.change },
                    { label: 'Observation', cell: file => file.observation },
                    { label: 'Source', cell: file => button(file.source, false) },
                ],
            }),
            view.proposed ? h('p', { key: 'proposed' }, 'Proposed tests are marked Not run.') : null,
        ].filter((node): node is N => node !== null);
    }
    return { ImpactResult };
}
