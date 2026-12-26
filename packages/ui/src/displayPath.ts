// SPDX-License-Identifier: Apache-2.0
// Windows extended-length paths (`\\?\C:\…`, `\\?\UNC\server\share\…`) written
// the way people write and paste them. Volume GUID paths (`\\?\Volume{…}\…`)
// and POSIX paths stay unchanged.

/** Strips Windows' `\\?\` prefix from drive and UNC paths while leaving Volume GUID and POSIX paths whole. */
export function displayPath(path: string): string {
  if (path.slice(0, 8).toUpperCase() === '\\\\?\\UNC\\') return '\\\\' + path.slice(8);
  if (path.startsWith('\\\\?\\') && /^[A-Za-z]:(?:[\\/]|$)/.test(path.slice(4))) return path.slice(4);
  return path;
}
