// SPDX-License-Identifier: Apache-2.0
export function counted(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? '' : 's'}`;
}

export function searchCounts(results: number, roots: number): string {
  return counted(results, 'result') + ' from the index, across ' + counted(roots, 'root');
}
