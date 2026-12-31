// SPDX-License-Identifier: Apache-2.0
// Which approved folder an editor window has open. The paths are only compared.

/** A path as two programs may spell it. A Windows drive ignores the case. */
function spelled(path: string): string {
  const plain = path.replace(/\\/g, '/').replace(/\/+$/, '');
  return /^[a-z]:/i.test(plain) ? plain.toLowerCase() : plain;
}
/** The approved folder that is an open folder of the editor, or that holds one. The deepest one wins, and the first open folder that has one. */
export function folderOf(open: readonly string[], folders: readonly { id: string; path: string }[]): string | null {
  for (const path of open.map(spelled)) {
    const [holds] = folders.map(folder => ({ id: folder.id, own: spelled(folder.path) }))
      .filter(({ own }) => own !== '' && (path === own || path.startsWith(own + '/')))
      .sort((one, other) => other.own.length - one.own.length);
    if (holds) return holds.id;
  }
  return null;
}
