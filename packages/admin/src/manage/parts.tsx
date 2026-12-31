// SPDX-License-Identifier: Apache-2.0
// The controls that the Admin pages and Help share.
import { createContext, type ComponentChildren, type JSX } from 'preact';
import { useCallback, useContext, useEffect, useId, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { Icon, type IconName } from '../icons';
import { NOT_ANSWERING, type Failure, type Rec, type Reply } from './native';
import { pageHost } from '../pageHost';
import { closeSent, forgetDraft, leaveSent, openSent, unfinished, type Sendable, type Sent } from '../kept';
import { currentSession } from '../session';
import { apply, lookUp, type Applied, type Reviewed } from './change';

const noAnswer = (unknown: boolean): Failure => ({ code: 'no_answer', message: NOT_ANSWERING, unknown });

/** One read. The last value stays on screen while it runs again, and a late reply to an older question is dropped. */
export function useRead<T>(read: ((signal: AbortSignal) => Promise<Reply<T>>) | null, watch: readonly unknown[]): {
  value: T | null; failure: Failure | null; busy: boolean; again(): void;
  /** When the read of the value began, or null without one. */
  at: number | null;
} {
  const [state, setState] = useState<{ value: T | null; failure: Failure | null; busy: boolean; at: number | null }>({ value: null, failure: null, busy: read !== null, at: null });
  const [turn, setTurn] = useState(0);
  useEffect(() => {
    if (read === null) { setState(now => now.busy ? { ...now, busy: false } : now); return; }
    const ended = new AbortController(), at = Date.now();
    setState(now => ({ ...now, busy: true }));
    void Promise.resolve().then(() => read(ended.signal)).then(reply => {
      if (ended.signal.aborted) return;
      setState(now => reply.ok ? { value: reply.value, failure: null, busy: false, at } : { ...now, failure: reply.failure, busy: false });
    }, () => {
      if (!ended.signal.aborted) setState(now => ({ ...now, failure: noAnswer(false), busy: false }));
    });
    return () => ended.abort();
  }, [...watch, turn, read !== null]);
  return { ...state, again: useCallback(() => setTurn(now => now + 1), []) };
}

/** Invoked when a write fails with `catalog_revision_changed` so the open Admin page refreshes its catalog revision without auto-saving. */
export const StaleCatalogContext = createContext<(() => void) | null>(null);

/** The action that runs now, so that a second press does nothing. */
export function useAction(): { busy: boolean; failure: Failure | null; clear(): void; run<T>(work: () => Promise<Reply<T>>, done: (value: T) => void): Promise<void> } {
  const [busy, setBusy] = useState(false), [failure, setFailure] = useState<Failure | null>(null);
  const onStaleCatalog = useContext(StaleCatalogContext);
  const running = useRef(false), alive = useRef(true);
  useLayoutEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);
  return {
    busy, failure, clear: () => setFailure(null),
    async run<T>(work: () => Promise<Reply<T>>, done: (value: T) => void) {
      if (running.current) return;
      running.current = true; setBusy(true); setFailure(null);
      let reply: Reply<T>;
      try { reply = await work(); }
      catch { reply = { ok: false, failure: noAnswer(true) }; }
      finally {
        running.current = false;
        if (alive.current) setBusy(false);
      }
      if (!alive.current) return;
      if (reply.ok) done(reply.value);
      else {
        setFailure(reply.failure);
        if (reply.failure.code === 'catalog_revision_changed') onStaleCatalog?.();
      }
    },
  };
}

/** The answer to a change that the end of its session or of the service took away says nothing about the change. */
export function sure<T>(reply: Reply<T>): Reply<T> {
  return reply.ok || reply.failure.code !== 'signed_out' || currentSession() === null ? reply
    : { ok: false, failure: { code: 'no_answer', message: 'AIRK restarted before it answered.', unknown: true } };
}
type Outcome<T> = [done: (value: T) => void, pending?: () => void];
/**
 * A change that is sent once. Its outcome is looked up and never forced by a second request. When the person leaves the
 * page before the outcome is known, or AIRK still works on the change, Admin goes on with it. `done` says that it ended,
 * and `pending` that Admin follows it now.
 */
