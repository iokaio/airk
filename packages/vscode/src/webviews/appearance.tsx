// SPDX-License-Identifier: Apache-2.0
// The appearance of AIRK in VS Code. A high contrast theme of the editor wins.
import { openPopup } from '../../../ui/src/popup';
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { Icon } from '../../../admin/src/icons';
import type { Appearance } from '../views/protocol';
import { act, onCommand, onWindowState, setWindowState, windowState } from './port';

const CHOICES: readonly [Appearance, string][] = [['editor', 'Follow editor'], ['light', 'Light'], ['dark', 'Dark']];
const nameOf = (choice: Appearance): string => CHOICES.find(([value]) => value === choice)![1];

/** VS Code names its theme on the body element. */
export function applyTheme(root: HTMLElement, editor: DOMTokenList, choice: Appearance): void {
  const lightContrast = editor.contains('vscode-high-contrast-light'), contrast = lightContrast || editor.contains('vscode-high-contrast');
  const light = contrast ? lightContrast : choice === 'editor' ? editor.contains('vscode-light') : choice === 'light';
  root.dataset.theme = light ? 'light' : 'dark';
  if (contrast) root.dataset.contrast = ''; else delete root.dataset.contrast;
}
/** Applies the choice now, and again when the editor or the choice changes. */
export function followTheme(): void {
  const apply = () => applyTheme(document.documentElement, document.body.classList, windowState().appearance);
  new MutationObserver(apply).observe(document.body, { attributes: true, attributeFilter: ['class'] });
  onWindowState(apply);
  apply();
}

/** `button` false: the title bar of the view has the control and sends a command. */
export function AppearanceMenu({ button }: { button: boolean }): JSX.Element {
  const [choice, setChoice] = useState(windowState().appearance), [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null), opener = useRef<HTMLButtonElement>(null), before = useRef<Element | null>(null);
  useEffect(() => onWindowState(state => setChoice(state.appearance)), []);
  useLayoutEffect(() => button ? undefined : onCommand(command => {
    if (command.type !== 'appearance-menu') return;
    before.current = document.activeElement;
    setOpen(now => !now);
  }), [button]);
  const panel = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!open || !panel.current) return;
    const release = openPopup(panel.current, opener.current, () => setOpen(false));
    panel.current.querySelector<HTMLElement>('[aria-checked=true]')?.focus({ preventScroll: true });
    return release;
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const outside = (event: Event) => { if (event.target instanceof Node && !box.current?.contains(event.target)) setOpen(false); };
    document.addEventListener('pointerdown', outside);
    return () => document.removeEventListener('pointerdown', outside);
  }, [open]);
  const close = () => { setOpen(false); (opener.current ?? before.current as HTMLElement | null)?.focus?.({ preventScroll: true }); };
  const keys = (event: KeyboardEvent) => {
    if (!open) return;
    if (event.key === 'Escape') { event.preventDefault(); close(); return; }
    if (event.key === 'Tab') { setOpen(false); return; }
    const items = [...box.current!.querySelectorAll<HTMLElement>('[role=menuitemradio]')], at = items.indexOf(document.activeElement as HTMLElement);
    const next = event.key === 'ArrowDown' ? (at + 1) % items.length : event.key === 'ArrowUp' ? (at + items.length - 1) % items.length : event.key === 'Home' ? 0 : event.key === 'End' ? items.length - 1 : -1;
    if (next < 0) return;
    event.preventDefault(); items[next]!.focus();
  };
  const choose = (value: Appearance) => { setWindowState({ ...windowState(), appearance: value }); act({ kind: 'appearance', value }); close(); };
  return <div class={button ? 'appearance' : 'appearance corner'} ref={box} onKeyDown={keys}>
    {button && <button ref={opener} type="button" aria-haspopup="menu" aria-expanded={open ? 'true' : 'false'} aria-label={`Appearance: ${nameOf(choice)}`} onClick={() => setOpen(now => !now)}><Icon name="sun" /><span>{nameOf(choice)}</span><Icon name="chevron" size={14} /></button>}
    {open && <div class="menu" popover="manual" ref={panel}><p id="appearance-title">Appearance</p>
      <div role="menu" aria-labelledby="appearance-title" aria-describedby="appearance-note">{CHOICES.map(([value, name]) => <button key={value} type="button" role="menuitemradio" tabIndex={-1} aria-checked={value === choice ? 'true' : 'false'}
        onClick={() => choose(value)}><Icon name="check" /><span>{name}</span></button>)}</div>
      <p id="appearance-note" class="muted">Applies to AIRK in VS Code. High contrast takes priority.</p></div>}
  </div>;
}
