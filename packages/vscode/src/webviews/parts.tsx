// SPDX-License-Identifier: Apache-2.0
// What the three pages share: the state of the window, the Admin session and
// the one step that helps while AIRK cannot answer.
import { openPopup } from '../../../ui/src/popup';
import type { ComponentChildren, JSX } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { pathOf } from '../../../admin/src/address';
import { Button, Notice } from '../../../admin/src/manage/parts';
import { SETUP_PATH } from '../views/protocol';
import type { ViewState } from '../views/protocol';
import { act, connected, onConnection, onWindowState, windowState, type Connection } from './port';
import { reviews } from './setupWords';

export function useWindow(): ViewState {
  const [state, setState] = useState(windowState());
  useEffect(() => { setState(windowState()); return onWindowState(setState); }, []);
  return state;
}
export function useConnection(): Connection {
  const [connection, setConnection] = useState(connected());
  useEffect(() => { setConnection(connected()); return onConnection(setConnection); }, []);
  return connection;
}

type Step = { title: string; text: string; action: { label: string; run(): void } | null };
const setup = () => act({ kind: 'admin', path: SETUP_PATH });
/** Null while the service runs. Nothing here starts by itself. */
export function stepFor({ service, setup: { offer, bundle, unavailable } }: ViewState): Step | null {
  const lacking = service.kind === 'not_installed' ? 'AIRK is not installed' : service.kind === 'unverified' ? 'AIRK is damaged' : 'AIRK needs an update';
  if (reviews(offer) && unavailable === undefined && bundle !== 'present') return { title: lacking, text: 'Looking for AIRK setup in this extension.', action: null };
  if (unavailable !== undefined && reviews(offer)) return { title: lacking,
    text: service.kind === 'not_installed' ? unavailable : `${service.sentence} ${unavailable}`, action: { label: 'Help', run: () => act({ kind: 'admin', path: pathOf('help') }) } };
  if (offer === 'standalone') return { title: 'Install AIRK 1.10 separately', text: service.sentence, action: { label: 'View instructions', run: setup } };
  if (offer === 'update_extension') return { title: 'Update the extension', text: service.sentence, action: { label: 'Review versions', run: setup } };
  switch (service.kind) {
    case 'ready': return null;
    case 'checking': return { title: 'Checking AIRK', text: 'Looking for the installed service.', action: null };
    case 'updating': return { title: 'AIRK setup is running', text: 'This view continues by itself when setup finishes.', action: null };
    case 'stopped': return service.starting ? { title: 'Starting the local service', text: 'This view continues by itself.', action: null }
      : { title: 'The local service is stopped', text: 'Your folders and indexes are safe.', action: { label: 'Start service', run: () => act({ kind: 'start' }) } };
    case 'not_installed': return { title: 'Set up AIRK', text: 'The extension includes the local service and the command line. No download is needed.', action: { label: 'Set up AIRK', run: setup } };
    case 'unverified': return { title: 'AIRK needs a repair', text: service.sentence, action: { label: 'Review repair', run: setup } };
    case 'incompatible': return { title: 'AIRK needs an update', text: service.sentence, action: { label: 'Review versions', run: setup } };
    case 'refused': return { title: 'AIRK does not answer', text: service.sentence, action: { label: 'Check again', run: () => act({ kind: 'check' }) } };
    case 'gated': return service.gate === 'workspace_untrusted'
      ? { title: 'Trust this workspace', text: 'AIRK reads local files and runs a local program only in a trusted workspace.', action: { label: 'Manage workspace trust', run: () => act({ kind: 'trust' }) } }
      : { title: 'Native execution is off', text: 'AIRK cannot run its local program in this window. Help still works.', action: { label: 'Turn on native execution', run: () => act({ kind: 'enable-native' }) } };
  }
}
export function ServiceStep({ compact }: { compact: boolean }): JSX.Element {
  const state = useWindow(), step = stepFor(state) ?? { title: 'Connecting to AIRK', text: 'Opening your folders.', action: null };
  const failed = state.setup.step.kind === 'failed' ? state.setup.step.message : null;
  return <section class={compact ? 'service-step' : 'card panel service-step'} aria-label={step.title}>
    {compact ? <h2>{step.title}</h2> : <h1 tabIndex={-1}>{step.title}</h1>}
    <p role="status">{step.text}</p>
    {failed && state.service.kind === 'stopped' && <Notice tone="bad">{failed}</Notice>}
    {step.action && <Button look="primary" onClick={step.action.run}>{step.action.label}</Button>}
  </section>;
}
/** Above a page that has content already. What it shows may be old. */
export function Away(): JSX.Element {
  const step = stepFor(useWindow());
  return <div class="stopped"><Notice tone="bad" action={step?.action && <Button look="link" onClick={step.action.run}>{step.action.label}</Button>}>
    <strong>AIRK does not answer.</strong> What you see may be out of date. {step?.text}</Notice></div>;
}

export type MenuItem = { label: string; run(): void };
/** A button that opens a short list of actions. */
export function ActionMenu({ label, items, children }: { label: string; items: readonly MenuItem[]; children: ComponentChildren }): JSX.Element {
  const [open, setOpen] = useState(false), box = useRef<HTMLDivElement>(null), button = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!open || !panel.current) return;
    const release = openPopup(panel.current, button.current, () => setOpen(false));
    panel.current.querySelector<HTMLElement>('[role=menuitem]')?.focus({ preventScroll: true });
    return release;
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const outside = (event: Event) => { if (event.target instanceof Node && !box.current?.contains(event.target)) setOpen(false); };
    document.addEventListener('pointerdown', outside);
    return () => document.removeEventListener('pointerdown', outside);
  }, [open]);
  const keys = (event: KeyboardEvent) => {
    if (!open) return;
    if (event.key === 'Escape') { event.preventDefault(); setOpen(false); button.current?.focus({ preventScroll: true }); return; }
    if (event.key === 'Tab') { setOpen(false); return; }
    const rows = [...box.current!.querySelectorAll<HTMLElement>('[role=menuitem]')], at = rows.indexOf(document.activeElement as HTMLElement);
    const next = event.key === 'ArrowDown' ? (at + 1) % rows.length : event.key === 'ArrowUp' ? (at + rows.length - 1) % rows.length : event.key === 'Home' ? 0 : event.key === 'End' ? rows.length - 1 : -1;
    if (next < 0) return;
    event.preventDefault(); rows[next]!.focus();
  };
  return <div class="appearance more" ref={box} onKeyDown={keys}>
    <button ref={button} type="button" aria-haspopup="menu" aria-expanded={open ? 'true' : 'false'} aria-label={label} title={label} onClick={() => setOpen(now => !now)}>{children}</button>
    {open && <div class="menu" popover="manual" ref={panel} role="menu" aria-label={label}>{items.map(item => <button key={item.label} type="button" role="menuitem" tabIndex={-1} onClick={() => { setOpen(false); button.current?.focus({ preventScroll: true }); item.run(); }}><span>{item.label}</span></button>)}</div>}
  </div>;
}