export function useSent<T>(): { busy: boolean; failure: Failure | null; clear(): void; send(change: Sendable<T>, ...then: Outcome<T>): void; check(...then: Outcome<T>): void } {
  const work = useAction(), latest = useRef<{ change: Sendable<T>; sent: Sent } | null>(null);
  useLayoutEffect(() => () => { if (latest.current) leaveSent(latest.current.sent); }, []);
  const follow = (change: Sendable<T>, ask: () => Promise<Reply<T>>, [done, pending]: Outcome<T>) => void work.run(async () => {
    if (latest.current) closeSent(latest.current.sent);
    const settle = (read: () => Promise<Reply<T>>) => Promise.resolve().then(read).then(sure, (): Reply<T> => ({ ok: false, failure: noAnswer(true) }));
    const outcome = settle(ask), sent = openSent({ doing: change.doing, outcome, check: () => settle(() => change.check()), draft: change.draft, undone: value => change.undone?.(value as T) ?? null });
    latest.current = { change, sent };
    const reply = await outcome;
    if (reply.ok && unfinished(reply.value)) { leaveSent(sent); return reply; }
    if (reply.ok && change.draft) forgetDraft(change.draft);
    if ((reply.ok || !reply.failure.unknown) && latest.current?.sent === sent) closeSent(sent);
    return reply;
  }, value => { if (unfinished(value)) pending?.(); else done(value); });
  return { busy: work.busy, failure: work.failure, clear: work.clear, send: (change, ...then) => follow(change, change.send, then),
    check(...then) { const { change } = latest.current!; follow(change, change.check, then); } };
}

/** The first of these elements that is there, or else the heading of the page, gets the focus back when a review closes. */
export function focusSoon(...ids: string[]): void {
  setTimeout(() => (ids.map(id => document.getElementById(id)).find(found => found !== null) ?? document.querySelector<HTMLElement>('main :is(h2, h3)[tabindex]'))?.focus());
}

type ButtonProps = { id?: string; form?: string; children: ComponentChildren; onClick?: () => void; icon?: IconName; look?: 'primary' | 'link' | 'plain'; disabled?: boolean; busy?: boolean; type?: 'button' | 'submit'; label?: string; expanded?: boolean };
export function Button({ id, form, children, onClick, icon, look = 'plain', disabled, busy, type = 'button', label, expanded }: ButtonProps): JSX.Element {
  return <button id={id} form={form} type={type} class={`button ${look}`} disabled={disabled || busy} aria-busy={busy ? 'true' : undefined} aria-label={label} aria-expanded={expanded} onClick={onClick}>
    {icon && <Icon name={icon} />}<span>{children}</span>
  </button>;
}
/** A switch says On or Off in words, because colour alone does not. */
export function Switch({ label, on, onChange, disabled, words = true }: { label: string; on: boolean; onChange(next: boolean): void; disabled?: boolean; words?: boolean }): JSX.Element {
  return <button type="button" class="switch" role="switch" aria-checked={on ? 'true' : 'false'} aria-label={label} disabled={disabled} onClick={() => onChange(!on)}>
    {words && <span class="switch-word" aria-hidden="true">{on ? 'On' : 'Off'}</span>}<span class="switch-track" aria-hidden="true"><i /></span>
  </button>;
}
export type Tone = 'good' | 'wait' | 'bad' | 'quiet';
export const Pill = ({ tone, children }: { tone: Tone; children: ComponentChildren }): JSX.Element => <span class={`pill ${tone}`}>{children}</span>;
export function Notice({ tone = 'wait', children, action }: { tone?: 'wait' | 'bad' | 'good'; children: ComponentChildren; action?: ComponentChildren }): JSX.Element {
  return <div class={`notice ${tone}`} role={tone === 'bad' ? 'alert' : 'status'}><Icon name={tone === 'good' ? 'check' : 'warning'} /><div>{children}</div>{action}</div>;
}
/** `check` looks up a change whose outcome is not known. */
export const Trouble = ({ failure, again, check }: { failure: Failure | null; again?: () => void; check?: () => void }): JSX.Element | null =>
  failure === null ? null : <Notice tone="bad" action={check && failure.unknown ? <Button look="link" onClick={check}>Check what happened</Button> : again && <Button look="link" onClick={again}>Try again</Button>}>{failure.message}</Notice>;

export function Field({ id: own, label, value, onInput, note, mono, wide, input, disabled, form }: {
  id?: string;
  /** The id of the form, for a field that is not inside it. */
  form?: string;
  label: string; value: string; onInput(value: string): void; note?: ComponentChildren; mono?: boolean; wide?: boolean; disabled?: boolean; input?: { current: HTMLInputElement | null };
}): JSX.Element {
  const made = useId(), id = own ?? made;
  return <div class={wide ? 'field wide' : 'field'}>
    <label for={id}>{label}</label>
    <input id={id} ref={input} form={form} type="text" class={mono ? 'mono' : undefined} value={value} disabled={disabled} autocomplete="off" spellcheck={false}
      aria-describedby={note ? id + '-note' : undefined} onInput={event => onInput(event.currentTarget.value)} />
    {note && <p id={id + '-note'} class="muted">{note}</p>}
  </div>;
}

