// SPDX-License-Identifier: Apache-2.0
// The one way to name a part of an approved folder: type it, or choose it with
// Browse. The page turns it into a source root and a relative path.
import type { JSX } from 'preact';
import { useState } from 'preact/hooks';
import { FolderPicker } from '../folderPicker';
import { useDraft } from '../kept';
import { below } from './catalog';
import { Button, Field } from './parts';

export type Root = { key: string; path: string };
export type Chosen = { root: string; path: string; kind: 'subtree' | 'exact' };

/** Relative with forward slashes and without `.`, `..` or an empty part. */
export function relativePath(text: string): string | null {
  const parts = text.trim().replace(/\\/g, '/').replace(/\/+$/, '').split('/');
  return parts.every(part => part !== '' && part !== '.' && part !== '..' && !/[*?"<>|]/.test(part)) ? parts.join('/') : null;
}
const absolute = (text: string): boolean => /^([a-z]:[\\/]|\\\\|\/)/i.test(text);

export function chosenPath(text: string, roots: readonly Root[], kind: Chosen['kind']): Chosen | string {
  if (text.trim() === '') return 'Enter a path.';
  if (absolute(text.trim())) {
    const found = roots.map(root => ({ root, path: below(root.path, text.trim()) })).filter(item => item.path !== null).sort((a, b) => b.root.path.length - a.root.path.length)[0];
    if (!found) return 'This path is not inside the folder.';
    if (found.path === '') return 'This is the folder itself. Choose something inside it.';
    return { root: found.root.key, path: found.path!, kind };
  }
  const path = relativePath(text);
  if (path === null) return 'Enter a path without wildcards or “..”. An ignore file such as .airkignore handles patterns.';
  return { root: roots[0]!.key, path, kind };
}

export function PathForm({ draft: name, field, roots, start, label, action, files, disabled = false, onAdd, onEdit }: {
  /** The name under which the typed path is kept. */
  draft: string;
  /** The id of the path field. */
  field?: string;
  roots: readonly Root[];
  /** Where Browse opens. Without it, that is the first root. */
  start?: string;
  label: string; action: string;
  /** One file can be named as well as a folder. */
  files: boolean;
  /** Nothing can be added now. The field keeps what is typed. */
  disabled?: boolean;
  onAdd(chosen: Chosen): void;
  onEdit?(): void;
}): JSX.Element {
  const draft = useDraft(name, () => ({ text: '', kind: 'subtree' as Chosen['kind'] })), { text, kind } = draft.value, [problem, setProblem] = useState(''), [picking, setPicking] = useState(false);
  const add = (value: string, as: Chosen['kind']) => {
    if (disabled) { draft.set({ text: value, kind: as }); return; }
    const chosen = chosenPath(value, roots, as);
    if (typeof chosen === 'string') { setProblem(chosen); return; }
    setProblem(''); draft.set({ text: '' });
    onAdd(chosen);
  };
  return <form class="path-form" onSubmit={event => { event.preventDefault(); add(text, kind); }}>
    <Field id={field} label={label} wide mono value={text} onInput={value => { draft.set({ text: value }); setProblem(''); onEdit?.(); }} />
    {files && <label class="field"><span>Covers</span><select value={kind} onChange={event => { draft.set({ kind: event.currentTarget.value as Chosen['kind'] }); onEdit?.(); }}>
      <option value="subtree">A folder and everything in it</option><option value="exact">One file</option>
    </select></label>}
    <Button disabled={disabled} onClick={() => setPicking(true)}>Browse</Button>
    <Button type="submit" icon="plus" disabled={disabled}>{action}</Button>
    {problem && <p class="problem" role="alert">{problem}</p>}
    {picking && <FolderPicker title="Choose a folder" initial={start ?? roots[0]?.path ?? ''} onClose={() => setPicking(false)} onPick={path => { setPicking(false); onEdit?.(); add(path, 'subtree'); }} />}
  </form>;
}
