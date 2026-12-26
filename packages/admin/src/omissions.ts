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
const linksWord = (value: number) => `${number(value)} ${value === 1 ? 'link' : 'links'}`;

/**
 * Formats that are never plain text (binary documents, images, audio, video,
 * archives, programs/libraries/databases, and fonts). Every other omitted file
 * may be non-UTF-8 text, so status surfaces advise saving it as UTF-8 if it is
 * a text file. Sorted lowercase ASCII; kept equal to `KNOWN_BINARY_EXTENSIONS`
 * in `crates/airk-core/src/omitted_files.rs`.
 */
export const KNOWN_BINARY_EXTENSIONS = [
  '7z', 'a', 'aac', 'aif', 'aiff', 'apk', 'app', 'avi', 'avif', 'bmp', 'bz2', 'cab', 'class',
  'cur', 'deb', 'dll', 'dmg', 'doc', 'docm', 'docx', 'dot', 'dotm', 'dotx', 'dylib', 'ear',
  'eot', 'epub', 'exe', 'flac', 'flv', 'gif', 'gz', 'heic', 'heif', 'ico', 'iso', 'jar', 'jpeg',
  'jpg', 'jxl', 'lib', 'lz4', 'm4a', 'm4v', 'mid', 'midi', 'mkv', 'mov', 'mp3', 'mp4', 'mpeg',
  'mpg', 'msi', 'o', 'odp', 'ods', 'odt', 'oga', 'ogg', 'opus', 'otf', 'pdb', 'pdf', 'png',
  'pot', 'potm', 'potx', 'pps', 'ppsm', 'ppsx', 'ppt', 'pptm', 'pptx', 'psd', 'pyc', 'pyo',
  'rar', 'rpm', 'so', 'sqlite', 'sqlite3', 'tar', 'tgz', 'tif', 'tiff', 'ttc', 'ttf', 'vsix',
  'war', 'wasm', 'wav', 'webm', 'webp', 'whl', 'wma', 'wmv', 'woff', 'woff2', 'xls', 'xlsb',
  'xlsm', 'xlsx', 'xlt', 'xltm', 'xltx', 'xz', 'zip', 'zst',
] as const;

const KNOWN_BINARY = new Set<string>(KNOWN_BINARY_EXTENSIONS);
const isKnownBinaryExtension = (extension: string): boolean => extension !== '' && KNOWN_BINARY.has(extension.toLowerCase());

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
  formats: { summary: string; rows: readonly string[]; tip: string | null } | null;
  /** Folders whose ignore rules AIRK could not read. */
  folders: readonly string[];
  /** Files held by another program during the last complete scan. */
  inUse: { summary: string; paths: readonly string[]; truncated: boolean; note: string | null } | null;
  /** Symbolic links and Windows junctions skipped during the last complete scan. */
  skippedLinks: { summary: string; paths: readonly string[]; truncated: boolean; note: string | null; detail: string } | null;
  /** What the lists do not say. */
  notes: readonly string[];
};

function formatSummary(files: number, formats: readonly Format[]): { summary: string; tip: string | null } {
  const hasPossibleText = formats.some(row => !isKnownBinaryExtension(row.extension));
  const hasKnownBinary = formats.some(row => isKnownBinaryExtension(row.extension));
  let summary: string;
  if (hasPossibleText && !hasKnownBinary) {
    summary = files === 1 ? '1 file could not be read as UTF-8 text.'
      : `${number(files)} files could not be read as UTF-8 text.`;
  } else if (hasPossibleText && hasKnownBinary) {
    summary = `${number(files)} files could not be read as UTF-8 text or have formats that AIRK cannot read as text.`;
  } else {
    summary = files === 1 ? '1 file has a format that AIRK cannot read as text.'
      : `${number(files)} files have formats that AIRK cannot read as text.`;
  }
  const tip = !hasPossibleText ? null
    : files === 1 ? 'If this is a text file, save it as UTF-8 and refresh so AIRK can index it.'
    : 'If these are text files, save them as UTF-8 and refresh so AIRK can index them.';
  return { summary, tip };
}

function inUseOf(value: unknown, autoRetry: boolean): LeftOut['inUse'] {
  const report = rec(value), total = count(report?.total);
  if (report === null || total === null || total === 0) return null;
  const stale = count(report.stale) ?? 0, missing = count(report.missing) ?? 0;
  const listed = Array.isArray(report.files)
    ? report.files
      .map(item => rec(item)?.path)
      .filter((path): path is string => typeof path === 'string' && path !== '')
    : [];
  const truncated = report.truncated === true;
  const detail = stale > 0 && missing === 0 ? 'kept earlier content may be out of date'
    : stale === 0 && missing > 0 ? 'not indexed yet'
    : `${number(stale)} with kept earlier content that may be out of date, ${number(missing)} not indexed yet`;
  const nextStep = autoRetry
    ? 'AIRK will retry automatically.'
    : 'Refresh the folder after you close the program.';
  return {
    summary: `${filesWord(total)} in use by another program (${detail}). ${nextStep}`,
    paths: listed,
    truncated,
    note: truncated ? 'More files are in use than this list shows.' : null,
  };
}

