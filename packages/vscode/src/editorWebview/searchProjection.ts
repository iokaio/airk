// SPDX-License-Identifier: Apache-2.0
import { absoluteRoot, array, enrichPassageOutlines, fields, passageTitle, publicationNotice, projectDocuments, projectPassages, relativePath, rootKey, string,
    type SearchIndex, type SourceFolder, type SourceScope } from '../../../ui/src/workbench/search';
export { codeCoverageReasons, currentVersion, currentVersionNote, mergeCoverage, nativeCodeLocation, pageLimits, PASSAGE_OUT_OF_DATE, PASSAGE_UNCONFIRMED, publicationNotice, searchCoverageReason, searchMemberCoverage, searchMemberPacket, searchMemberSummary, VERSION_SUPERSEDED, workerStartRefusal } from '../../../ui/src/workbench/search';
export { appendEvent, emptyTranscript, turnSettled, withTurn } from '../../../ui/src/workbench/turnTranscript';
export { joinTrailPages, turnActivityPage } from '../../../ui/src/workbench/turnActivity';
export { confirmedDisposition, dispositionLabels } from '../../../ui/src/workbench/disposition';
export { CONTEXT_FULL, contextScopeNotice } from '../../../ui/src/workbench/contextList';
import type { EditorPassageProjection, PassageIndex } from '../workbench/searchProjection';
import type { ContextDraft, CoverageRow, SearchLocation, SearchState } from '../workbench/contracts';
import * as desk from './evidenceDesk';
import { contextList } from '../../../ui/src/workbench/contextList';
export { diagnosticOf, impactRefusal, impactView } from '../../../ui/src/workbench/impactResult';
import { createNameResolver } from '../../../ui/src/nameResolver';

/** The limits of the evidence list, on the items as the extension host holds them. */
export const draftItems: typeof import('../workbench/searchProjection').draftItems = contextList<ContextDraft>({
    key: item => item.id, removed: item => item.removed, pinned: item => item.pinned, mark: (item, change) => ({ ...item, ...change }) });

/** What a read gives to the Evidence page, under the same rule as in the browser. */
export const evidenceAnswer: typeof import('../workbench/searchProjection').evidenceAnswer = desk.evidenceAnswer;
export const evidenceFolderLabel: typeof import('../workbench/searchProjection').evidenceFolderLabel = desk.evidenceFolderLabel;
export const evidenceReadFailure: typeof import('../workbench/searchProjection').evidenceReadFailure = desk.evidenceReadFailure;

export function workbenchName(kind: 'index' | 'project', id: string, name: unknown): string {
    return createNameResolver([{ kind, id, name: typeof name === 'string' ? name : undefined }]).resolve(kind, id).label;
}

function indexedSources(input: PassageIndex): SearchIndex {
    const primaryRoot = absoluteRoot(input.root);
    if (!primaryRoot) throw Error('The scoped catalog returned an invalid index root.');
    const roots = new Map<string,SourceFolder>(), projects = new Map<string,SourceScope[]>();
    for (const row of input.sources) {
        const project = string(row.project_id), root = string(input.open ? row.id : row.source_root_id);
        const path = absoluteRoot(input.open ? row.canonical_path : row.original_root);
        if (row.index_id !== input.id || !path || (!input.open && !/^prj_[0-9a-f]{32}$/.test(project))
                || !/^src_[0-9a-f]{32}$/.test(root) || !Array.isArray(row.aliases)
                || !row.aliases.every(alias=>typeof alias === 'string' && /^[a-z0-9_-]{1,32}$/.test(alias))) {
            throw Error('The scoped catalog returned an invalid source.');
        }
        const folder = {path,primary:rootKey(path)===rootKey(primaryRoot),aliases:row.aliases as string[]};
        const prior = roots.get(root);
        if (prior && JSON.stringify(prior)!==JSON.stringify(folder)) throw Error('The catalog returned two paths for the same source root.');
        roots.set(root,folder);
        if (input.open) continue;
        const scope = projects.get(project) ?? [];
        for (const atom of array(row.scope).map(fields)) {
            const path = atom.path === '' && atom.kind === 'subtree' ? '' : relativePath(atom.path);
            if (atom.source_root_id!==root || path===undefined || (atom.kind!=='subtree' && atom.kind!=='exact')) {
                throw Error('The catalog returned an invalid path restriction.');
            }
            scope.push({root,kind:atom.kind,path});
        }
        projects.set(project,scope);
    }
    return {id:input.id,name:input.name,collection:input.collection,roots,projects,open:input.open};
}

