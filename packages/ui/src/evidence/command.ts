// SPDX-License-Identifier: Apache-2.0
// The CLI command that sends the same request again. docs/drastically-simplify/cli.md
// owns the syntax.
import type { Shell } from './host';
import { baseParts } from './selection';
import type { Asked } from './state';
import type { LocationSelector, ResultFilters, ResultOrder } from './wire';

/** The shells whose quoting this file knows. PowerShell passes a double quote on since 7.3, and earlier ones lose it. */
export const SHELLS: Record<Shell, string> = { powershell: 'PowerShell 7.3 or later', posix: 'Bash or zsh' };
/** A word that no shell reads in its own way. A leading dash is quoted: PowerShell splits some of those at a dot. */
const PLAIN = /^[A-Za-z0-9_./:+][A-Za-z0-9_./:+-]*$/, OPTION = /^--[a-z-]*$/;
/**
 * One argument, literally. PowerShell also ends a single-quoted string at the typographic quotes, so those are
 * doubled too.
 */
export function quote(value: string, shell: Shell): string {
  if (PLAIN.test(value)) return value;
  return shell === 'powershell' ? `'${value.replace(/['\u2018\u2019\u201a\u201b]/g, '$&$&')}'` : `'${value.replace(/'/g, `'\\''`)}'`;
}
const ORDER: Record<ResultOrder, string> = {
  best: 'best', code_first: 'code-first', documents_first: 'documents-first', category: 'category', path: 'path',
};
/** An option with its value. A value that starts with a dash is joined to its option, or it would be read as another one. */
const option = (flag: string, value: string): string[] => value.startsWith('-') ? [`${flag}=${value}`] : [flag, value];
const repeat = (flag: string, values: readonly string[] | undefined): string[] => (values ?? []).flatMap(value => option(flag, value));
const filterArgs = (filters: ResultFilters): string[] => [
  ...repeat('--type', filters.categories), ...repeat('--exclude-type', filters.exclude_categories),
  ...repeat('--language', filters.languages), ...repeat('--ext', filters.extensions), ...repeat('--exclude-ext', filters.exclude_extensions),
];
/** What the CLI asks for when no page size is given. The overview has no option for it. */
const PAGE = { search: 8, map: 4, overview: 8 } as const;

/** The command, or a sentence that says why no command asks exactly this. */
export type Command = { text: string } | { reason: string };
export function cliCommand({ base, locations, operation }: Asked, shell: Shell): Command {
  const parts = baseParts(base);
  if (!parts || parts.kind === 'workspace') return { reason: 'This search starts from a directory of your editor. The CLI takes that from the directory in which it runs.' };
  if (locations.include?.length === 0) return { reason: 'This search selects no location at all. The CLI cannot write that.' };
  const place = ({ folder, path }: LocationSelector) => folder == null ? path : `${folder}:${path}`;
  const scope = [...option('--in', parts.kind === 'name' ? parts.name : `${parts.kind}:${parts.name}`),
    ...(locations.include ?? []).flatMap(({ mode, at }) => option(mode === 'repository' ? '--repo' : '--path', place(at))),
    ...(locations.exclude ?? []).flatMap(at => option('--exclude-path', place(at)))];
  let name: string, words: string[], options: string[] = [];
  switch (operation.op) {
    case 'overview': {
      const { component, active_path: at, focus, brief, limit } = operation.input;
      if (limit !== PAGE.overview || at?.path === '.') return { reason: 'The CLI has no option for this part of the overview.' };
      name = 'overview'; words = component ? [component] : [];
      options = [...(at ? option('--at', place(at)) : []), ...(focus ? ['--focus', focus] : []), ...(brief ? ['--brief'] : [])];
      break;
    }
    case 'search': {
      const { query, match, kind, filters, order, limit, detail } = operation.input;
      name = 'search'; words = [query];
      options = [...(match === 'terms' ? [] : ['--match', match]), ...(kind ? ['--kind', kind] : []), ...filterArgs(filters),
        ...(order === 'best' ? [] : ['--sort', ORDER[order]]), ...(limit === PAGE.search ? [] : ['--limit', `${limit}`]), ...(detail ? ['--detail'] : [])];
      break;
    }
    case 'map': {
      const { subject, focus, filters, order, limit } = operation.input;
      name = 'map'; words = subject.kind === 'target' ? [subject.target] : [];
      options = [...(subject.kind === 'change' ? option('--change', subject.change) : []), ...(focus ? ['--focus', focus] : []), ...filterArgs(filters),
        ...(order === 'best' ? [] : ['--sort', ORDER[order]]), ...(limit === PAGE.map ? [] : ['--limit', `${limit}`])];
      break;
    }
    default: return { reason: 'The CLI reads a file with "airk read".' };
  }
  // A question that starts with a dash goes last, after "--", so it is not taken for an option.
  const dashed = words.some(word => word.startsWith('-'));
  const list = ['airk', name, ...(dashed ? [] : words), ...scope, ...options, ...(dashed ? ['--', ...words] : [])];
  if (list.some(item => /[\u0000-\u001f\u007f]/.test(item))) return { reason: `This request holds a line break or another control character. AIRK cannot write it for ${SHELLS[shell]}.` };
  return { text: list.map(item => OPTION.test(item) ? item : quote(item, shell)).join(' ') };
}
