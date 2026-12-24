// SPDX-License-Identifier: Apache-2.0
import { openPopup } from '../../../ui/src/popup';
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { Icon } from '../icons';
import { Button } from './parts';
import type { FolderOption } from './usageData';

export const FOLDER_PICKER = 'usage-folder';
const LIST = 'usage-folder-options';
export function UsageFolderPicker({ options, selected, label, disabled, change }: {
  options: FolderOption[]; selected: string | null; label: string; disabled: boolean; change(id: string | null): void;
}): JSX.Element {
  const [open, setOpen] = useState(false), [query, setQuery] = useState(''), [index, setIndex] = useState(-1);
  const input = useRef<HTMLInputElement>(null), measure = useRef<HTMLSpanElement>(null);
  const popup = useRef<HTMLDivElement>(null);
  const [clipped, setClipped] = useState(false);
  useLayoutEffect(() => {
    const field = input.current, sample = measure.current;
    if (!field || !sample) return;
    const check = () => {
      const style = getComputedStyle(field);
      const available = field.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
      setClipped(sample.getBoundingClientRect().width > available);
    };
    check();
    const observer = new ResizeObserver(check);
    observer.observe(field); observer.observe(sample);
    return () => observer.disconnect();
  }, [label]);
  const shown = [{ id: null, label: 'All folders' }, ...options].filter(option => option.label.toLowerCase().includes(query.toLowerCase()));
  const reset = () => { setOpen(false); setQuery(''); setIndex(-1); };
  const choose = (id: string | null) => { change(id); reset(); input.current?.focus(); };
  const start = () => { setOpen(true); setIndex(shown.findIndex(option => option.id === selected)); };
  const clear = () => { setQuery(''); setIndex(-1); input.current?.focus(); };
  useEffect(() => { if (disabled) reset(); }, [disabled]);
  useLayoutEffect(() => {
    if (open && popup.current) return openPopup(popup.current, input.current, reset, 'stretch');
  }, [open, shown.length]);
  useEffect(() => {
    if (open && index >= 0) document.getElementById(LIST + '-' + index)?.scrollIntoView({ block: 'nearest' });
  }, [open, index]);
  return <><div class="usage-picker" onFocusOut={event => {
    if (!(event.relatedTarget instanceof Node) || !event.currentTarget.contains(event.relatedTarget)) reset();
  }}>
    <label for={FOLDER_PICKER}>Folder</label>
    <div class="usage-picker-input">
      <span ref={measure} class="usage-picker-measure" aria-hidden="true">{label}</span>
      <input id={FOLDER_PICKER} ref={input} role="combobox" type="text" autocomplete="off" spellcheck={false}
        disabled={disabled} aria-controls={open ? LIST : undefined} aria-expanded={open} aria-autocomplete="list"
        aria-activedescendant={open && shown[index] ? LIST + '-' + index : undefined}
        value={open ? query : label} placeholder={label}
        onClick={() => { if (!open) start(); }}
        onInput={event => { setOpen(true); setQuery(event.currentTarget.value); setIndex(0); }}
        onKeyDown={event => {
          if (event.key === 'Escape' && open) { event.preventDefault(); reset(); }
          else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
            event.preventDefault();
            const offset = event.key === 'ArrowDown' ? 1 : -1;
            if (!open) { setOpen(true); setIndex(offset === 1 ? 0 : shown.length - 1); }
            else setIndex(Math.max(0, Math.min(shown.length - 1, index + offset)));
          } else if (event.key === 'Enter') {
            event.preventDefault();
            if (!open) start(); else if (shown[index]) choose(shown[index]!.id);
          } else if (!open && (event.key.length === 1 || event.key === 'Backspace' || event.key === 'Delete') && !event.altKey && !event.ctrlKey && !event.metaKey) {
            // Typing from the closed field searches from scratch, leaving the committed value alone.
            event.preventDefault(); setOpen(true); setQuery(event.key.length === 1 ? event.key : ''); setIndex(0);
          }
        }} />
      <button type="button" class="button icon" tabIndex={-1} aria-label={open ? 'Close folders' : 'Choose a folder'} disabled={disabled}
        onMouseDown={event => event.preventDefault()} onClick={() => { input.current?.focus(); if (open) reset(); else start(); }}><Icon name="chevron" /></button>
      {open && <div class="usage-picker-popover" popover="manual" ref={popup}>
        <ul id={LIST} role="listbox" aria-label="Folders">
          {shown.map((option, at) => <li key={option.id ?? ''} id={LIST + '-' + at} role="option" aria-selected={option.id === selected}
            class={at === index ? 'active' : undefined} onMouseDown={event => event.preventDefault()} onClick={() => choose(option.id)}>{option.label}</li>)}
        </ul>
        {!shown.length && <div class="usage-picker-empty"><span role="status">No matching folders.</span><Button look="link" onClick={clear}>Clear search</Button></div>}
      </div>}
    </div>
  </div>
  {selected !== null && clipped && !open && <p class="usage-selected muted">{label}</p>}
  </>;
}
