// SPDX-License-Identifier: Apache-2.0
// Original positions, written the way a person would look them up, and the read
// that shows the evidence around one of them.
import { displayPath } from '../displayPath';
import type { ScopeList } from './host';
import type { DocumentLocation, EvidenceCitation, Location, ReadInput } from './wire';

export { displayPath };

/** A cited place, or a whole file when the match has no exact position. `spelled` is the reply's own name for the file in a request. */
export type Source = Omit<EvidenceCitation, 'location'> & { location: DocumentLocation | null; spelled?: string };

const span = (start: number, end: number) => start === end ? `${start}` : `${start}–${end}`;

/** `87–89`, `Payouts!D18`, `slide 4`: the position without the file name. */
export function positionText(location: DocumentLocation | null, cells?: string | null): string {
  if (location === null) return '';
  if ('Lines' in location) return span(location.Lines.start, location.Lines.end);
  if ('Block' in location) return `paragraph ${location.Block.number}`;
  if ('Slide' in location) return `slide ${location.Slide.number}`;
  if ('TableRow' in location) return `table ${location.TableRow.table}, row ${location.TableRow.row}`;
  if ('WorksheetRow' in location) {
    const { sheet, row } = location.WorksheetRow;
    return cells ? `${sheet}!${cells}` : `${sheet}, row ${row}`;
  }
  const { region } = location.Mapped;
  return region.kind === 'notebook_cell'
    ? `cell ${region.position}, lines ${span(region.local_start_line, region.local_end_line)}`
    : 'code embedded in this file';
}

/** Where a place inside a script or a notebook is, in words. Null for a location that a read can select. */
export function mappedText(location: DocumentLocation | null): string | null {
  if (location === null || !('Mapped' in location)) return null;
  const { region } = location.Mapped, bytes = region.original_spans.map(({ start, end }) => `${start.toLocaleString('en-US')} to ${end.toLocaleString('en-US')}`).join(', ');
  const where = bytes ? ` (bytes ${bytes} of the file)` : '';
  return region.kind === 'notebook_cell' ? `The cited text is in cell ${region.position} of this notebook, lines ${span(region.local_start_line, region.local_end_line)} of the cell${where}.`
    : `The cited text is code that is embedded in this file${where}.`;
}

export const fileName = (path: string): string => path.slice(path.lastIndexOf('/') + 1) || path;

/** `src/csv.rs:87–89` for lines, `Payments.xlsx · Payouts!D18` for everything else. */
export function citationText(citation: Pick<Source, 'at' | 'location' | 'cells'>, full = true): string {
  const name = full ? citation.at.path : fileName(citation.at.path);
  if (citation.location === null) return name;
  const position = positionText(citation.location, citation.cells);
  return 'Lines' in citation.location ? `${name}:${position}` : `${name} · ${position}`;
}

/** The identity of a citation: the same file, content and position. Never shown. */
export const citationKey = (citation: Source): string => JSON.stringify([
  citation.at.index_id, citation.at.source_root_id, citation.at.path, citation.content_hash, citation.location,
  citation.cells ?? null,
]);

export const sameFile = (a: Location, b: Location): boolean =>
  a.index_id === b.index_id && a.source_root_id === b.source_root_id && a.path === b.path;

/** The service writes the folder's own root as an empty path. A request names it `.`. */
export const isRoot = (at: Location): boolean => at.path === '';

const rootOf = (at: Location, scopes: ScopeList | null) => scopes?.folders.find(folder => folder.id === at.index_id)?.roots.find(root => root.id === at.source_root_id);
/**
 * How a request names a file: relative to its folder, `@alias/…` below an additional root. Null when the folder
 * list does not hold the root, or the root has no name of its own. The primary root is never assumed.
 */
export function selectorPath(at: Location, scopes: ScopeList | null): string | null {
  const root = rootOf(at, scopes);
  if (!root || !root.primary && root.alias === null) return null;
  if (root.primary) return isRoot(at) ? '.' : at.path;
  return isRoot(at) ? `@${root.alias}` : `@${root.alias}/${at.path}`;
}
/** User-facing label for an additional root (`@alias` or `additional root N`), or null for a primary or unknown root. */
export function additionalRootLabel(at: Location, scopes: ScopeList | null): string | null {
  const folder = scopes?.folders.find(item => item.id === at.index_id);
  const root = folder?.roots.find(item => item.id === at.source_root_id);
  if (!folder || !root || root.primary) return null;
  if (root.alias !== null) return `@${root.alias}`;
  const index = folder.roots.filter(item => !item.primary).findIndex(item => item.id === root.id);
  return `additional root ${index + 1}`;
}
/** The path as it is written in a copy or label. A file of a root without a known alias still gets a distinct label. */
export function writtenPath(source: Pick<Source, 'at' | 'spelled'>, scopes: ScopeList | null): string {
  if (source.spelled) return source.spelled;
  const selected = selectorPath(source.at, scopes);
  if (selected !== null) return selected;
  const extra = additionalRootLabel(source.at, scopes);
  if (extra !== null) return isRoot(source.at) ? extra : `${source.at.path} (${extra})`;
  return `${source.at.path} (in another source root)`;
}
/** `citationText` using the root-qualified written path when a file belongs to an additional root. */
export function writtenCitationText(citation: Pick<Source, 'at' | 'location' | 'cells' | 'spelled'>, scopes: ScopeList | null): string {
  return citationText({ ...citation, at: { ...citation.at, path: writtenPath(citation, scopes) } }, true);
}

