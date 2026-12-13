// SPDX-License-Identifier: Apache-2.0
// The head, states, details and load failure that every project and index page
// shares. The browser's own Management page has no other heading, so its page
// name is an h1. VS Code and a project's page print theirs above, so the same
// head is an h2 there.
import { type ComponentChildren, type JSX } from 'preact';
import { useState } from 'preact/hooks';
import { browserServiceUnreachable } from './api';
import { historicalReply, ui } from './catalogChange';
import { Outcome, type CallState } from './render';
import { currentSession } from './session';

/** The page stands alone in the browser's Management window. */
export function standalone(): boolean {
  const session = currentSession();
  return session?.kind === 'browser' && session.space === 'service';
}

export function PageHead({ title, hostNamed = false, children }: {
  title: string;
  /** VS Code already prints this page's name. */
  hostNamed?: boolean;
  children?: ComponentChildren;
}): JSX.Element {
  return <div class="page-head">
    {standalone() ? <h1>{title}</h1> : hostNamed && currentSession()?.kind === 'native' ? <span class="page-head-space" /> : <h2>{title}</h2>}
    {children}
  </div>;
}

export function BackLink({ to, onClick }: { to: string; onClick(): void }): JSX.Element {
  return <p class="back-link"><button type="button" class="link" onClick={onClick}>← {to}</button></p>;
}

export function FolderPath({ value }: { value: string }): JSX.Element {
  return <span class="folder-path">{value}</span>;
}

export type Tone = 'busy' | 'warn' | '';
export function StateLabel({ tone, children }: { tone?: Tone; children: ComponentChildren }): JSX.Element {
  return <span class={'state' + (tone ? ' ' + tone : '')}>{children}</span>;
}

/** Tabs inside one page. */
export function PageTabs<Id extends string>({ label, tabs, current, choose }: {
  label: string; tabs: readonly (readonly [Id, string])[]; current: Id; choose(id: Id): void;
}): JSX.Element {
  return <div class="actions admin-page-tabs" aria-label={label}>{tabs.map(([id, name]) =>
    <button key={id} type="button" aria-pressed={id === current} onClick={() => choose(id)}>{name}</button>)}</div>;
}

/** Where a page keeps what few people need, with the exact replies last. */
export function MoreDetails({ name = 'Details', filename, value, open, children }: {
  name?: string; filename?: string; value?: unknown; open?: boolean; children?: ComponentChildren;
}): JSX.Element {
  return <details class="airk-technical-details" open={open}><summary>{name}</summary>
    {children}
    {filename && value !== undefined && ui.TechnicalDetails({ filename, value, label: 'Raw data' })}
  </details>;
}

const START = 'airk service start';

/** A list that could not be read. It never looks like an empty list. */
export function LoadFailure({ what, state, problem, retry }: {
  what: string; state: CallState; problem?: string | null; retry(): void;
}): JSX.Element {
  const [copied, setCopied] = useState('');
  const title = 'Could not load your ' + what;
  if (problem) return <section class="airk-outcome airk-outcome-error">
    <div role="alert"><h3>{title}</h3><p>{problem}</p></div>
    <div class="actions"><button type="button" onClick={retry}>Try again</button></div>
  </section>;
  if (state.phase !== 'done' || !browserServiceUnreachable(state.result)) return <div class="load-failure">
    <Outcome state={state} description={{ title: 'Read your ' + what, pending: '', success: () => ({ title: '', status: '' }), errorTitle: () => title }} />
    <div class="actions"><button type="button" onClick={retry}>Try again</button></div>
  </div>;
  return <section class="airk-outcome airk-outcome-error">
    <div role="alert"><h3>{title}</h3>
      <p>AIRK could not reach its local service.</p>
      <p>Run this in a terminal, then try again. In VS Code, use Start AIRK Service.</p>
      <p><code class="command">{START}</code></p></div>
    <div class="actions">
      <button type="button" onClick={retry}>Try again</button>
      <button type="button" class="secondary" onClick={() => void navigator.clipboard.writeText(START)
        .then(() => setCopied('Copied.'), () => setCopied('Could not copy. Select the command instead.'))}>Copy command</button>
      {copied && <span role="status">{copied}</span>}
    </div>
    <MoreDetails filename="airk-list.json" value={historicalReply(state)} />
  </section>;
}
