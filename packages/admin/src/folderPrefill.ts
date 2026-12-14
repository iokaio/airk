// SPDX-License-Identifier: Apache-2.0
// `airk open --page index-library` names a folder (`--for-folder`) or an index
// (`--show-index`) in the fragment, which the browser never sends. A folder only
// fills in Add a folder, and an index only opens its page.
import { absoluteRoot } from '../../ui/src/workbench/search';

import { INDEX_LIBRARY, PROJECTS } from './browserRoutes';
import { isCatalogId } from './operations';

/** The one parameter of a fragment. Any other shape gives none. */
function only(hash: string, page: string, key: string): string | undefined {
  const prefix = `#${page}?`;
  if (!hash.startsWith(prefix)) return undefined;
  const query = hash.slice(prefix.length);
  try { decodeURIComponent(query); } catch { return undefined; }
  const entries = [...new URLSearchParams(query)];
  const [found, value] = entries.length === 1 ? entries[0] : [];
  return found === key ? value : undefined;
}

/** The folder named by `#index-library?root=<folder>`. Any other parameter, a
 * repeated, empty or malformed root, or a relative path gives none. */
export function folderPrefill(hash: string): string | undefined {
  const folder = only(hash, 'index-library', 'root');
  return absoluteRoot(folder) !== undefined ? folder : undefined;
}

/** The index named by `#index-library?index=<name or ID>`. */
export function shownIndex(hash: string): string | undefined {
  const name = only(hash, 'index-library', 'index');
  return name?.trim() && name.length <= 512 ? name : undefined;
}

/** The project named by `#projects?project=<ID>`. */
export function shownProject(hash: string): string | undefined {
  const id = only(hash, 'projects', 'project');
  return id !== undefined && isCatalogId('prj_', id) ? id : undefined;
}

/** Whether the fragment names something for this page to open once, and then leaves the address. */
export function opensOnce(path: string, hash: string): boolean {
  return path === INDEX_LIBRARY && (folderPrefill(hash) ?? shownIndex(hash)) !== undefined
    || path === PROJECTS && shownProject(hash) !== undefined;
}