/** The absolute path on this computer, or null when the host did not name the root. */
export function absolutePath(at: Location, scopes: ScopeList | null): string | null {
  const root = rootOf(at, scopes)?.path;
  if (!root) return null;
  if (isRoot(at)) return root;
  const separator = root.includes('\\') ? '\\' : '/';
  return `${root.replace(/[\\/]+$/, '')}${separator}${at.path.split('/').join(separator)}`;
}

/** The absolute path on this computer in normal display form, without `\\?\` on drive or UNC roots. */
export function displayAbsolutePath(at: Location, scopes: ScopeList | null): string | null {
  const raw = absolutePath(at, scopes);
  return raw === null ? null : displayPath(raw);
}

export type CellPosition = { column: number; row: number };
const columnNumber = (letters: string): number =>
  [...letters.toUpperCase()].reduce((value, letter) => value * 26 + letter.charCodeAt(0) - 64, 0);
export function columnLetters(column: number): string {
  let rest = column, letters = '';
  while (rest > 0) {
    const digit = (rest - 1) % 26;
    letters = String.fromCharCode(65 + digit) + letters;
    rest = (rest - 1 - digit) / 26;
  }
  return letters;
}
export function parseCell(cell: string): CellPosition | null {
  const match = /^([A-Za-z]{1,3})([1-9]\d{0,6})$/.exec(cell);
  return match ? { column: columnNumber(match[1]!), row: Number(match[2]) } : null;
}
export function parseRange(range: string): { from: CellPosition; to: CellPosition } | null {
  const [first, last = first] = range.split(':');
  const from = first === undefined ? null : parseCell(first), to = last === undefined ? null : parseCell(last);
  return from && to && from.column <= to.column && from.row <= to.row ? { from, to } : null;
}
const cellText = ({ column, row }: CellPosition) => `${columnLetters(column)}${row}`;

const CONTEXT_LINES = 2;
const LONGEST_PREVIEW = 1_990;
/** The last row and column of a worksheet. The service refuses a range beyond them. */
const LAST_ROW = 1_048_576, LAST_COLUMN = 16_384;
/**
 * The read that previews one citation: the cited lines with two around them, or the cited cells with one row
 * above and below and one column to the left. The locator itself is never changed. Null when the file cannot
 * be named in a request.
 */
export function previewInput(citation: Source, folder: string | null, scopes: ScopeList | null): ReadInput | null {
  const path = citation.spelled ?? selectorPath(citation.at, scopes);
  if (path === null) return null;
  const file: ReadInput = { ...(folder === null ? {} : { folder }), path };
  const { location, cells } = citation;
  if (location === null) return file;
  if ('Lines' in location) {
    const { start, end } = location.Lines;
    return { ...file, lines: { start: Math.max(1, start - CONTEXT_LINES), end: Math.min(end + CONTEXT_LINES, start + LONGEST_PREVIEW) } };
  }
  if ('Block' in location) return { ...file, block: location.Block.number };
  if ('Slide' in location) return { ...file, slide: location.Slide.number };
  if ('TableRow' in location) return { ...file, table: location.TableRow.table, row: location.TableRow.row };
  if ('WorksheetRow' in location) {
    const { sheet, row } = location.WorksheetRow, range = cells ? parseRange(cells) : null;
    if (range === null) return { ...file, sheet, row };
    const from = { column: Math.max(1, range.from.column - 1), row: Math.max(1, range.from.row - 1) };
    const to = { column: Math.min(range.to.column, LAST_COLUMN), row: Math.min(range.to.row + 1, LAST_ROW) };
    return { ...file, sheet, range: `${cellText(from)}:${cellText(to)}` };
  }
  // A place inside a script or a notebook has no selector. The preview reads the file and says where the place is.
  return file;
}
