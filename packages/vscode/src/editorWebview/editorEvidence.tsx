// SPDX-License-Identifier: Apache-2.0
// The Evidence page of the VS Code Workbench. What the person typed stays here while another page is on view. The
// extension host makes each read and holds the place of every row; this page names a row by its handle.
import { h, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { presentationComponents } from '../../../ui/src/presentation';
import { indexedVersion } from '../../../ui/src/workbench/search';
import { originalLocation } from '../../../ui/src/workbench/contextPage';
import type { SearchState } from '../workbench/contracts';
import {
  distinctPassages, evidencePageComponents, evidencePassages, initialEvidenceDraft, searchPassage, type CheckedPassage, type EvidencePassage,
} from './evidencePage';
import { useEditorImpact } from './editorImpact';
import { OTHER_FOLDER, stepCard } from './editorSearch';

const element = (tag: string, props: Record<string, unknown> | null, ...children: ComponentChildren[]) => h(tag, props, ...children);
const { EvidencePage, PlaceFacts, AnswerFacts } = evidencePageComponents<ComponentChildren>(element);
const ui = presentationComponents<ComponentChildren>(element);
type Send = (message: Record<string, unknown>) => void;

export function useEditorEvidence({ state, send, shown }: { state: SearchState; send: Send; shown: boolean }) {
  const [draft, change] = useState(initialEvidenceDraft);
  const [checked, setChecked] = useState<{ passage: EvidencePassage; source: string }>();
  const [report, setReport] = useState<string>();
  const [selected, select] = useState<{ index: string; path: string }>();
  const heading = useRef<HTMLElement | null>(null), titles = useRef(new Map<string, HTMLElement>());
  const { evidence, step } = state, project = state.projects?.find(row => row.id === state.project);
  const indexes = project?.indexes.length ? project.indexes : evidence?.folders ?? state.roots.map(({ id, name }) => ({ id, name }));
  // Other folders: what belongs to the old ones is taken away, and what was typed stays.
  const folders = JSON.stringify([state.tree?.binding ?? '', project?.id ?? '']), before = useRef(folders);
  useLayoutEffect(() => {
    if (before.current === folders) return;
    before.current = folders;
    setChecked(undefined); setReport(undefined); select(undefined);
    change(now => ({ ...now, passage: '', index: indexes.some(row => row.id === now.index) ? now.index : '' }));
  }, [folders]);
  const place = draft.form + (checked?.passage.key ?? ''), lastPlace = useRef(place);
  useLayoutEffect(() => {
    if (shown && lastPlace.current !== place) heading.current?.focus();
    lastPlace.current = place;
  }, [place]);

  const rows = { ...state.rows, ...evidence?.rows }, held = new Set(state.context), pinned = new Set(state.pinned), away = new Set(state.elsewhere ?? []);
  const { answer } = evidence ?? {};
  const passages = distinctPassages([...evidencePassages(answer?.rows ?? []), ...state.results.map(row => searchPassage({ key: row.id, title: row.name, path: row.relative,
    start: row.startLine, end: row.endLine, index: row.indexId, folder: row.indexName, revision: row.origin.publication.token, hash: row.contentHash, text: row.text }))]);
  const sourceOf = (key: string) => answer?.rows.find(row => row.source?.key === key)?.source ?? state.results.find(row => row.id === key);
  const original = (key: string): string | undefined => {
    const source = sourceOf(key);
    return source?.root ? originalLocation(source.root, source.origin.source_relative_path) : undefined;
  };
  const used = (passage: { index: string; path: string }) => select({ index: passage.index, path: passage.path });

  function check(passage: EvidencePassage) {
    const source = JSON.stringify([{ path: passage.path, start_line: passage.start, end_line: passage.end, revision: passage.revision, ...(passage.hash && { known_hash: passage.hash }) }]);
    used(passage);
    setChecked({ passage, source });
    send({ type: 'evidence.check', source, indexId: passage.index });
  }
  /** The host answers for the citation that it names. Until then the check goes on. */
  const outcome = (): CheckedPassage | undefined => {
    if (!checked) return undefined;
    const { passage, source } = checked, member = evidence?.batch?.source === source ? evidence.batch.checks[0]?.members[0] : undefined;
    if (evidence?.batch?.source === source) return { passage, state: member?.state ?? 'unchecked', code: member?.code };
    return evidence?.checkProblem?.source === source ? { passage, problem: evidence.checkProblem.message } : { passage, busy: true };
  };
  const reportProblem = report !== undefined && evidence?.checkProblem?.source === report ? { message: evidence.checkProblem.message, retry: false } : undefined;

  const stopped = step?.id === 'start' || step?.id === 'service', card = step && stepCard(step);
  const blocked = !step || !card ? undefined : stopped ? { why: 'Start AIRK Service to read evidence.' }
    : step.id === 'folders' ? { why: 'Choose folders for this window first.', action: <button type="button" class="wk-primary" onClick={() => send({ type: 'setup.folders' })}>Choose folders for this window</button> }
    : { why: card.reason, action: card.actions.length ? <button type="button" onClick={() => send(card.actions[0].message)}>{card.actions[0].label}</button> : undefined };

  const impact = useEditorImpact({ state, send, indexes: project?.indexes ?? [], blocked: blocked ?? (project ? undefined
    : { why: 'Choose folders for this window to read the impact of your changes.', action: <button type="button" onClick={() => send({ type: 'setup.folders' })}>Choose folders for this window</button> }) });
  const closeImpact = () => { impact.close(); requestAnimationFrame(() => heading.current?.focus()); };

  return {
    impact: impact.open, closeImpact: impact.close,
    page: (): JSX.Element => impact.shown ? impact.page(closeImpact) : <section aria-label="Project evidence">
      {stopped ? <div class="coverage" role="status"><span>{step.id === 'start' ? 'AIRK Service is stopped.' : 'AIRK Service is not ready.'}</span>
        <button type="button" class="wk-link" onClick={() => send({ type: 'management.open', screen: 'service' })}>Service and recovery</button></div> : null}
      {EvidencePage({
        draft, change, indexes, blocked, busy: evidence?.busy || undefined, answer, failure: evidence?.failure ?? reportProblem, passages,
        progress: <button type="button" class="wk-link" onClick={() => send({ type: 'management.open', screen: 'jobs' })}>View index progress</button>,
        read: request => { setReport(undefined); send({ type: 'evidence.read', ...request }); },
        retry: () => {
          const request = evidence?.failure?.request;
          if (request) send(request.arguments.cursor ? { type: 'evidence.next' } : { type: 'evidence.read', ...request });
        },
        more: () => send({ type: 'evidence.next' }),
        check, checkReport: (source, index) => { setReport(source); send({ type: 'evidence.check', source, ...(index && { indexId: index }) }); },
        batch: report !== undefined && evidence?.batch?.source === report ? evidence.batch : undefined, checked: outcome(),
        closeChecked: () => { setChecked(undefined); change(now => ({ ...now, form: 'find' })); },
        selected,
        row: key => ({ ...rows[key], ...(away.has(key) && { away: OTHER_FOLDER }) }),
        held: key => pinned.has(key) ? 'pinned' : held.has(key) ? 'context' : undefined,
        inspect: row => { used({ index: row.source!.origin.index_id, path: row.source!.path }); send({ type: 'row.open', id: row.source!.key }); },
        inspectNewer: row => send({ type: 'row.newer', id: row.source!.key }),
        close: row => { send({ type: 'row.close', id: row.source!.key }); titles.current.get(row.source!.key)?.focus(); },
        open: row => { used({ index: row.source!.origin.index_id, path: row.source!.path }); send({ type: 'open', id: row.source!.key }); },
        add: row => { used({ index: row.source!.origin.index_id, path: row.source!.path }); send({ type: 'context', id: row.source!.key, on: true }); },
        remove: row => send({ type: 'context', id: row.source!.key, on: false }),
        pin: row => send({ type: 'pin', id: row.source!.key, on: !pinned.has(row.source!.key) }),
        openChecked: passage => send({ type: 'open', id: passage.key }),
        impact: () => impact.open(),
        details: row => {
          const key = row.source!.key, opened = rows[key]?.opened;
          return <details><summary>Details</summary>{PlaceFacts({ folder: row.folder, path: row.source!.path, version: row.version ?? 'Unavailable',
            start: row.source!.start, end: row.source!.end, original: original(key) }, answer)}
            {opened ? ui.TechnicalDetails({ value: opened.observation, filename: 'airk-passage.json', label: 'Read as JSON', allowDownload: false }) : null}</details>;
        },
        checkedDetails: passage => <details><summary>Details</summary>{PlaceFacts({ ...passage, version: indexedVersion(passage.revision), original: original(passage.key) }, answer)}</details>,
        answerDetails: evidence?.observations.length ? <details><summary>Details</summary>
          {answer ? AnswerFacts(answer) : null}
          {evidence.followups?.length ? <div class="row-actions">{evidence.followups.map(({ id, label }) =>
            <button type="button" class="wk-link" key={id} disabled={!!evidence.busy || !!blocked} onClick={() => send({ type: 'evidence.follow', id })}>{label}</button>)}</div> : null}
          {evidence.omittedFollowups ? <p>Some related actions did not fit in this view.</p> : null}
          {ui.TechnicalDetails({ value: evidence.observations, filename: 'airk-evidence.json', label: 'Replies as JSON', allowDownload: false })}
          <button type="button" onClick={() => send({ type: 'evidence.export', target: 'evidence' })}>Export evidence</button>
        </details> : undefined,
        headingRef: node => { heading.current = node; },
        rowRef: (key, node) => { if (node) titles.current.set(key, node); else titles.current.delete(key); },
      })}
    </section>,
  };
}