type Projected = ReturnType<typeof projectPassages>;
/** A citation that was checked against the folders of this window, as a row of the list. */
function editorLocations(payload: Record<string,unknown>, selected: readonly SearchIndex[], projected: Projected, generation: number,
    native: (hit: Projected['citations'][number], order: number) => { pointer?: string; row: Record<string,unknown> }): SearchLocation[] {
    const vector = array(fields(payload.publication_vector).members).map(fields);
    return projected.citations.map((hit,order):SearchLocation => {
        const index = selected.find(index=>index.id===hit.indexId)!;
        const head=vector.find(row=>row.index_id===hit.indexId);
        if (!head || publicationNotice(head)) throw Error('Could not verify the selected index publication. Try again.');
        const publication = fields(head.publication);
        if (publication.token!==hit.revision) throw Error('The selected indexed publication changed.');
        const { pointer, row: nativeHit } = native(hit, order);
        return {id:crypto.randomUUID().replaceAll('-',''),generation,indexId:hit.indexId,indexName:hit.indexName,
            resultPointer:pointer,locator:hit.label,root:index.roots.get(hit.rootId)!.path,
            relative:hit.path,name:passageTitle(hit, []),role:hit.label,contentHash:hit.hash,startLine:hit.range.start,endLine:hit.range.end,
            text:hit.excerpt ?? hit.text ?? '',...(hit.passage && hit.text!==undefined && {passage:hit.text}),sourceState:'indexed_only',coverage:projected.coverage.find(row=>row.indexId===hit.indexId)!.state,
            origin:{index_id:hit.indexId,source_root_id:hit.rootId,project_ids:[...hit.projects],
                source_relative_path:hit.relative,publication:publication as SearchLocation['origin']['publication']},
            truncated:nativeHit.truncated===true};
    });
}
const editorCoverage = (projected: Projected): CoverageRow[] => projected.coverage.map(row => ({
    indexId: row.indexId, name: row.name, coverage: row.state, reasons: row.reasons, summary: row.summary,
}));

/** Documents that match by name. AIRK lists a name once for each place, and a place is one row here. */
export function projectEditorDocuments(payload: Record<string,unknown>, indexes: readonly PassageIndex[], generation: number): Pick<SearchState, 'results'|'coverage'|'partial'> {
    const selected = indexes.map(indexedSources), projected = projectDocuments(payload, selected);
    const places = new Map(projected.citations.map(hit => [hit.key, hit]));
    const listed = { ...projected, citations: [...places.values()] };
    return { results: editorLocations(payload, selected, listed, generation, () => ({ row: {} })).map((row, order) => ({ ...row, name: listed.citations[order].title })),
        coverage: editorCoverage(projected), partial: projected.partial };
}

export { withheldCitationOrdinals } from '../../../ui/src/workbench/recipes';

export function projectEditorPassages(payload: Record<string,unknown>, indexes: readonly PassageIndex[], query: string,
    generation: number): EditorPassageProjection {
    const selected = indexes.map(indexedSources);
    const projected = projectPassages(payload, selected, query);
    const results = editorLocations(payload, selected, projected, generation, (_hit, order) => {
        const pointer=string(fields(array(payload.ranking)[order]).result_pointer);
        return { pointer, row: fields(pointer.slice(1).split('/').reduce<unknown>((value,part)=>Array.isArray(value)?value[Number(part)]:fields(value)[part],payload)) };
    });
    const inspected=[payload,...array(payload.members).map(fields).flatMap(member=>[member,fields(fields(member.result).structuredContent ?? member.result)])];
    const cutoff=inspected.some(row=>row.truncated===true || row.cutoff || row.cursor!=null || fields(row.page).cursor!=null || row.continuation_unavailable);
    const searchLimitNote=cutoff ? (payload.cursor || fields(payload.page).cursor ? 'Truncated · more results available':'Truncated · results are incomplete'):undefined;
    return {
        results, searchLimitNote, partial: projected.partial || cutoff,
        coverage: editorCoverage(projected),
        loadOutlines: (read, current, publish) => enrichPassageOutlines(projected.citations, async (hit, retain) => {
            const outline = await read(hit.indexId, hit.projects, hit.path, hit.revision, retain);
            return projectDocuments(outline, [selected.find(index => index.id === hit.indexId)!]);
        }, current, publish),
    };
}
