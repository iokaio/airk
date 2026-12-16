// SPDX-License-Identifier: Apache-2.0
// The Search page of the VS Code Workbench: the shared form, the one list of results with each row's
// own open and add state, and closed Details. The extension host holds the search and every row;
// this page shows them and says what the person pressed.
import { h, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { searchPageComponents, type ResultRow } from '../../../ui/src/workbench/searchPage';
import {
  cutLine, indexedVersion, OPEN_CURRENT_VERSION, partialCoverageLine, searchFailure, searchResultOrder, searchStatusLine, type SearchCoverage, type SearchKind,
} from '../../../ui/src/workbench/search';
import { presentationComponents } from '../../../ui/src/presentation';
import { searchScoreLabel, searchScoringSummary, unscoredReason, unscoredSentence } from '../scoringPresentation';
import type { RowProblem, SearchLocation, SearchState, WindowStep } from '../workbench/contracts';

const element = (tag: string, props: Record<string, unknown> | null, ...children: ComponentChildren[]) => h(tag, props, ...children);
export const page = searchPageComponents<ComponentChildren>(element);
const ui = presentationComponents<ComponentChildren>(element);
type Send = (message: Record<string, unknown>) => void;

/** The passage that AIRK cut, as the drawing says it. */
export const KEPT_PART = (bytes: number) => `Truncated to ${bytes.toLocaleString('en-US')} bytes. Open the passage to read all of it.`;
export const OTHER_FOLDER = 'This folder is not open in this VS Code window.';

/** The first missing step, as the page says it, with what its buttons do. */
export function stepCard(step: WindowStep): { heading?: string; text: ComponentChildren; actions: { label: string; message: Record<string, unknown>; primary?: boolean }[]; placeholder: string; reason: string } {
  const folder = step.folder ? <code>{step.folder}</code> : 'This folder';
  const next = (label: string, primary = true) => ({ label, primary, message: { type: 'setup.next' } });
  const choose = (primary: boolean) => ({ label: 'Choose folders for this window…', primary, message: { type: 'setup.folders' } });
  const off = 'Search this project';
  switch (step.id) {
    case 'connecting': return { text: 'Connecting to the Workbench…', actions: [], placeholder: off, reason: 'Connecting to the Workbench…' };
    case 'trust': return { heading: 'Trust this workspace first', text: 'AIRK reads folders and starts agents only in a trusted workspace.',
      actions: [next('Manage Workspace Trust')], placeholder: off, reason: 'Trust this workspace first.' };
    case 'native': return { heading: 'Turn on native execution', text: 'This VS Code setting lets AIRK run its own program on this computer. Search and agents need it.',
      actions: [next('Enable Native Execution')], placeholder: off, reason: 'Turn on native execution.' };
    case 'install': return { heading: 'Install AIRK Service', text: 'AIRK Service indexes and searches your folders on this computer.',
      actions: [next('Install AIRK Service')], placeholder: off, reason: 'Install AIRK Service.' };
    case 'start': return { heading: 'Start AIRK Service', text: 'The service is installed but not running. Search and agents need it.',
      actions: [next('Start service')], placeholder: off, reason: 'Start AIRK Service.' };
    case 'service': return { heading: 'AIRK Service is not ready', text: step.message ?? 'Open Service in Management to see why.',
      actions: [next('Open Service')], placeholder: off, reason: 'AIRK Service is not ready.' };
    case 'index': return { heading: 'Add a folder to search',
      text: <>{folder} is open in this window and has no index. AIRK indexes a folder so you can search it, and your files stay in place.</>,
      actions: [next('Index this folder'), choose(false)], placeholder: 'Index this project to search', reason: 'Add a folder to this project first.' };
    case 'indexing': return { heading: 'Indexing is still running',
      text: <>Text indexing of {folder}{step.done !== undefined && step.total !== undefined
        ? `: ${step.done.toLocaleString('en-US')} of ${step.total.toLocaleString('en-US')} files` : ''}. Search opens when it finishes.</>,
      actions: [next('View progress', false)], placeholder: off, reason: 'Indexing is still running.' };
    case 'index-failed': return { heading: 'Indexing did not finish', text: <>AIRK could not finish indexing {folder}. Its log says why.</>,
      actions: [next('View progress', false)], placeholder: off, reason: 'Indexing did not finish.' };
    case 'folders': return { heading: 'Choose folders for this window',
      text: step.folder ? <>{folder} is indexed, but this window does not search it yet.</> : 'This window does not search any folders yet.',
      actions: [choose(true)], placeholder: off, reason: 'Choose folders for this window first.' };
  }
}

/** The form switched off, and the card with the first step. */
export function StepPage({ step, send, showSearch = true }: { step: WindowStep; send: Send; showSearch?: boolean }): JSX.Element {
  const card = stepCard(step);
  return <>
    {showSearch && page.SearchForm({ query: '', kind: 'passages', scope: '', scopes: [{ id: '', label: 'Entire project' }], busy: false,
      unavailable: card.placeholder, type() {}, search() {}, chooseKind() {}, chooseScope() {} })}
    <section class="wk-card empty">
      {card.heading ? <h2>{card.heading}</h2> : null}
      <p role={card.heading ? undefined : 'status'}>{card.text}</p>
      {card.actions.length ? <div class="row-actions">{card.actions.map(action =>
        <button key={action.label} type="button" class={action.primary ? 'wk-primary' : undefined} onClick={() => send(action.message)}>{action.label}</button>)}</div> : null}
    </section>
  </>;
}

const rowProblem = (problem: RowProblem, action: 'open' | 'add' | 'file', row: SearchLocation, dismiss: () => void, retry: () => void, newer: () => void, search: () => void) => {
  const title = action === 'add' ? 'Could not add this passage.' : action === 'open' ? 'Could not open this passage.' : 'Could not open this file.';
  return <div key={action}>
    {page.Problem(title, problem.message, [
      ...(problem.refused ? [] : [problem.newer ? { label: OPEN_CURRENT_VERSION, run: newer } : { label: 'Try again', run: retry }, { label: 'Search again', run: search }]),
      { label: 'Close', link: true, run: dismiss },
    ])}
    {problem.observation ? <details><summary>Details</summary>
      {problem.technical ? <p>{problem.technical}</p> : null}
      <p>{row.indexName} · <code>{row.relative}</code> · {indexedVersion(row.origin.publication.token)}</p>
      {ui.TechnicalDetails({ value: problem.observation, filename: 'airk-passage-read.json', allowDownload: false })}
    </details> : ui.FailureDetails(problem.technical)}
  </div>;
};

export function EditorSearch({ state, send, inputRef, projectName, node, clearNode }: {
  state: SearchState; send: Send; inputRef: { current: HTMLInputElement | null }; projectName: string;
  /** The branch of the project tree that the next search looks in. */
  node?: { id: string; label: string }; clearNode(): void;
}): JSX.Element {
  const asked = state.asked;
  const [term, setTerm] = useState(state.query);
  const [kind, setKind] = useState<SearchKind>(asked?.kind ?? 'passages');
  const [scope, setScope] = useState(asked?.scope ?? '');
  const [validation, setValidation] = useState('');
  const [ordinary, setOrdinary] = useState(false);
  const [focus, setFocus] = useState<{ id: string; to: 'open' | 'add' }>();
  // A search that another window or command starts shows its words here.
  useLayoutEffect(() => { if (document.activeElement !== inputRef.current) setTerm(state.query); }, [state.query]);
  useLayoutEffect(() => { setOrdinary(false); }, [state.generation]);
  const titles = useRef(new Map<string, HTMLButtonElement>()), adds = useRef(new Map<string, HTMLButtonElement>());
  useLayoutEffect(() => {
    if (!focus) return;
    (focus.to === 'add' ? adds : titles).current.get(focus.id)?.focus();
    setFocus(undefined);
  }, [focus]);
  const project = state.projects?.find(row => row.id === state.project);
  const indexes = project?.indexes ?? [];
  const scopes = [{ id: '', label: 'Entire project' },
    ...(scope && !indexes.some(index => index.id === scope) ? [{ id: scope, label: 'Previously selected index unavailable' }] : []),
    ...indexes.map(index => ({ id: index.id, label: index.name }))];
  const within = node ?? asked?.within;
  function search(query = term, nextKind: SearchKind = kind, nextScope = scope) {
    const words = query.trim();
    if (!words || new TextEncoder().encode(words).length > 4096) {
      setValidation('Enter a search query of up to 4,096 bytes.');
      inputRef.current?.focus();
      return;
    }
    setValidation('');
    send(within ? { type: 'tree.search', id: within.id, query: words }
      : { type: 'search', query: words, kind: nextKind, ...(nextScope ? { scope: nextScope } : {}) });
  }
  const again = () => asked ? search(asked.query, asked.kind, asked.scope ?? '') : search();
  const form = page.SearchForm({
    query: term, kind: within ? 'passages' : kind, scope: within ? '' : scope, scopes, busy: state.busy,
    scopeLocked: !!within, inputRef: node => { inputRef.current = node; },
    type: value => { setValidation(''); setTerm(value); },
    search: () => search(),
    chooseKind: next => { setKind(next); if (asked || state.busy) search(asked?.query ?? term, next, scope); },
    chooseScope: next => { setScope(next); if (asked || state.busy) search(asked?.query ?? term, kind, next); },
  });
  const searched = state.coverage.filter(row => row.coverage === 'complete' || row.coverage === 'partial').length;
  const total = state.coverage.length || (scope ? 1 : indexes.length) || 1;
  const scored = state.scoredCount !== undefined ? state.results.slice(0, state.scoredCount) : state.results;
  const tail = state.scoredCount !== undefined ? state.results.slice(state.scoredCount) : [];
  const order = searchResultOrder(scored, row => row.id, state.codeScoring, state.scoredCodeIds, ordinary);
  const ordered = [...order.ordered, ...tail];
  const coverage: SearchCoverage[] = state.coverage.map(row => ({ indexId: row.indexId, name: row.name, kind: 'Scope', state: row.coverage, reasons: row.reasons, summary: row.summary }));
  const elsewhere = new Set(state.elsewhere ?? []), inContext = new Set(state.context), pinned = new Set(state.pinned);
  const rows: ResultRow<ComponentChildren>[] = ordered.map(row => {
    const held = state.rows?.[row.id] ?? {}, added = inContext.has(row.id);
    const ranked = order.scores.get(row.id);
    const locator = row.indexName + ' · ' + row.relative + ' · ' + (row.locator ?? (row.startLine === row.endLine ? 'line ' + row.startLine : 'lines ' + row.startLine + '–' + row.endLine))
      + (row.sourceState === 'moved' ? ' · Original moved' : row.sourceState === 'indexed_only' || row.sourceState === 'unchecked' ? ' · Original not verified' : '');
    const closeRow = () => { setFocus({ id: row.id, to: 'open' }); send({ type: 'row.close', id: row.id }); };
    const problems = (['open', 'add', 'file'] as const).flatMap(action => {
      const problem = held.problems?.[action];
      return problem ? [rowProblem(problem, action, row,
        () => { setFocus({ id: row.id, to: action === 'add' ? 'add' : 'open' }); send({ type: 'row.dismiss', id: row.id, action }); },
        () => send(action === 'add' ? { type: 'context', id: row.id, on: true } : action === 'open' ? { type: 'row.open', id: row.id } : { type: 'open', id: row.id }),
        () => send({ type: 'row.newer', id: row.id }), again)] : [];
    });
    const kept = held.kept !== undefined && added && !held.opened ? <p class="muted kept">{KEPT_PART(held.kept)}</p> : null;
    const away = elsewhere.has(row.id);
    const opened = held.opened ? <>{page.Passage({
      text: held.opened.text, close: closeRow,
      notes: [...held.opened.note ? [held.opened.note] : [], ...held.opened.truncated ? ['Only part of the cited span fits the response budget.'] : []],
      actions: [
        <button key="pin" type="button" data-help-action="pin-to-brief" aria-pressed={pinned.has(row.id)}
          onClick={() => send({ type: 'pin', id: row.id, on: !pinned.has(row.id) })}>{pinned.has(row.id) ? 'Unpin from brief' : 'Pin to brief'}</button>,
        <button key="file" type="button" disabled={away || held.openingFile} onClick={() => send({ type: 'open', id: row.id })}>Open file</button>,
        away ? <span key="why" class="why">{OTHER_FOLDER}</span> : null,
      ],
      details: <details><summary>Details</summary>
        <p>{row.indexName} · <code>{row.relative}</code> · {indexedVersion(row.origin.publication.token)}</p>
        {ui.TechnicalDetails({ value: held.opened.observation, filename: 'airk-passage-read.json', allowDownload: false })}
      </details>,
    })}</> : undefined;
    return {
      key: row.id, tag: row.relative.split('.').at(-1)?.toUpperCase() || row.role, title: row.name, locator,
      excerpt: row.text || undefined,
      score: ranked ? { label: 'Score ' + ranked.score.toFixed(2), title: searchScoreLabel(ranked, 2) } : undefined,
      added, opening: held.opening, adding: held.adding, opened,
      problem: problems.length || kept ? <>{kept}{problems}</> : undefined,
      titleRef: node => { if (node) titles.current.set(row.id, node); else titles.current.delete(row.id); },
      addRef: node => { if (node) adds.current.set(row.id, node); else adds.current.delete(row.id); },
      open: () => held.opened ? closeRow() : send({ type: 'row.open', id: row.id }),
      close: closeRow,
      toggle: () => send({ type: 'context', id: row.id, on: !added }),
    };
  });
  const notices: ComponentChildren[] = [];
  const partial = state.initialized && !state.busy ? partialCoverageLine(coverage, new Set()) : '';
  if (partial) notices.push(page.Notice(partial));
  if (state.rest === 'cut') notices.push(page.Notice(cutLine(state.cut ?? [])));
  if (state.moreError) notices.push(<div key="more">{page.Problem('Could not load more results.', state.moreError, [{ label: 'Try again', run: () => send({ type: 'search.more' }) }])}</div>);
  const unscored = state.results.length ? unscoredReason(within ? 'passages' : asked?.kind ?? kind, state.codeScoring, state.scoring) : undefined;
  const details = state.initialized && !state.failure ? page.SearchDetails({
    coverage, found: state.results.map(row => row.indexId), indexes: total, searched, indexing: 0,
    notes: [...state.outlineNotes ?? [], ...state.searchLimitNote ? [state.searchLimitNote] : [], ...state.scoringWithheld ? [state.scoringWithheld] : []],
    unscored, scoring: state.codeScoring ? searchScoringSummary(state.codeScoring) : unscored && unscoredSentence(unscored),
    extra: [<>
      {state.scoring ? <section aria-label="Local scoring">
        {(state as SearchState & { scoringLines?: string[] }).scoringLines?.map(line => <p key={line}>{line}</p>)}
        <button type="button" class="wk-link" onClick={() => send({ type: 'scoring.settings' })}>Open Local scoring settings</button>
      </section> : null}
      {state.searchRead ? ui.TechnicalDetails({ value: { search: state.searchRead, outlines: state.titleReads ?? [] }, filename: 'airk-search-evidence.json', allowDownload: false }) : null}
      {state.exportReady ? <button type="button" onClick={() => send({ type: 'export' })}>Export…</button> : null}
    </>],
  }) : null;
  const orderControl = order.canToggle ? <>
    {!ordinary && order.scores.size ? ' · Locally scored' : ''}{' · '}
    <button type="button" class="wk-link" data-help-action="show-order" aria-pressed={ordinary} onClick={() => setOrdinary(!ordinary)}>
      {ordinary ? 'Show scored order' : 'Show ordinary order'}</button></> : null;
  const failed = state.failure && !state.busy;
  return <>
    {form}
    {within ? page.Notice(`Searching within ${within.label}`, <button type="button" onClick={() => { clearNode(); send({ type: 'search.clear' }); inputRef.current?.focus(); }}>Search whole project</button>) : null}
    {validation ? <div class="alert" role="alert"><p>{validation}</p></div> : null}
    {state.busy && !state.results.length ? page.Results({ status: searchStatusLine({ matches: 0, searched: 0, indexes: total, busy: true }), rows: [] }) : null}
    {failed ? page.Failure({ failure: searchFailure(state.failure!), retry: again,
      raw: state.searchRead ? ui.TechnicalDetails({ value: state.searchRead, filename: 'airk-search-evidence.json', allowDownload: false }) : null }) : null}
    {!failed && state.initialized && (state.results.length || !state.busy) ? page.Results({
      status: searchStatusLine({ matches: state.results.length, searched, indexes: total, rest: state.rest }),
      order: orderControl, notices, details, rows,
      empty: page.NoMatches(projectName, asked?.query ?? state.query, within ? 'passages' : asked?.kind ?? kind, state.rest),
      more: state.rest === 'more' ? <button type="button" data-help-action="load-more-results" disabled={state.loadingMore}
        onClick={() => send({ type: 'search.more' })}>{state.loadingMore ? 'Loading more…' : 'Load more results'}</button> : null,
    }) : null}
    {!state.busy && !state.initialized && !failed ? page.BeforeSearch() : null}
  </>;
}