/** Copies text and says so. When that fails, the text is selected so that the person can copy it. */
export function CopyButton({ text, label = 'Copy', look = 'link', source, disabled }: { text: string | (() => string); label?: string; look?: ButtonProps['look']; source?: { current: HTMLElement | null }; disabled?: boolean }): JSX.Element {
  const [said, setSaid] = useState('');
  const copy = async () => {
    if (await pageHost().copy(typeof text === 'string' ? text : text())) { setSaid('Copied'); return; }
    if (source?.current) getSelection()?.selectAllChildren(source.current);
    setSaid(source?.current ? 'Press Ctrl+C or Command+C to copy the selected text.' : 'The text was not copied.');
  };
  return <span class="copy"><Button look={look} icon="copy" disabled={disabled} onClick={() => void copy()}>{label}</Button><span role="status">{said}</span></span>;
}
export function Command({ children }: { children: string }): JSX.Element {
  const code = useRef<HTMLElement>(null);
  return <div class="command"><code ref={code}>{children}</code><CopyButton text={children} source={code} /></div>;
}

type ReviewProps<T> = {
  title: string; children: ComponentChildren; action: string;
  /** The id of the button that asked for the review. It gets the focus back. */
  opener: string;
  /** The id of what gets the focus when the change took that button away. */
  home?: string;
  /** The current name, when the service requires it to be typed. */
  confirm?: string | null;
  onDone(applied: T): void; onCancel(): void; onAgain(): void;
};
export const Review = ({ change, ...props }: ReviewProps<Applied> & { change: Reviewed }): JSX.Element =>
  <ReviewOf {...props} changing={typed => ({ doing: change.doing, send: () => apply(change, typed), check: () => lookUp(change) })} />;
/** Names the change, lists what it does, asks for the name where the service asks for it, and applies it once. */
export function ReviewOf<T>({ changing, page, title, children, action, opener, home, confirm, onDone, onCancel, onAgain }: ReviewProps<T> & {
  /** The change, with the name that was typed. */
  changing(typed: string | null): Sendable<T>;
  /** The review is a page of its own, and its title names the page. */
  page?: boolean;
}): JSX.Element {
  const Title = page ? 'h2' : 'h3';
  const [typed, setTyped] = useState(''), work = useSent<T>(), heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => heading.current?.focus(), []);
  useLayoutEffect(() => {
    const focused = document.activeElement;
    if (page && (!focused || focused === document.body || focused.matches(':disabled'))) heading.current?.focus();
  }, [page, work.busy, work.failure]);
  const failure = work.failure, dead = failure !== null && !failure.unknown, closed = <T,>(then: (value: T) => void) => (value: T) => { then(value); focusSoon(opener, home ?? opener); };
  // The list still shows what the change took away until it is read again.
  const done = (value: T) => { onDone(value); focusSoon(home ?? opener); }, pending = () => closed(onCancel)(undefined);
  return <section class={page ? 'review review-page' : 'card review'} aria-label={title}>
    <Title ref={heading} tabIndex={-1}>{title}</Title>
    {children}
    {confirm && !dead && <Field label={`Type ${confirm} to confirm`} value={typed} onInput={setTyped} disabled={work.busy || failure !== null} />}
    {failure && <Notice tone="bad">{failure.message}</Notice>}
    <div class="actions">
      {page && <Button look="link" disabled={work.busy} onClick={() => closed(onCancel)(undefined)}>Cancel</Button>}
      {failure?.unknown ? <Button look="primary" busy={work.busy} onClick={() => work.check(done, pending)}>Check what happened</Button>
        : dead ? <Button look="primary" onClick={() => closed(onAgain)(undefined)}>Review again</Button>
        : <Button look="primary" busy={work.busy} disabled={!!confirm && typed !== confirm} onClick={() => work.send(changing(confirm ? typed : null), done, pending)}>{action}</Button>}
      {!page && <Button look="link" disabled={work.busy} onClick={() => closed(onCancel)(undefined)}>Cancel</Button>}
    </div>
  </section>;
}

export const plural = (count: number, one: string, many = one + 's'): string => `${count.toLocaleString('en-US')} ${count === 1 ? one : many}`;
export function listOf(items: readonly string[]): string {
  if (items.length < 2) return items[0] ?? '';
  return `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`;
}
export function size(bytes: number): string {
  const units = ['bytes', 'KB', 'MB', 'GB', 'TB'];
  let value = bytes, unit = 0;
  while (value >= 1024 && unit < units.length - 1) { value /= 1024; unit++; }
  return unit === 0 ? plural(bytes, 'byte') : `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}
export type { Rec };
