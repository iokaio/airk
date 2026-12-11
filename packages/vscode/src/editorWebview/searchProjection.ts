// SPDX-License-Identifier: Apache-2.0
import { absoluteRoot, array, fields, outlineHeadings, passageTitle, publicationNotice, projectDocuments, projectPassages, relativePath, rootKey, string,
    type SearchCitation, type SearchIndex, type SourceFolder, type SourceScope } from '../../../ui/src/workbench/search';
export { codeCoverageReasons, nativeCodeLocation, publicationNotice, searchCoverageReason, searchMemberCoverage, searchMemberPacket, searchMemberSummary, workerStartRefusal } from '../../../ui/src/workbench/search';
export { appendEvent, emptyTranscript } from '../../../ui/src/workbench/turnTranscript';
export { turnActivityPage } from '../../../ui/src/workbench/turnActivity';
export { confirmedDisposition, dispositionLabels } from '../../../ui/src/workbench/disposition';
import type { PassageIndex, ReadOutline } from '../workbench/searchProjection';
import type { SearchLocation, SearchState } from '../workbench/contracts';
import { createNameResolver } from '../../../ui/src/nameResolver';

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

export async function projectEditorPassages(payload: Record<string,unknown>, indexes: readonly PassageIndex[], query: string,
    generation: number, readOutline: ReadOutline, check: () => void): Promise<Pick<SearchState,'coverage'|'partial'|'results'|'outlineEntries'|'outlineNotes'|'searchLimitNote'>> {
    const selected = indexes.map(indexedSources);
    const projected = projectPassages(payload,selected,query);
    const outlineNotes: string[] = [];
    const outlines = new Map<string, SearchCitation[]>();
    for (const hit of projected.citations) {
        const key = JSON.stringify([hit.indexId,hit.rootId,hit.relative,hit.revision,hit.projects]);
        let facts = outlines.get(key);
        if (!facts) {
            check();
            try {
                const outline = await readOutline(hit.indexId,hit.projects,hit.path,hit.revision);
                check();
                const names = projectDocuments(outline,[selected.find(index=>index.id===hit.indexId)!]);
                facts = names.citations;
                if (names.partial) outlineNotes.push('Partial source outline · '+hit.relative);
            } catch {
                check();
                facts=[];
                outlineNotes.push('Source outline unavailable · '+hit.relative);
            }
            outlines.set(key,facts);
        }
        hit.title = passageTitle(hit,facts);
    }
    const vector = array(fields(payload.publication_vector).members).map(fields);
    const results = projected.citations.map((hit,order):SearchLocation => {
        const index = selected.find(index=>index.id===hit.indexId)!;
        const head=vector.find(row=>row.index_id===hit.indexId);
        if (!head || publicationNotice(head)) throw Error('Could not verify the selected index publication. Try again.');
        const publication = fields(head.publication);
        if (publication.token!==hit.revision) throw Error('The selected indexed publication changed.');
        const pointer=string(fields(array(payload.ranking)[order]).result_pointer);
        const nativeHit=fields(pointer.slice(1).split('/').reduce<unknown>((value,part)=>Array.isArray(value)?value[Number(part)]:fields(value)[part],payload));
        return {id:crypto.randomUUID().replaceAll('-',''),generation,indexId:hit.indexId,indexName:hit.indexName,
            resultPointer:pointer,locator:hit.label,root:index.roots.get(hit.rootId)!.path,
            relative:hit.path,name:hit.title,role:hit.label,contentHash:hit.hash,startLine:hit.range.start,endLine:hit.range.end,
            text:hit.excerpt ?? hit.text ?? '',sourceState:'indexed_only',coverage:projected.coverage.find(row=>row.indexId===hit.indexId)!.state,
            origin:{index_id:hit.indexId,source_root_id:hit.rootId,project_ids:[...hit.projects],
                source_relative_path:hit.relative,publication:publication as SearchLocation['origin']['publication']},
            truncated:nativeHit.truncated===true};
    });
    const inspected=[payload,...array(payload.members).map(fields).flatMap(member=>[member,fields(fields(member.result).structuredContent ?? member.result)])];
    const cutoff=inspected.some(row=>row.truncated===true || row.cutoff || row.cursor!=null || fields(row.page).cursor!=null || row.continuation_unavailable);
    const searchLimitNote=cutoff ? (payload.cursor || fields(payload.page).cursor ? 'Truncated · more results available':'Truncated · results are incomplete'):undefined;
    return {results,outlineNotes,outlineEntries:outlineHeadings(outlines.values()),searchLimitNote,partial:projected.partial || cutoff,coverage:projected.coverage.map(row=>({
        indexId:row.indexId,name:row.name,coverage:row.state,reasons:row.reasons,summary:row.summary
    }))};
}
