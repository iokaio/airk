// SPDX-License-Identifier: Apache-2.0
// `airk open --page index-library --for-folder <folder>` names its folder in
// the fragment, which the browser never sends. It only fills in Add a folder.
import { absoluteRoot } from '../../ui/src/workbench/search';

const PREFIX = '#index-library?';

/** The folder named by `#index-library?root=<folder>`. Any other parameter, a
 * repeated, empty or malformed root, or a relative path gives none. */
export function folderPrefill(hash: string): string | undefined {
  if (!hash.startsWith(PREFIX)) return undefined;
  const query = hash.slice(PREFIX.length);
  try { decodeURIComponent(query); } catch { return undefined; }
  const entries = [...new URLSearchParams(query)];
  const [key, folder] = entries.length === 1 ? entries[0] : [];
  return key === 'root' && absoluteRoot(folder) !== undefined ? folder : undefined;
}
