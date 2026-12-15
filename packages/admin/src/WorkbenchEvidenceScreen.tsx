// SPDX-License-Identifier: Apache-2.0
// The Evidence page of the browser Workbench. It stays in the document while another page is on view, so that the
// question, its result and a passage that is being added are still there on the way back.
import { h, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { checkEvidenceCitations, continuationOf, type EvidenceRequest, type EvidenceTask, type VerifiedRead } from '../../vscode/src/workbench/evidenceReads';
import { evidenceCoverage, projectEvidenceRows, type EvidenceBatch, type EvidenceRow } from '../../vscode/src/editorWebview/evidenceDesk';
import { evidencePageComponents, evidencePassages, evidenceSummary, initialEvidenceDraft, type CheckedPassage, type EvidenceAnswer, type EvidenceFailure, type EvidencePassage, type EvidenceRowState } from '../../vscode/src/editorWebview/evidencePage';
import { contextItem, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { indexedVersion, mergeCoverage, type SearchCitation } from '../../ui/src/workbench/search';
import type { QualifiedOrigin, WorkbenchExportPage } from '../../contracts-gen/i3';
import type { browserWorkbenchSearch, NativePacket } from './workbenchSearch';
import { composerIndexes } from './projectSpace';
import type { KnownSpace } from './recordBrowser';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { workbenchPresentation, workbenchReadProblem } from './WorkbenchPresentation';
import { currentSession } from './session';

export function evidenceExportPages(packets: readonly NativePacket[]): WorkbenchExportPage[] {
  return packets.flatMap(packet => {
    const reply = packet.response;
    return reply.kind === 'ok' ? [{ request: packet.request, response: reply.envelope.result }]
      : reply.kind === 'failed' ? [{ request: packet.request, response: reply.envelope }] : [];
  });
}

type Port = ReturnType<typeof browserWorkbenchSearch>;
type Action = 'open' | 'add';
const { EvidencePage } = evidencePageComponents<ComponentChildren>((tag, props, ...children) => h(tag, props, ...children));
const LEGACY_TASKS: Record<string, EvidenceTask> = {
  '#code/symbols': 'airk_symbols', '#code/references': 'airk_references', '#code/outline': 'airk_outline', '#evidence/inspector': 'airk_file_info',
};
const lineLabel = (start: number, end: number) => start === end ? 'line ' + start : `lines ${start}–${end}`;

export function WorkbenchEvidenceScreen({ port, project, scopeKey, citations, items, bookmark, add, update, notAdded, openFile, original, impact, showProgress }: {
  port: Port; project: KnownSpace; scopeKey: string;
  /** What the last search found, offered in the citation form beside the passages of this page. */
  citations: readonly SearchCitation[]; items: readonly ContextItem[];
  /** The address anchor of an older bookmark, which chooses the form that it named. */
  bookmark: string;
  /** Gives the reason if the passage cannot be added. `asked` is the time of the person's request, from `performance.now()`. */
  add(item: ContextItem, asked: number): string | undefined; update(item: ContextItem): void;
  notAdded(passage: string, source: { index_id: string; source_root_id: string; source_relative_path: string }, reason: string): void;
  openFile(file: { path: string; indexedPath: string; origin: QualifiedOrigin }, cited?: { first: number; last: number }): void;
  original(origin: QualifiedOrigin): string | undefined;
  impact(): void; showProgress(): void;
}): JSX.Element {
  const [draft, change] = useState(initialEvidenceDraft);
  const [busy, setBusy] = useState<'read' | 'continue' | 'check'>();
  const [answer, setAnswer] = useState<EvidenceAnswer>();
  const [failure, setFailure] = useState<EvidenceFailure>();
  const [next, setNext] = useState<EvidenceRequest>();
  const [observations, setObservations] = useState<NativePacket[]>([]);
  const [batch, setBatch] = useState<EvidenceBatch>();
  const [checked, setChecked] = useState<CheckedPassage>();
  const [rows, setRows] = useState<Record<string, EvidenceRowState & { native?: NativePacket; origin?: QualifiedOrigin }>>({});
  const [selected, select] = useState<{ index: string; path: string }>();
  const [indexing, setIndexing] = useState<ReadonlySet<string>>(new Set());
  const [factName, setFactName] = useState('');
  const epoch = useRef(0), mounted = useRef(true), rowTickets = useRef(new Map<string, number>());
  /** The passages that are being read for the context. The value says whether the person also pinned it meanwhile. */
  const adding = useRef(new Map<string, { pinned: boolean }>());
  const heading = useRef<HTMLElement | null>(null), titles = useRef(new Map<string, HTMLElement>());
  const held = useRef(items);
  held.current = items;
  const scope = useRef(scopeKey);
  const indexes = useMemo(() => composerIndexes(project).map(({ id, name }) => ({ id, name })), [project.members]);
  const name = (id: string) => project.members.find(member => member.id === id)?.name ?? 'Unavailable folder';
  const exportPages = useMemo(() => evidenceExportPages(observations), [observations]);
  const passages = useMemo(() => {
    const found = [...evidencePassages(answer?.rows ?? []), ...citations.map((hit): EvidencePassage => ({ key: JSON.stringify([hit.indexId, hit.rootId, hit.relative,
      hit.revision, hit.range.start, hit.range.end, hit.hash ?? null]), title: hit.title, path: hit.path, start: hit.range.start, end: hit.range.end, index: hit.indexId,
      folder: hit.indexName, revision: hit.revision, version: indexedVersion(hit.revision), hash: hit.hash, text: hit.text }))];
    return [...new Map(found.map(row => [row.key, row])).values()];
  }, [answer, citations]);

  useLayoutEffect(() => { mounted.current = true; return () => { mounted.current = false; epoch.current++; }; }, []);
  // Other folders: an answer of the old ones is taken away, and what was typed stays.
  useLayoutEffect(() => {
    if (scope.current === scopeKey) return;
    scope.current = scopeKey;
    epoch.current++;
    setBusy(undefined); setAnswer(undefined); setFailure(undefined); setNext(undefined); setObservations([]);
    setBatch(undefined); setChecked(undefined); setRows({}); select(undefined); setIndexing(new Set());
    rowTickets.current.clear();
    change(shown => ({ ...shown, passage: '', index: indexes.some(row => row.id === shown.index) ? shown.index : '' }));
  }, [scopeKey]);
  useLayoutEffect(() => {
    if (bookmark === '#evidence/checker') change(shown => ({ ...shown, form: 'citation', passage: '' }));
    else if (LEGACY_TASKS[bookmark]) change(shown => ({ ...shown, form: 'find', task: LEGACY_TASKS[bookmark] }));
  }, [bookmark]);
  const place = draft.form + (checked?.passage.key ?? '');
  const lastPlace = useRef(place);
  useLayoutEffect(() => {
    if (lastPlace.current !== place) heading.current?.focus();
    lastPlace.current = place;
  }, [place]);

  function reading() {
    const ticket = ++epoch.current, session = currentSession();
    const current = () => mounted.current && ticket === epoch.current && session === currentSession();
    return { current, check: () => { if (!current()) throw Error('The project evidence view has changed.'); } };
  }
  const failed = (cause: unknown, folder: string, request: EvidenceRequest) => {
    const why = workbenchReadProblem(cause, 'reading evidence'), said = `AIRK could not read ${folder}.`;
    setFailure({ message: why.startsWith('AIRK could not read') ? why : said + ' ' + why, retry: true, request });
  };
  const folderOf = (request: EvidenceRequest) => {
    const chosen = request.arguments.index_ids;
    return Array.isArray(chosen) && chosen.length === 1 ? name(String(chosen[0])) : indexes.length === 1 ? indexes[0].name : 'the selected folders';
  };

  async function read(request: EvidenceRequest, more = false) {
    if (busy) return;
    const { current, check } = reading(), packets: NativePacket[] = [];
    setBusy(more ? 'continue' : 'read');
    setFailure(undefined);
    if (!more) { setBatch(undefined); setIndexing(new Set()); }
    try {
      const capture = await port.captureEvidence(check);
      const { payload } = await capture.read(request, check, packet => packets.push(packet), true);
      check();
      const only = request.arguments.index_ids, projected = projectEvidenceRows(payload, name, Array.isArray(only) && only.length === 1 ? String(only[0]) : undefined);
      const { folders, readiness } = evidenceCoverage(payload, name), cursor = continuationOf(payload);
      const refused = projected.find(row => row.problem);
      if (refused && projected.every(row => row.problem || row.partial)) {
        // Nothing could be read. What was shown before is still what AIRK knows.
        const { message, nextStep, again } = refused.problem!;
        setFailure({ message: `AIRK could not read ${folderOf(request)}. ${message} ${nextStep}`, retry: again, request });
        if (!answer) setObservations(packets);
        return;
      }
      setNext(cursor ? { ...request, arguments: { ...request.arguments, cursor } } : undefined);
      if (more) {
        setObservations(shown => [...shown, ...packets]);
        setAnswer(shown => shown && { ...shown, rows: [...shown.rows.filter(row => !row.partial), ...projected], more: !!cursor,
          folders: mergeCoverage(shown.folders, folders), readiness: [...new Set([...shown.readiness, ...readiness])] });
      } else {
        setObservations(packets);
        setRows({});
        rowTickets.current.clear();
        setAnswer({ request, rows: projected, folders, readiness, more: !!cursor });
      }
      for (const row of folders) {
        if (!row.reasons.includes('unpublished')) continue;
        void port.indexingJob(row.indexId, check).then(job => { if (current() && job) setIndexing(shown => new Set([...shown, row.indexId])); })
          .catch(() => { /* The notice then keeps the reason that the read gave. */ });
      }
    } catch (cause) {
      if (current()) failed(cause, folderOf(request), request);
    } finally {
      if (current()) setBusy(undefined);
    }
  }

  async function checkCitations(source: string, index: string | undefined, done: (batch: EvidenceBatch) => void, refused: (message: string) => void) {
    if (busy) return;
    const { current, check } = reading();
    setBusy('check');
    setFailure(undefined);
    try {
      const capture = await port.captureEvidence(check);
      const result = await checkEvidenceCitations(source, (request): Promise<VerifiedRead> => capture.read(
        index ? { ...request, arguments: { ...request.arguments, index_ids: [index] } } : request, check, packet => setObservations(shown => [...shown, packet]), true));
      check();
      done(result);
    } catch (cause) {
      if (current()) refused(workbenchReadProblem(cause, 'checking this citation'));
    } finally {
      if (current()) setBusy(undefined);
    }
  }
  function checkPassage(passage: EvidencePassage) {
    const citation = { path: passage.path, start_line: passage.start, end_line: passage.end, revision: passage.revision, ...(passage.hash && { known_hash: passage.hash }) };
    select({ index: passage.index, path: passage.path });
    setChecked({ passage, busy: true });
    void checkCitations(JSON.stringify([citation]), passage.index,
      ({ checks: [row] }) => setChecked({ passage, state: row?.members[0]?.state ?? 'unchecked', code: row?.members[0]?.code }),
      problem => setChecked({ passage, problem }));
  }

  const setRow = (key: string, next: Partial<(typeof rows)[string]>) => setRows(shown => ({ ...shown, [key]: { ...shown[key], ...next } }));
  const settle = (key: string, action: Action, next: Partial<(typeof rows)[string]>, problem?: { message: string; refused?: boolean }) =>
    setRows(shown => ({ ...shown, [key]: { ...shown[key], ...next, problems: { ...shown[key]?.problems, [action]: problem } } }));
  /** A newer press of the same kind, another read or other folders end what a row shows. */
  function rowRead(key: string, action: Action) {
    const id = action + key, ticket = (rowTickets.current.get(id) ?? 0) + 1, at = scope.current, session = currentSession();
    rowTickets.current.set(id, ticket);
    const ended = () => !mounted.current || session !== currentSession();
    const alive = () => !ended() && scope.current === at && rowTickets.current.get(id) === ticket;
    return { alive, ended };
  }
  function citationOf(row: EvidenceRow): SearchCitation {
    const { origin, path, start, end, hash, key } = row.source!;
    return { key, indexId: origin.index_id, indexName: row.folder, rootId: origin.source_root_id, projects: origin.project_ids, path, relative: origin.source_relative_path,
      revision: origin.publication.token, range: { start: start!, end: end ?? start! }, title: row.title, label: lineLabel(start!, end ?? start!), kind: 'Passage', sourceState: 'document', text: row.text, hash };
  }
  const used = (row: EvidenceRow) => select({ index: row.source!.origin.index_id, path: row.source!.path });

  async function inspect(row: EvidenceRow) {
    const { key } = row.source!, { alive } = rowRead(key, 'open');
    used(row);
    settle(key, 'open', { opening: true });
    try {
      const found = await port.openCitation(citationOf(row), () => { if (!alive()) throw Error('The passage is no longer asked for.'); });
      if (!alive()) return;
      settle(key, 'open', { opening: false, native: found.native, ...(found.content && { opened: found.content, origin: found.origin }) },
        found.content ? undefined : { message: workbenchReadProblem(Error(found.error), 'opening this passage') });
    } catch (cause) {
      if (alive()) settle(key, 'open', { opening: false }, { message: workbenchReadProblem(cause, 'opening this passage') });
    }
  }
  function close(row: EvidenceRow) {
    const { key } = row.source!;
    rowRead(key, 'open');
    settle(key, 'open', { opening: false, opened: undefined });
    titles.current.get(key)?.focus();
  }

  const itemOf = (key: string) => held.current.find(item => item.key === key);
  const active = (key: string) => { const item = itemOf(key); return item && !item.evidence.removed ? item : undefined; };
  async function collect(row: EvidenceRow, pinned: boolean) {
    const source = row.source!, { key } = source, waiting = adding.current.get(key), asked = performance.now();
    used(row);
    if (waiting) {
      // The passage is read once. Pinning it meanwhile only changes what happens with it.
      waiting.pinned ||= pinned;
      setRow(key, { pinning: waiting.pinned });
      return;
    }
    const keep = (origin: QualifiedOrigin, text: string, pin: boolean) => {
      const item = contextItem(key, row.title, origin, text, { first: source.start!, last: source.end ?? source.start! }, pin);
      const refused = add({ ...item, sourceHash: source.hash, indexedPath: source.path }, asked);
      return refused ? { message: refused, refused: true } : undefined;
    };
    const here = rows[key];
    if (here?.opened && here.origin) {
      settle(key, 'add', {}, keep(here.origin, here.opened.text, pinned));
      return;
    }
    const wish = { pinned }, { alive, ended } = rowRead(key, 'add');
    adding.current.set(key, wish);
    settle(key, 'add', { adding: true, pinning: pinned });
    let problem: { message: string; refused?: boolean } | undefined;
    try {
      // The person asked for this passage. Another read does not cancel it, and other folders are checked when it arrives.
      const found = await port.openCitation(citationOf(row), () => { if (ended()) throw Error('The session ended.'); });
      if (found.refused) problem = { message: found.refused, refused: true };
      else if (found.content && found.origin) problem = keep(found.origin, found.content.text, wish.pinned);
      else problem = { message: `AIRK could not read this excerpt from ${(row.version ?? 'its indexed version').toLowerCase()}. Search again or retry the read.` };
    } catch (cause) {
      problem = { message: workbenchReadProblem(cause, 'adding this passage') };
    } finally {
      if (adding.current.get(key) === wish) adding.current.delete(key);
    }
    if (ended()) return;
    if (alive()) settle(key, 'add', { adding: false, pinning: false }, problem);
    else if (problem) notAdded(`${source.origin.source_relative_path}, ${lineLabel(source.start!, source.end ?? source.start!)}`, source.origin, problem.message);
  }
  function pin(row: EvidenceRow) {
    const item = active(row.source!.key);
    if (item) update({ ...item, evidence: { ...item.evidence, pinned: !item.evidence.pinned } });
    else void collect(row, true);
  }
  function remove(row: EvidenceRow) {
    const item = active(row.source!.key);
    if (item) update({ ...item, evidence: { ...item.evidence, removed: true } });
  }
  const open = (source: NonNullable<EvidenceRow['source']>) => openFile({ path: source.origin.source_relative_path, indexedPath: source.path, origin: source.origin },
    source.start === undefined ? undefined : { first: source.start, last: source.end ?? source.start });

  /** The rows of a passage, wherever it was found, that know its whole origin. */
  const sourceOf = (passage: EvidencePassage) => answer?.rows.find(row => row.source?.key === passage.key)?.source;
  const placeDetails = (folder: string, path: string, version: string, lines: string, origin: QualifiedOrigin | undefined) => <dl class="reviewed">
    <dt>Folder</dt><dd>{folder}</dd><dt>Source</dt><dd>{[path, lines].filter(Boolean).join(' · ')}</dd>
    <dt>Indexed version</dt><dd>{version}</dd><dt>Original location</dt><dd>{origin && original(origin) || 'Unavailable'}</dd>
    {answer && <><dt>Coverage</dt><dd>{evidenceSummary({ ...answer, rows: [], readiness: [] }).replace(/^0 matches( · )?/, '') || 'Unavailable'}</dd>
      <dt>Continuation</dt><dd>{answer.more ? 'Another page is available' : 'No further page'}</dd></>}
  </dl>;

  const facts = bookmark === '#docs/facts';
  return <section aria-label="Project evidence">
    {facts && <section class="wk-card" aria-label="Find document facts"><form class="wk-evidence-form" onSubmit={event => {
      event.preventDefault();
      void read({ tool: 'airk_document_facts', arguments: { limit: 50, ...(factName.trim() && { name: factName.trim() }) } });
    }}>
      <label>Document fact name <input value={factName} onInput={event => setFactName(event.currentTarget.value)}/></label>
      <button type="submit" disabled={!!busy || !indexes.length}>Find document facts</button>
    </form></section>}
    {EvidencePage({
      draft, change, indexes, busy, answer, failure, indexing, passages, batch, checked, selected,
      blocked: indexes.length ? undefined : { why: 'This project has no folder that AIRK can read.', action: <button type="button" onClick={showProgress}>Manage this project</button> },
      progress: <button type="button" class="wk-link" onClick={showProgress}>View index progress</button>,
      read: request => void read(request), retry: () => { if (failure?.request) void read(failure.request, !!failure.request.arguments.cursor); },
      more: () => { if (next) void read(next, true); },
      check: checkPassage, checkReport: (report, index) => { setBatch(undefined); void checkCitations(report, index, setBatch, message => setFailure({ message, retry: false })); },
      closeChecked: () => { setChecked(undefined); change(shown => ({ ...shown, form: 'find' })); },
      row: key => rows[key] ?? {}, held: key => { const item = active(key); return item ? item.evidence.pinned ? 'pinned' : 'context' : undefined; },
      inspect: row => void inspect(row), close, open: row => { used(row); open(row.source!); },
      add: row => void collect(row, false), remove, pin,
      openChecked: passage => {
        const source = sourceOf(passage), hit = citations.find(row => row.path === passage.path && row.indexId === passage.index && row.revision === passage.revision);
        if (source) open(source);
        else if (hit) {
          void port.openCitation(hit, () => { if (!mounted.current) throw Error('The page was closed.'); }).then(found => {
            if (found.origin) openFile({ path: hit.relative, indexedPath: hit.path, origin: found.origin }, { first: hit.range.start, last: hit.range.end });
            else setChecked(shown => shown?.passage.key === passage.key ? { passage, problem: 'AIRK could not open this file. Check the citation again.' } : shown);
          }, cause => setChecked(shown => shown?.passage.key === passage.key ? { passage, problem: workbenchReadProblem(cause, 'opening this file') } : shown));
        }
      },
      impact,
      details: row => <details><summary>Details</summary>{placeDetails(row.folder, row.source!.path, row.version ?? 'Unavailable',
        lineLabel(row.source!.start!, row.source!.end ?? row.source!.start!), row.source!.origin)}
        {rows[row.source!.key]?.native && workbenchPresentation.TechnicalDetails({ value: rows[row.source!.key].native, filename: 'airk-passage.json', label: 'Read as JSON' })}</details>,
      checkedDetails: passage => <details><summary>Details</summary>{placeDetails(passage.folder, passage.path, passage.version, lineLabel(passage.start, passage.end), sourceOf(passage)?.origin)}</details>,
      answerDetails: exportPages.length > 0 ? <details><summary>Details</summary>
        {answer && <dl class="reviewed"><dt>Returned</dt><dd>{evidenceSummary({ ...answer, folders: [], readiness: [] })}</dd>
          {answer.folders.map(row => <><dt>{row.name}</dt><dd>{row.state === 'complete' ? 'Searched' : row.state === 'partial' ? 'Partly searched' : 'Not searched'}</dd></>)}
          <dt>Continuation</dt><dd>{answer.more ? 'Another page is available' : 'No further page'}</dd></dl>}
        {workbenchPresentation.TechnicalDetails({ value: exportPages, filename: 'airk-evidence.json', label: 'Replies as JSON' })}
        <WorkbenchExportControls project={project.id} kind="evidence" pages={exportPages} />
      </details> : undefined,
      headingRef: node => { heading.current = node; },
      rowRef: (key, node) => { if (node) titles.current.set(key, node); else titles.current.delete(key); },
    })}
  </section>;
}
