// SPDX-License-Identifier: Apache-2.0
/** The installation's data location in a native starting list, if listed. */
export function dataLocationOf(listing: { entries: { path: string; airk_location?: string }[] }): string | null {
  return listing.entries.find((entry) => entry.airk_location === 'data')?.path ?? null;
}
