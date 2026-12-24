// SPDX-License-Identifier: Apache-2.0
// Where a file of an editor is in the approved folders, and Map change for one
// place in it: its folder, its target and what the saved index covers.
import { readableFolderPath } from '../../../admin/src/folderPicker';
import { below } from '../../../admin/src/manage/catalog';
import type { ActiveSource, FolderScope, HostReply, Opening, ScopeList, SourceRoot } from '../../../ui/src/evidence/host';
import { selectorPath } from '../../../ui/src/evidence/locator';
import { listOf } from '../../../ui/src/evidence/words';
import type { ActiveFile, SourceSelection } from '../views/protocol';

type Place = { folder: FolderScope; root: SourceRoot; path: string };
/** The approved folders that hold `file` by the longest source root. More than one holds it when they have the same root.
 * Windows writes some approved roots in the long form with `\\?\`, and an editor does not. */
function placesOf(file: string, { folders }: ScopeList): readonly Place[] {
  const plain = readableFolderPath(file);
  const all = folders.flatMap(folder => folder.roots.flatMap(root => { const path = below(readableFolderPath(root.path), plain); return path === null || path === '' ? [] : [{ folder, root, path }]; }));
  // The shorter the rest of the path, the longer the root, however the root is written.
  const nearest = Math.min(...all.map(place => place.path.length));
  return all.filter(place => place.path.length === nearest);
}
const locationOf = ({ folder, root, path }: Place) => ({ index_id: folder.id, source_root_id: root.id, path });
export function activeSourceOf(file: ActiveFile | null, scopes: ScopeList | null): ActiveSource | null {
  const places = file && scopes ? placesOf(file.path, scopes) : [];
  return places.length === 1 ? { at: locationOf(places[0]!), unsaved: file!.unsaved } : null;
}

export function openingFor(source: SourceSelection, scopes: HostReply<ScopeList>): Opening {
  const where = `${source.name}:${source.line}`;
  if (scopes.kind !== 'ok') return { tab: 'map', base: null, note: `AIRK could not read your folders, so it did not map ${where}. Try again.` };
  const places = placesOf(source.path, scopes.value), [first] = places;
  if (!first) {
    return { tab: 'map', base: null, note: scopes.value.complete ? `${source.name} is not in an approved folder. Add its folder in Admin, then map the change.`
      : `AIRK could not read all of your folders, so it did not find the folder of ${source.name}. Choose it under Where to search.` };
  }
  const spelled = places.map(place => selectorPath(locationOf(place), scopes.value)), path = spelled.every(name => name === spelled[0]) ? spelled[0]! : null;
  const target = source.symbol ?? (path === null ? null : `${path}:${source.line}`);
  const from = `${source.symbol === null ? 'From ' : `${source.symbol} from `}${where}.`, unsaved = source.unsaved ? ' This file has unsaved changes. The results cover the saved index, so lines can differ.' : '';
  if (places.length > 1) {
    return { tab: 'map', base: null, locations: {}, ...(target === null ? {} : { target: { kind: 'target', target } }),
      note: `${from} ${listOf(places.map(place => place.folder.name))} hold this file. Choose one under Where to search.${unsaved}` };
  }
  const base = { kind: 'named', name: `folder:${first.folder.name}` } as const;
  if (target === null) return { tab: 'map', base, locations: {}, note: `${where} is in a source folder of ${first.folder.name} that has no name. Select a symbol, then map the change.` };
  return { base, locations: {}, target: { kind: 'target', target }, note: `${from}${unsaved}` };
}