function skippedLinksOf(value: unknown): LeftOut['skippedLinks'] {
  const report = rec(value), total = count(report?.total);
  if (report === null || total === null || total === 0) return null;
  const folders = count(report.directories) ?? 0, files = count(report.files) ?? 0;
  const other = count(report.other) ?? Math.max(0, total - folders - files);
  const listed = paths(report.paths);
  const truncated = report.truncated === true;
  let sentence: string;
  if (folders === total && files === 0 && other === 0) {
    sentence = total === 1 ? '1 link to a folder was skipped.' : `${number(total)} links to folders were skipped.`;
  } else if (files === total && folders === 0 && other === 0) {
    sentence = total === 1 ? '1 link to a file was skipped.' : `${number(total)} links to files were skipped.`;
  } else if (folders === 0 && files === 0) {
    sentence = total === 1 ? '1 link was skipped.' : `${number(total)} links were skipped.`;
  } else {
    const parts: string[] = [];
    if (folders > 0) parts.push(`${number(folders)} to ${folders === 1 ? 'a folder' : 'folders'}`);
    if (files > 0) parts.push(`${number(files)} to ${files === 1 ? 'a file' : 'files'}`);
    if (other > 0) parts.push(`${number(other)} other`);
    sentence = `${linksWord(total)} were skipped: ${parts.join(', ')}.`;
  }
  return {
    summary: `AIRK does not follow links. ${sentence}`,
    paths: listed,
    truncated,
    note: truncated ? 'More links were skipped than this list shows.' : null,
    detail: 'Links to files that are indexed here anyway do not affect searches.',
  };
}

/** What the Index page lists, or null when the status reports nothing to list. */
export function leftOut(value: unknown, { autoRetry = true }: { autoRetry?: boolean } = {}): LeftOut | null {
  const report = rec(value), files = count(report?.files), formats = formatsOf(report?.formats);
  if (report === null || files === null || formats === null) return null;
  const folders = paths(report.withheld_folders).map(path => path === '.' ? 'The whole folder' : path);
  const inUse = inUseOf(report.in_use_files, autoRetry);
  const skippedLinks = skippedLinksOf(report.skipped_links);
  const unexamined = count(report.unexamined_roots) ?? 0;
  const notes = [
    ...report.truncated === true ? ['More is left out than this list shows.'] : [],
    ...unexamined > 0 ? [unexamined === 1 ? 'AIRK has not finished checking one of its folders.'
      : `AIRK has not finished checking ${number(unexamined)} of its folders.`] : [],
  ];
  if (files === 0 && folders.length === 0 && inUse === null && skippedLinks === null && notes.length === 0) return null;
  const formatText = files === 0 ? null : formatSummary(files, formats);
  return {
    formats: formatText === null ? null : {
      summary: formatText.summary,
      rows: formats.map(({ extension, files: held, paths: examples }) => {
        const name = extension === '' ? 'Other files' : `.${extension}`;
        return `${name}: ${filesWord(held)}${examples.length === 0 ? ''
          : `${examples.length < held ? ', such as ' : ', '}${examples.join(', ')}`}`;
      }),
      tip: formatText.tip,
    },
    folders, inUse, skippedLinks, notes,
  };
}

/** One sentence or two for the review of a new folder, or null when the review reports no counts. */
export function likelyLeftOut(value: unknown): string | null {
  const report = rec(value);
  if (report?.state === 'unavailable') return 'AIRK could not check this before indexing.';
  const files = count(report?.files), formats = formatsOf(report?.formats);
  if (report === null || files === null || formats === null || !['complete', 'partial'].includes(String(report.state))) return null;
  const partial = report.state === 'partial';
  const skippedLinks = count(report.skipped_links) ?? 0;
  const linkNote = skippedLinks === 0 ? ''
    : partial
      ? ` AIRK does not follow links and will skip at least ${skippedLinks === 1 ? '1' : `${number(skippedLinks)} of them`}.`
      : ` AIRK does not follow links and will skip ${skippedLinks === 1 ? '1' : `${number(skippedLinks)} of them`}.`;
  if (files === 0) {
    return (partial ? 'None found by name so far. AIRK did not look through everything, and it checks the contents while it indexes.'
      : 'None found by name. AIRK checks the contents while it indexes.') + linkNote;
  }
  const named = formats.map(({ extension, files: held }) => `${number(held)} ${extension === '' ? 'other' : `.${extension}`}`);
  if (report.truncated === true) named.push('and other formats');
  return `${partial ? 'At least' : 'About'} ${filesWord(files)} (${named.join(', ')}). This is judged from file names, so the number can change.`
    + (partial ? ' AIRK did not look through everything.' : '') + linkNote;
}
