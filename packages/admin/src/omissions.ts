// SPDX-License-Identifier: Apache-2.0
// What indexing leaves out, in plain words: `omissions` of an index status, and
// `likely_omitted` of a folder under review. A value in another shape shows
// nothing. It never becomes a claim that nothing is left out.

type Rec = Record<string, unknown>;
const rec = (value: unknown): Rec | null =>
  typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Rec) : null;
const count = (value: unknown): number | null =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 ? value : null;
const paths = (value: unknown): string[] =>
  Array.isArray(value) ? value.filter((path): path is string => typeof path === 'string' && path !== '') : [];
const number = (value: number) => value.toLocaleString('en-US');
const filesWord = (value: number) => `${number(value)} ${value === 1 ? 'file' : 'files'}`;

type Format = { extension: string; files: number; paths: string[] };
/** Every row, or null if one of them is not a format row. */
function formatsOf(value: unknown): Format[] | null {
  if (!Array.isArray(value)) return null;
  const rows = value.map(input => {
    const row = rec(input), files = count(row?.files);
    return row === null || typeof row.extension !== 'string' || files === null ? null
      : { extension: row.extension, files, paths: paths(row.paths) };
  });
  return rows.every((row): row is Format => row !== null) ? rows : null;
}

export type LeftOut = {
  /** null when no file is left out because of its format. */
  formats: { summary: string; rows: readonly string[] } | null;
  /** Folders whose ignore rules AIRK could not read. */
  folders: readonly string[];
  /** What the lists do not say. */
  notes: readonly string[];
};

/** What the Index page lists, or null when the status reports nothing to list. */
export function leftOut(value: unknown): LeftOut | null {
  const report = rec(value), files = count(report?.files), formats = formatsOf(report?.formats);
  if (report === null || files === null || formats === null) return null;
  const folders = paths(report.withheld_folders).map(path => path === '.' ? 'The whole folder' : path);
  const unexamined = count(report.unexamined_roots) ?? 0;
  const notes = [
    ...report.truncated === true ? ['More is left out than this list shows.'] : [],
    ...unexamined > 0 ? [unexamined === 1 ? 'AIRK has not finished checking one of its folders.'
      : `AIRK has not finished checking ${number(unexamined)} of its folders.`] : [],
  ];
  if (files === 0 && folders.length === 0 && notes.length === 0) return null;
  return {
    formats: files === 0 ? null : {
      summary: files === 1 ? '1 file has a format that AIRK cannot read as text.'
        : `${number(files)} files have formats that AIRK cannot read as text.`,
      rows: formats.map(({ extension, files: held, paths: examples }) => {
        const name = extension === '' ? 'Other files' : `.${extension}`;
        return `${name}: ${filesWord(held)}${examples.length === 0 ? ''
          : `${examples.length < held ? ', such as ' : ', '}${examples.join(', ')}`}`;
      }),
    },
    folders, notes,
  };
}

/** One sentence or two for the review of a new folder, or null when the review reports no counts. */
export function likelyLeftOut(value: unknown): string | null {
  const report = rec(value);
  if (report?.state === 'unavailable') return 'AIRK could not check this before indexing.';
  const files = count(report?.files), formats = formatsOf(report?.formats);
  if (report === null || files === null || formats === null || !['complete', 'partial'].includes(String(report.state))) return null;
  const partial = report.state === 'partial';
  if (files === 0) {
    return partial ? 'None found so far, judged from file names. AIRK did not look through everything.'
      : 'Probably none, judged from file names.';
  }
  const named = formats.map(({ extension, files: held }) => `${number(held)} ${extension === '' ? 'other' : `.${extension}`}`);
  if (report.truncated === true) named.push('and other formats');
  return `${partial ? 'At least' : 'About'} ${filesWord(files)} (${named.join(', ')}). This is judged from file names, so the number can change.`
    + (partial ? ' AIRK did not look through everything.' : '');
}