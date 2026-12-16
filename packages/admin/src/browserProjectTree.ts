// SPDX-License-Identifier: Apache-2.0
import type { IndexWatchState } from '../../contracts-gen/i3';
import type { ProjectTreeNode } from '../../ui/src/workbench/projectTree';
import { rootWriteAccess, type SearchCoverage, type WriteAccess } from '../../ui/src/workbench/search';
import type { QualifiedOrigin } from '../../vscode/src/explorerSearch';
import type { KnownSpace } from './recordBrowser';

/** `hash` is of the content that the person saw or chose. */
export type TreeFile = {path:string; indexedPath:string; origin:QualifiedOrigin; hash?:string};
export type TreePage = {status:string; files:TreeFile[];cursor?:string;publication?:string;partial?:boolean;problem?:string;loading?:boolean};
export type TreeSearch = {label:string;index:string;root?:string;file?:TreeFile};
export type TreeBranch = {index:string;root?:string;file?:TreeFile;label:string;missing:boolean};

const watchLabels:Record<IndexWatchState,string> = {watching:'Watching',paused:'Watch paused',not_watching:'Not watching',unavailable:'Watch unavailable'};
export function watchLabel(state:unknown) {
  return typeof state==='string' && Object.hasOwn(watchLabels,state) ? watchLabels[state as IndexWatchState] : undefined;
}

export function browserTreeNodes(project:KnownSpace, access:WriteAccess, pageFor:(index:string)=>TreePage|undefined, watchFor:(index:string)=>string|undefined, opened:ReadonlySet<string>, coverage: readonly SearchCoverage[] = [], directFiles = false) {
  const branches=new Map<string,TreeBranch>();
  const nodes:ProjectTreeNode[]=project.members.map(member=>{
    const page=pageFor(member.id);
    const search=coverage.find(row=>row.indexId===member.id);
    const observation=watchFor(member.id) ?? (member.state==='catalogued' && member.roots.some(root=>!root.missing) ? 'Reading watch status…' : 'Watch unavailable');
    if (directFiles && member.roots.length === 1) {
      const root = member.roots[0];
      const missing = root.missing || member.state === 'missing';
      branches.set(member.id, { index: member.id, root: root.id, label: member.name, missing });
      const files = page?.files.filter(file => file.origin.source_root_id === root.id).map(file => {
        const fileId = JSON.stringify([member.id, root.id, file.path, file.origin.publication.token]);
        branches.set(fileId, { index: member.id, root: root.id, file, label: file.path, missing: false });
        return { id: fileId, kind: 'file' as const, label: file.path, status: 'indexed' };
      });
      return {
        id: member.id, kind: 'index', label: member.name, path: root.missing ? undefined : root.path, search,
        status: root.missing ? 'Source unavailable' : page?.status ?? member.state,
        watchLabel: opened.has(member.id) ? observation : undefined,
        children: opened.has(member.id) ? (root.missing ? [] : files ?? []) : undefined,
        more: opened.has(member.id) && !!page?.cursor && !root.missing,
        partial: opened.has(member.id) && (root.missing || !!page?.partial),
        problem: opened.has(member.id) ? page?.problem : undefined,
        loading: opened.has(member.id) ? page?.loading : undefined,
      };
    }
    branches.set(member.id,{index:member.id,label:member.name,missing:member.state==='missing'});
    const children=member.roots.map(root=>{
      const label=root.path.split(/[\\/]/).filter(Boolean).at(-1) || root.path;
      const id=JSON.stringify([member.id,root.id]);
      branches.set(id,{index:member.id,root:root.id,label,missing:root.missing || member.state==='missing'});
      const files=page?.files.filter(file=>file.origin.source_root_id===root.id).map(file=>{
        const fileId=JSON.stringify([member.id,root.id,file.path,file.origin.publication.token]);
        branches.set(fileId,{index:member.id,root:root.id,file,label:file.path,missing:false});
        return {id:fileId,kind:'file' as const,label:file.path,status:'indexed'};
      });
      return {id,kind:'root' as const,label,search,path:root.missing ? undefined : root.path,children:root.missing?[]:files,
        status:root.missing?'Source unavailable':page?.status,more:!!page?.cursor && !root.missing,
        partial:root.missing || page?.partial,problem:page?.problem,loading:page?.loading};
    });
    // A single root carries the same canonical write badge as the agent panel.
    const states=new Set(member.roots.filter(root=>!root.missing).map(root=>rootWriteAccess(root.path,access)));
    const status=states.size===1?[...states][0]:states.has('writable') || states.has('partly writable')?'partly writable':member.state;
    const path=children.length===1 && !member.roots[0].missing?children[0].path:undefined;
    return {id:member.id,kind:'index',label:member.name,path,search,status:path?member.state:status,
      watchLabel:opened.has(member.id) ? observation : undefined,
      children:opened.has(member.id) ? children : undefined};
  });
  return {nodes,branches};
}
