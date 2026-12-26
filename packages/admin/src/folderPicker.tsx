// SPDX-License-Identifier: Apache-2.0
// The Browse dialog of the path fields (M24, `files.browse`).
//
// A browser page cannot learn an absolute path from a folder picker, so the
// service lists folders (never files) for it and the dialog only shows what it
// answers. Links and junctions are shown and never entered. Nothing is created
// here: a folder that does not exist yet is chosen by name, and the setup
// review says it will be created.
import type { JSX } from 'preact';
import { useContext, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { PageVisible } from './pageVisibility';
import { currentSession, onSessionChange } from './session';
import { call, type CallResult } from './api';
import { body, CALLS } from './operations';
import { displayPath } from '../../ui/src/displayPath';
import { presentError } from '../../ui/src/errorCatalog';

export type FolderEntry = {
  name: string;
  path: string;
  kind: 'folder' | 'link';
  hidden?: boolean;
  start?: 'drive' | 'home' | 'airk_location';
  airk_location?: string;
  indexes?: { index: string; use: 'indexed_root' | 'index_data' }[];
};

export type FolderListing = {
  schema: number;
  path?: string;
  parent?: string;
  breadcrumb: { name: string; path: string }[];
  airk_location?: string;
  indexes?: { index: string; use: 'indexed_root' | 'index_data' }[];
  entries: FolderEntry[];
  continuation?: string;
  truncated: boolean;
  marks_complete: boolean;
};

const FAILURES: Record<string, string> = {
  folder_not_found: 'That folder does not exist.',
  folder_not_a_folder: 'That path is a file, not a folder.',
  folder_link_not_followed: 'That folder is a link or junction; open the folder it points to instead.',
  folder_not_readable: 'AIRK cannot read that folder with your account.',
  folder_path_not_absolute: 'Type a full path, such as D:\\code.',
};

/** The listing in a call result, or the failure text to show. */
export function listingOf(result: CallResult): { listing: FolderListing } | { error: string } {
  if (result.kind === 'ok') {
    const value = result.envelope.result as { listing?: FolderListing } | null;
    if (value !== null && typeof value === 'object' && validListing(value.listing)) return { listing: value.listing };
    return { error: 'The service answered without a folder listing.' };
  }
  if (result.kind === 'failed') {
    const code = result.envelope.error.code;
    if (FAILURES[code]) return { error: FAILURES[code] };
    const diagnosis = presentError({ code, class: result.envelope.error.class, retryable: result.envelope.error.retryable },
      { action: 'browsing for a folder', dispatch: 'read' });
    return { error: [diagnosis.message, diagnosis.nextStep].filter(Boolean).join(' ') };
  }
  if (result.kind === 'no_session') return { error: 'Reload this view to browse folders.' };
  return { error: 'The service did not answer the listing.' };
}

function validListing(listing: FolderListing | undefined): listing is FolderListing {
  const marksValid = (entry: { indexes?: FolderEntry['indexes']; airk_location?: string }) =>
    (entry.airk_location === undefined || typeof entry.airk_location === 'string') &&
    (entry.indexes === undefined || (Array.isArray(entry.indexes) && entry.indexes.every(mark =>
      mark && typeof mark.index === 'string' && (mark.use === 'indexed_root' || mark.use === 'index_data'))));
  const named = (entry: { name: string; path: string }) =>
    entry && typeof entry.name === 'string' && typeof entry.path === 'string';
  return !!listing && marksValid(listing) && (listing.path === undefined || typeof listing.path === 'string') &&
    (listing.parent === undefined || typeof listing.parent === 'string') &&
    (listing.continuation === undefined || typeof listing.continuation === 'string') &&
    Array.isArray(listing.breadcrumb) && listing.breadcrumb.every(named) &&
    Array.isArray(listing.entries) && listing.entries.every(entry =>
      named(entry) && (entry.kind === 'folder' || entry.kind === 'link') && marksValid(entry));
}

export async function browse(path: string | null, showHidden: boolean, after: string | null) {
  return listingOf(await call(CALLS.filesBrowse, body.folderBrowse(path, showHidden, after)));
}

/** Show enough of a named folder to distinguish it from the other visible choices. */
export function folderLabels(folders: readonly string[]): Map<string, string> {
  const paths = [...new Set(folders)].map(path => ({ path, parts: path.split(/[\\/]+/).filter(Boolean) }));
  return new Map(paths.map(({ path, parts }) => {
    const name = parts.at(-1) ?? path;
    let depth = 1;
    while (depth < parts.length && paths.some(other => other.path !== path &&
      other.parts.slice(-depth).join('/') === parts.slice(-depth).join('/'))) {
      depth++;
    }
    return [path, depth === 1 ? name : name + ' — ' + parts.slice(-depth, -1).join('/')];
  }));
}

export function readableFolderPath(path: string): string {
  return displayPath(path);
}

/** `parent` + `name` with the parent's own separator. */
export function joinPath(parent: string, name: string): string {
  if (parent.endsWith('\\') || parent.endsWith('/')) return parent + name;
  return parent + (parent.includes('\\') || !parent.startsWith('/') ? '\\' : '/') + name;
}

function marks(entry: { airk_location?: string; indexes?: FolderEntry['indexes'] }): string {
  const parts: string[] = [];
  if (entry.airk_location !== undefined) parts.push(`AIRK ${entry.airk_location} location`);
  for (const mark of entry.indexes ?? []) {
    parts.push(mark.use === 'indexed_root' ? `indexed: ${mark.index}` : `index data: ${mark.index}`);
  }
  return parts.join(' · ');
}

const START_LABEL: Record<string, string> = { drive: 'Drive', home: 'Home', airk_location: 'AIRK data' };

/** The folder above `path` (`C:\\foo` → `C:\\`, `/srv` → `/`), or '' at a root. */
export function parentOf(path: string): string {
  const trimmed = path.replace(/[\\/]+$/, '');
  const at = Math.max(trimmed.lastIndexOf('\\'), trimmed.lastIndexOf('/'));
  if (at < 0) return '';
  const parent = trimmed.slice(0, at);
  if (/^[A-Za-z]:$/.test(parent)) return `${parent}\\`;
  if (parent === '' && trimmed.startsWith('/')) return '/';
  return parent;
}

/** A new folder name Windows and POSIX both accept (no `.`/`..`, trailing dot or space, controls, reserved names). */
export function validFolderName(name: string): boolean {
  return (
    name.length >= 1 &&
    name.length <= 128 &&
    !/[\\/:*?"<>|\u0000-\u001f]/.test(name) &&
    name !== '.' &&
    name !== '..' &&
    !/[ .]$/.test(name) &&
    !/^(con|prn|aux|nul|com[0-9]|lpt[0-9])(\.|$)/i.test(name)
  );
}

export function FolderPicker(props: {
  title: string;
  description?: string;
  /** The folder to open at; empty or missing opens the starting list. */
  initial: string;
  /** Whether a new subfolder may be named (index storage that setup creates). */
  allowNew?: boolean;
  readListing?: typeof browse;
  onPick: (path: string) => void;
  onClose: () => void;
}): JSX.Element {
  const visible = useContext(PageVisible);
  async function readListing(...args: Parameters<typeof browse>): ReturnType<typeof browse> {
    try { return await (props.readListing ?? browse)(...args); }
    catch { return { error: 'The service did not answer the listing.' }; }
  }
  const [starts, setStarts] = useState<FolderEntry[]>([]);
  const [listing, setListing] = useState<FolderListing | null>(null);
  const [typed, setTyped] = useState(displayPath(props.initial));
  const [hidden, setHidden] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [newName, setNewName] = useState('');
  const dialog = useRef<HTMLDialogElement>(null);
  const folders = useRef<HTMLUListElement>(null);
  const pathInput = useRef<HTMLInputElement>(null);
  // Only the newest listing request may update the dialog.
  const ticket = useRef(0);
  const owner = useRef(currentSession());
  const alive = useRef(true);
  const visibleNow = useRef(visible);
  visibleNow.current = visible;
  const current = (): boolean => alive.current && visibleNow.current && owner.current === currentSession();
  useLayoutEffect(() => () => { alive.current = false; ticket.current++; }, []);
  const close = () => { alive.current = false; ticket.current++; props.onClose(); };
  // A hidden retained page or replaced session can no longer own a folder read.
  useLayoutEffect(() => { if (!visible) close(); }, [visible]);
  useLayoutEffect(() => onSessionChange(session => {
    if (alive.current && session !== owner.current) close();
  }), []);

  useLayoutEffect(() => {
    const modal = dialog.current;
    if (!modal || !visible) return;
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    modal.showModal();
    pathInput.current?.focus({ preventScroll: true });
    // A host can hide a retained document before notifying its page.
    const size = new ResizeObserver(() => { if (modal.open && !modal.getClientRects().length) modal.close(); });
    size.observe(modal);
    return () => {
      size.disconnect();
      modal.close();
      if (opener?.isConnected) opener.focus({ preventScroll: true });
    };
  }, []);

  /** Keep sequential keyboard navigation inside the open dialog. */
  const onKeyDown = (event: KeyboardEvent): void => {
    if (event.key !== 'Tab' || dialog.current === null) return;
    const focusable = [
      ...dialog.current.querySelectorAll<HTMLElement>('button:not([disabled]), input:not([disabled]), [href]'),
    ];
    if (focusable.length === 0) return;
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first.focus();
    }
  };

  const open = async (path: string | null, after: string | null = null, showHidden = hidden): Promise<void> => {
    if (!current()) return;
    const mine = ++ticket.current;
    const active = document.activeElement;
    if (active instanceof HTMLButtonElement && dialog.current?.contains(active)) pathInput.current?.focus({ preventScroll: true });
    setBusy(true);
    const answer = await readListing(path, showHidden, after);
    if (!current() || mine !== ticket.current) return;
    setBusy(false);
    if ('error' in answer) {
      setError(answer.error);
      return;
    }
    setError(null);
    const next = answer.listing;
    if (after !== null && listing !== null && next.path === listing.path) {
      setListing({ ...next, entries: [...listing.entries, ...next.entries] });
    } else {
      if (next.path !== listing?.path) folders.current?.scrollTo(0, 0);
      setListing(next);
      setNewName('');
    }
    if (next.path === undefined) setStarts(next.entries);
    setTyped(next.path ? displayPath(next.path) : '');
  };

  useEffect(() => {
    if (!current() || ticket.current !== 0) return;
    const mine = ++ticket.current;
    const accepted = (): boolean => current() && mine === ticket.current;
    void (async () => {
      const first = await readListing(null, false, null);
      if (!accepted()) return;
      if ('listing' in first) setStarts(first.listing.entries);
      const initial = props.initial.trim();
      if (initial === '') {
        if ('listing' in first) setListing(first.listing);
        else setError(first.error);
        return;
      }
      const opened = await readListing(initial, false, null);
      if (!accepted()) return;
      if ('listing' in opened) {
        setListing(opened.listing);
        return;
      }
      // A folder that does not exist yet: show its nearest listed parent.
      const parent = parentOf(initial);
      const up = parent !== '' && parent !== initial ? await readListing(parent, false, null) : opened;
      if (!accepted()) return;
      if ('listing' in up && props.allowNew) {
        // Index storage that does not exist yet is expected: setup creates it.
        setListing(up.listing);
        setNewName(initial.slice(parent.length).replace(/^[\\/]+|[\\/]+$/g, ''));
        return;
      }
      if ('listing' in up) setListing(up.listing);
      else if ('listing' in first) setListing(first.listing);
      setError(opened.error);
    })();
  }, []);

  const here = listing?.path ?? null;
  const cleanNew = newName.trim();
  const newValid = cleanNew === '' || validFolderName(cleanNew);
  const selected = here === null ? null : cleanNew !== '' && newValid ? joinPath(here, cleanNew) : here;
  const selectedPath = selected === null ? undefined : readableFolderPath(selected);
  const selectedName = selectedPath === undefined ? undefined : folderLabels([selectedPath,
    ...[...starts, ...(listing?.breadcrumb ?? []), ...(listing?.entries ?? [])].map(entry => readableFolderPath(entry.path)),
  ]).get(selectedPath);

  return (
    <dialog class="overlay" role="dialog" aria-modal="true" aria-labelledby="folder-picker-title" onKeyDown={onKeyDown}
      onCancel={event => { event.preventDefault(); close(); }}
      onClose={() => { if (alive.current) close(); }} ref={dialog}>
      <div class="picker">
        <div class="picker-body">
          <h3 id="folder-picker-title">{props.title}</h3>
          {props.description && <p class="muted">{props.description}</p>}
          <div class="actions">
            <span class="muted">Start at:</span>
            {starts.map((entry) => (
              <button
                type="button"
                class="small"
                key={entry.path}
                title={displayPath(entry.path)}
                onClick={() => void open(entry.path)}
              >
                {START_LABEL[entry.start ?? ''] ?? 'Folder'}: {entry.name}
              </button>
            ))}
          </div>
          <form
            class="row"
            onSubmit={(event) => {
              event.preventDefault();
              void open(typed.trim() === '' ? null : typed.trim());
            }}
          >
            <label class="field wide">
              Path
              <input
                ref={pathInput}
                type="text"
                autocomplete="off"
                spellcheck={false}
                value={typed}
                onInput={(event) => setTyped(event.currentTarget.value)}
              />
            </label>
            <button type="submit" disabled={busy}>
              Go
            </button>
          </form>
          {listing !== null && listing.path !== undefined ? (
            <div class="actions crumbs">
              {listing.breadcrumb.map((crumb, index) => (
                <span key={crumb.path}>
                  {index > 0 ? ' › ' : ''}
                  <button type="button" class="link" disabled={busy} onClick={() => void open(crumb.path)}>
                    {/^([A-Z]:)[\\/]*$/i.exec(readableFolderPath(crumb.path))?.[1] ?? crumb.name}
                  </button>
                </span>
              ))}
              <button type="button" class="small" onClick={() => void open(listing.parent ?? null)}>
                ↑ Parent
              </button>
            </div>
          ) : null}
          {error !== null ? <p class="error">{error}</p> : null}
          {listing !== null && marks(listing) !== '' ? <p class="muted">This folder: {marks(listing)}</p> : null}
          <ul class="folders" ref={folders}>
            {(listing?.entries ?? []).map((entry) => (
              <li key={entry.path}>
                {entry.kind === 'link' ? (
                  <span class="muted" title={displayPath(entry.path)}>
                    <span aria-hidden="true">⤷ </span>
                    {entry.name} (link: not followed)
                  </span>
                ) : (
                  <button type="button" class="link" title={displayPath(entry.path)} disabled={busy} onClick={() => void open(entry.path)}>
                    <span aria-hidden="true">📁 </span>
                    {entry.name}
                  </button>
                )}
                {entry.hidden ? <span class="muted"> (hidden)</span> : null}
                {marks(entry) !== '' ? <span class="muted"> — {marks(entry)}</span> : null}
              </li>
            ))}
            {listing !== null && listing.entries.length === 0 ? <li class="muted">No folders here.</li> : null}
          </ul>
          <div class="actions">
            {listing?.continuation !== undefined && here !== null ? (
              <button type="button" class="small" disabled={busy} onClick={() => void open(here, listing.continuation ?? null)}>
                Show more
              </button>
            ) : null}
            {here !== null ? (
              <label class="check">
                <input
                  type="checkbox"
                  checked={hidden}
                  onChange={(event) => {
                    setHidden(event.currentTarget.checked);
                    void open(here, null, event.currentTarget.checked);
                  }}
                />
                Show hidden folders
              </label>
            ) : null}
          </div>
          {listing?.truncated ? <p class="muted">This folder has very many entries; some folders may not be listed.</p> : null}
          {listing !== null && !listing.marks_complete ? (
            <p class="muted">Index marks could not all be read; a folder without a mark may still be indexed.</p>
          ) : null}
          {props.allowNew && here !== null ? (
            <label class="field wide">
              New folder inside this one (optional; the setup creates it)
              <input
                type="text"
                autocomplete="off"
                spellcheck={false}
                class={newValid ? '' : 'invalid'}
                value={newName}
                onInput={(event) => setNewName(event.currentTarget.value)}
              />
            </label>
          ) : null}
          <p>
            Selected: <strong title={selectedPath}>{selectedName ?? 'choose a folder'}</strong>
          </p>
        </div>
        <div class="actions picker-actions">
          <button type="button" class="secondary" onClick={props.onClose}>
            Cancel
          </button>
          <button
            type="button"
            disabled={selected === null || !newValid}
            onClick={() => {
              if (selected !== null) props.onPick(selected);
            }}
          >
            Use this folder
          </button>
        </div>
      </div>
    </dialog>
  );
}
