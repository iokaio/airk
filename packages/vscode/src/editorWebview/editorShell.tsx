// SPDX-License-Identifier: Apache-2.0
// The VS Code Workbench page: the shared title, menu and pages of the browser Workbench, with the conversation beside them.
// The extension host holds the search, the draft and the turn. This page shows them and sends what the person pressed.
import { contextScoringLines } from '../scoringPresentation';
import { h, render, type ComponentChildren, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { EditorRecords } from './editorRecords';
import { indexedVersion } from '../../../ui/src/workbench/search';
import { fields } from '../../../ui/src/workbench/search';
import { createNameResolver } from '../../../ui/src/nameResolver';
import { presentError } from '../../../ui/src/errorCatalog';
import { presentationComponents } from '../../../ui/src/presentation';
import { evidencePayload, evidenceTaskRequest, type EvidenceRequest } from '../workbench/evidenceReads';
import { evidenceDeskComponents, initialEvidenceDraft, projectEvidenceRows } from './evidenceDesk';
import { projectTree } from '../../../ui/src/workbench/projectTree';
import { workbenchComponents } from '../../../ui/src/workbench/shell';
import { readableScreenContext, roleReviewComponents } from '../../../ui/src/workbench/roleReview';
import { reviewRows } from '../../../ui/src/workbench/searchPage';
import { textBytes, trimSelection, type ContextItem } from '../../../ui/src/workbench/composeDraft';
import type { ConversationTab } from '../../../ui/src/workbench/conversation';
import type { WorkbenchDestinationId } from '../../../ui/src/destinations';
import type { ContextDraft, SearchState, WorkbenchResultDestination } from '../workbench/contracts';
import { EditorSearch, page, StepPage } from './editorSearch';
import { CompareSources } from '../../../admin/src/BrowserContextPage';
import { EditorConversation, turnInFlight, type InstructionCatalog } from './editorConversation';
import '../../../ui/src/workbench/shell.css';
import '../../../ui/src/workbench/searchPage.css';
import '../../../ui/src/workbench/records.css';

const element = (tag: string, props: Record<string, unknown> | null, ...children: ComponentChildren[]) => h(tag, props, ...children);
const ui = presentationComponents<ComponentChildren>(element);
const desk = evidenceDeskComponents<ComponentChildren>(element);
const { Tree } = workbenchComponents<ComponentChildren>(element);
const { ContextItems } = roleReviewComponents<ComponentChildren>(element);
const lookup = (id: string) => document.getElementById(id)!;
type Send = (message: Record<string, unknown>) => void;

export function workbenchErrorText(error: string, action: string) {
  const diagnosis = presentError({ code: /^([a-z][a-z0-9_]+)(?:\s|$)/.exec(error)?.[1] }, { action, dispatch: 'read' });
  return diagnosis.message + ' ' + diagnosis.nextStep;
}

function EvidenceDesk({ state, send }: { state: SearchState; send: Send }) {
  const [draft, setDraft] = useState(initialEvidenceDraft);
  const [problem, setProblem] = useState('');
  const [retry, setRetry] = useState<{ input: EvidenceRequest; scope: string }>();
  const names = createNameResolver([...state.roots.map(row => ({ kind: 'index' as const, id: row.id, name: row.name, folder: row.root })),
    ...(state.reviewProjects ?? []).flatMap(project => project.members.map(row => ({
      kind: 'index' as const, id: row.id, name: row.name, folder: row.roots[0]?.path,
    })))]);
  const name = (id: string) => names.resolve('index', id).label;
  const scope = state.scope?.index_ids ?? [...new Set([
    ...state.roots.map(row => row.id),
    ...(state.reviewProjects ?? []).flatMap(project => project.members.map(index => index.id)),
  ])];
  const scopeKey = JSON.stringify(state.scope ?? scope);
  const evidence = state.evidence;
  const error = evidence?.error && presentError({ code: evidence.error }, { action: 'reading evidence', dispatch: 'read' });
  const receipts = evidence?.observations ?? [];
  const rows = receipts.flatMap(value => {
    const body = evidencePayload(value.response);
    const selected = fields(fields(value.request).arguments).index_ids;
    const origin = Array.isArray(selected) && selected.length === 1 && typeof selected[0] === 'string' ? selected[0] : undefined;
    return body ? projectEvidenceRows(body, name, origin) : [];
  });
  const read = (input: EvidenceRequest) => {
    setProblem('');
    setRetry({ input, scope: scopeKey });
    send({ type: 'evidence.read', ...input });
  };
  return <section aria-label="Project evidence">
    <button type="button" onClick={() => send({ type: 'impact.open' })}>Impact and agent facts</button>
    {desk.Form({ draft, change: value => { setRetry(undefined); setDraft(value); }, indexes: scope.map(id => ({ id, name: name(id) })), disabled: !!evidence?.busy || !scope.length,
      passages: state.results.map(row => ({ key: row.id, title: row.name, path: row.relative, start: row.startLine,
        end: row.endLine, index: row.indexId, revision: row.origin.publication.token, hash: row.contentHash })),
      request: evidenceTaskRequest, invalid: setProblem,
      read,
      check: (source, indexId) => { setProblem(''); setRetry(undefined); send({ type: 'evidence.check', source, ...(indexId && { indexId }) }); },
    })}
    {evidence?.busy ? ui.LoadingState({ message: 'Reading evidence…' }) : null}
    {problem || error ? <p role="alert">{problem || (error && error.message + ' ' + error.nextStep)}</p> : null}
    {!evidence?.busy && !error ? desk.Results({ rows, batch: evidence?.batch, observed: !!receipts.length, name,
      retry: retry?.scope === scopeKey ? () => read(retry.input) : undefined }) : null}
    {evidence?.hasNext && <button type="button" onClick={() => { setRetry(undefined); send({ type: 'evidence.next' }); }}>Load more evidence</button>}
    {evidence?.followups?.map(({ id, label }) => <button type="button" key={id} onClick={() => send({ type: 'evidence.follow', id })}>{label}</button>)}
    {!!evidence?.omittedFollowups && <p>Some related actions did not fit in this view.</p>}
    {!!receipts.length && <>
      {ui.TechnicalDetails({ value: receipts, filename: 'airk-evidence.json', allowDownload: false })}
      <button type="button" onClick={() => send({ type: 'evidence.export', target: 'evidence' })}>Export evidence</button>
    </>}
  </section>;
}

function EditExcerpt({ item, folder, send }: { item: ContextDraft; folder: string; send: Send }) {
  const [mode, setMode] = useState<'trim' | 'edit'>();
  const [draft, setDraft] = useState('');
  const [problem, setProblem] = useState('');
  const selection = useRef<HTMLTextAreaElement>(null);
  const trigger = useRef<HTMLButtonElement | null>(null);
  useLayoutEffect(() => { if (mode) selection.current?.focus({ preventScroll: true }); }, [mode]);
  const edit = (next: 'trim' | 'edit', button: HTMLButtonElement) => {
    trigger.current = button;
    setMode(next);
    setProblem('');
  };
  const close = () => {
    trigger.current?.focus();
    trigger.current = null;
    setProblem('');
    setMode(undefined);
  };
  const action = (value: string, fields: Record<string, unknown> = {}) => {
    close();
    send({ type: 'composer.item', id: item.id, action: value, ...fields });
  };
  const screen = 'screen_context' in item.origin;
  const excerptActions = item.removed ? null : <>
    <button type="button" onClick={event => edit('trim', event.currentTarget)}>Trim excerpt</button>
    <button type="button" onClick={event => { setDraft(item.text); edit('edit', event.currentTarget); }}>Edit excerpt</button>
  </>;
  const excerptEditor = <>
  {!item.removed && mode === 'trim' && <div class="wk-excerpt-editor">
    <label>Select the text to keep<textarea readOnly ref={selection} rows={3} value={item.originalText} /></label>
    <button type="button" onClick={() => {
      const area = selection.current;
      const selectionEdit = area && trimSelection(item.originalText, area.selectionStart, area.selectionEnd);
      if (!selectionEdit) { setProblem('Select text in the original excerpt.'); area?.focus(); return; }
      action('trim', selectionEdit.trim);
    }}>Keep selection</button>
    <button type="button" onClick={close}>Cancel</button>
  </div>}
  {!item.removed && mode === 'edit' && <div class="wk-excerpt-editor">
    <label>Edited excerpt<textarea ref={selection} rows={3} value={draft} onInput={event => setDraft(event.currentTarget.value)} /></label>
    <button type="button" onClick={() => {
      if (textBytes(draft) > 65536) { setProblem('Shorten the edited excerpt to 64 KB.'); return; }
      action('edit', { text: draft });
    }}>Save excerpt</button>
    <button type="button" onClick={close}>Cancel</button>
  </div>}
  {problem ? <p role="alert">{problem}</p> : null}
  </>;
  return <details class="wb-citation">
    <summary>{item.label} · {item.removed ? 'Removed' : item.edit === 'trimmed' ? 'Trimmed' : item.edit === 'edited' ? 'Edited' : 'Original'}{item.pinned && !item.removed ? ' · Pinned' : ''}</summary>
    {'screen_context' in item.origin ? <p>From this screen</p> : <p>{folder} · {item.origin.source_relative_path}
      {item.lines ? ' · lines ' + item.lines.first + '–' + item.lines.last : ''} · {indexedVersion(item.origin.publication.token)}</p>}
    {'screen_context' in item.origin ? <>
      <pre class="wb-compose-text">{readableScreenContext(item.origin.screen_context.operation, item.text)}</pre>
      {ui.TechnicalDetails({ value: item.text, filename: 'airk-screen-context.json', allowDownload: false, extraActions: <>{excerptActions}{excerptEditor}</> })}
    </> : <pre class="wb-compose-text">{item.text}</pre>}
    <div class="wb-actions">
      <button type="button" onClick={() => action(item.removed ? 'restore' : 'remove')}>{item.removed ? 'Restore item' : 'Remove item'}</button>
      {!item.removed && <>
        <button type="button" onClick={() => action('pin')}>{item.pinned ? 'Unpin item' : 'Pin item'}</button>
        {!screen && excerptActions}
        {item.edit !== 'original' && <button type="button" onClick={() => action('original')}>Restore original excerpt</button>}
      </>}
    </div>
    {!screen && excerptEditor}
  </details>;
}

function asItem(item: ContextDraft): ContextItem {
  return { key:item.id, title:item.label, sourceHash:item.sourceHash, evidence:{id:item.nativeId, origin:item.origin, lines:item.lines,
    original_text:item.originalText, edit:item.edit === 'edited' ? {replace:item.text} : item.edit === 'trimmed'
      ? {trim:{start:item.trimStart!,end:item.trimEnd!}} : 'original', pinned:item.pinned, removed:item.removed} };
}


const CHOOSE_FOLDERS = 'choose-folders';
const itemCount = (count: number) => count === 1 ? '1 item' : count.toLocaleString('en-US') + ' items';
const PAGE_TITLES: Record<WorkbenchDestinationId, string> = {
  search: 'Search', evidence: 'Evidence', context: 'Context', activity: 'Activity', records: 'Records', management: 'Management', help: 'Help',
};
const ARRIVALS: Record<WorkbenchResultDestination, WorkbenchDestinationId> = {
  Search: 'search', 'Evidence desk': 'evidence', 'Run activity': 'activity', 'Local records': 'records',
};
/** The instructions that the page offers. The host writes them into the document once. */
const catalog = (): InstructionCatalog => (globalThis as { AIRK_INSTRUCTIONS?: InstructionCatalog }).AIRK_INSTRUCTIONS ?? { base: '', activities: [] };

/** The tree node with this id, for the line that says where a search looks. */
function nodeLabel(nodes: readonly { id: string; label: string; children?: readonly unknown[] }[] | undefined, id: string): string | undefined {
  for (const node of nodes ?? []) {
    if (node.id === id) return node.label;
    const found = nodeLabel(node.children as typeof nodes, id);
    if (found) return found;
  }
}

/** The project of this window, and the line under it. */
function projectPicker(state: SearchState, send: Send, retained?: { id: string; name: string }): { menu: JSX.Element; folders: string } {
  const step = state.step, projects = state.projects ?? [];
  const current = projects.find(row => row.id === state.project);
  if (step?.id === 'connecting') return { menu: <select aria-label="Project" disabled><option>Loading…</option></select>, folders: 'Loading projects…' };
  const blocked = step && step.id !== 'indexing' && step.id !== 'index-failed' && step.id !== 'index';
  const stoppedProject = step?.id === 'start' ? current ?? retained : undefined;
  if (stoppedProject) return {
    menu: <select aria-label="Project" disabled><option value={stoppedProject.id}>{stoppedProject.name}</option></select>,
    folders: 'AIRK Service is stopped',
  };
  if (blocked || !projects.length) return { menu: <select aria-label="Project" disabled><option>No project</option></select>,
    folders: step?.id === 'folders' ? 'No project chosen' : step?.id === 'index' ? 'No indexed folders' : 'No folders yet' };
  const count = current?.indexes.length ?? 0;
  return {
    menu: <select aria-label="Project" data-help-action="choose-project" value={current?.id ?? ''}
      onChange={event => {
        const value = event.currentTarget.value;
        event.currentTarget.value = current?.id ?? '';
        if (value === CHOOSE_FOLDERS) send({ type: 'setup.folders' });
        else send({ type: 'project', id: value });
      }}>
      {projects.map(row => <option key={row.id} value={row.id} selected={row.id === current?.id}>{row.name || 'Unnamed project'}</option>)}
      <option value={CHOOSE_FOLDERS}>Choose folders for this window…</option>
    </select>,
    folders: step?.id === 'indexing' ? '1 folder, indexing' : !count ? 'No indexed folders' : count === 1 ? '1 indexed folder' : count + ' indexed folders',
  };
}

function Editor({ state, send }: { state: SearchState; send: Send }) {
  const [destination, setDestination] = useState<WorkbenchDestinationId>('search');
  const [tab, setTab] = useState<ConversationTab>('Conversation');
  const [reviewOpen, setReviewOpen] = useState(false);
  const [filesOpen, openFiles] = useState(false);
  const [node, selectNode] = useState<{ id: string; label: string }>();
  const query = useRef<HTMLInputElement | null>(null);
  const heading = useRef<HTMLHeadingElement | null>(null);
  const c = state.composer, items = c.items.map(asItem), included = items.filter(item => !item.evidence.removed);
  const liveReviewProject = state.reviewProjects?.find(row => row.id === state.project);
  const lastReview = useRef<{ project: NonNullable<typeof liveReviewProject>; generation?: number }>();
  if (liveReviewProject) lastReview.current = { project: liveReviewProject, generation: state.recordScopeGeneration };
  else if (state.project && state.project !== lastReview.current?.project.id) lastReview.current = undefined;
  const retained = lastReview.current;
  const reviewProject = liveReviewProject ?? (retained && (
    state.step?.id === 'start' && retained.generation === state.recordScopeGeneration ? retained.project
      : { ...retained.project, members: [] }
  ));
  // A prepared message opens its review where it was asked for. Leaving that page first takes the preview back.
  const packet = c.preview?.request && !c.preview.blocked ? c.preview.request.packet_id : undefined;
  const seen = useRef<string>();
  useLayoutEffect(() => {
    if (!packet) { setReviewOpen(false); return; }
    if (seen.current === packet) return;
    seen.current = packet;
    setReviewOpen(true);
    setDestination('search');
    requestAnimationFrame(() => heading.current?.focus());
  }, [packet]);
  function go(next: WorkbenchDestinationId) {
    if (next !== destination) {
      send({ type: 'page.left' });
      if (c.preparing || packet && seen.current !== packet) send({ type: 'composer.left' });
    }
    if (next === 'management') { send({ type: 'management.open', screen: 'open' }); return; }
    if (next === 'help') { send({ type: 'help' }); return; }
    setReviewOpen(false);
    setDestination(next);
  }
  useLayoutEffect(() => { if (state.navigation) go(ARRIVALS[state.navigation.destination]); }, [state.navigation?.sequence]);
  useLayoutEffect(() => {
    const focus = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 'k') return;
      event.preventDefault();
      if (destination !== 'search' || reviewOpen) go('search');
      requestAnimationFrame(() => { query.current?.focus(); query.current?.select(); });
    };
    window.addEventListener('keydown', focus);
    return () => window.removeEventListener('keydown', focus);
  }, [destination, reviewOpen, c.preparing, packet]);
  useLayoutEffect(() => {
    selectNode(undefined);
    if (state.tree?.binding) send({ type: 'tree.overview' });
  }, [state.tree?.binding]);
  const indexName = (id: string) => state.roots.find(root => root.id === id)?.name
    ?? state.projects?.flatMap(row => row.indexes).find(index => index.id === id)?.name;
  const sourceName = (item: ContextItem) => 'screen_context' in item.evidence.origin ? 'From this screen' : indexName(item.evidence.origin.index_id) ?? 'Unavailable folder';
  const { menu, folders } = projectPicker(state, send, reviewProject);
  const projectName = state.projects?.find(row => row.id === state.project)?.name || 'this project';
  const client = c.clients.find(row => row.id === c.selectedClient);
  const access = { folder: client?.workingDirectory ?? '', enforced: !!client?.writeRootEnforced, readOnly: c.helpChat };
  const treeNodes = state.tree?.nodes ?? [];
  const single = treeNodes.length === 1 && treeNodes[0].children && !treeNodes[0].partial && !treeNodes[0].more && !treeNodes[0].problem;
  const tree = projectTree(single ? treeNodes[0].children! : treeNodes, access, {
    expand: (id, more) => send({ type: 'tree.expand', id, more }), readStatus: id => send({ type: 'tree.status', id }),
    search: id => { selectNode({ id, label: nodeLabel(treeNodes, id) ?? 'the chosen folder' }); go('search'); requestAnimationFrame(() => query.current?.focus()); },
    open: id => send({ type: 'open', id }), context: id => send({ type: 'context', id }),
    manage: (id, screen) => send({ type: 'tree.manage', id, screen }),
  }, { directFiles: true });
  const files = <>
    <button type="button" data-help-action="browse-files" aria-expanded={filesOpen} onClick={() => openFiles(!filesOpen)}>{filesOpen ? 'Hide files' : 'Browse files'}</button>
    {filesOpen ? Tree(tree) : null}
    {filesOpen ? <button type="button" class="wk-find-folders" data-help-action="find-unindexed-folders" onClick={() => { go('search'); send({ type: 'folders.find' }); }}>Find unindexed folders…</button> : null}
    {filesOpen && state.tree?.problem ? <p role="status" data-tree-watch-problem>{state.tree.problem}</p> : null}
  </>;
  const closeFolders = <button type="button" class="wk-link" onClick={() => send({ type: 'folders.close' })}>Close</button>;
  const unindexed = state.unindexed;
  const unindexedBanner = !unindexed ? null : unindexed.loading ? page.Notice('Looking for unindexed folders…', closeFolders)
    : unindexed.error ? <div class="alert" role="alert"><p><strong>Could not check unindexed folders.</strong> {unindexed.error}</p>
      <div class="row-actions"><button type="button" onClick={() => send({ type: 'folders.find' })}>Try again</button>{closeFolders}</div></div>
    : !state.missing.length ? page.Notice('Every folder in this window is indexed.', closeFolders)
    : state.missing.length === 1 ? page.Notice(<>1 folder is not indexed · <code>{state.missing[0].root}</code></>, <span class="row-actions">
      <button type="button" data-help-action="index-folder" onClick={() => send({ type: 'index', root: state.missing[0].root })}>Index this folder</button>{closeFolders}</span>)
    : <section class="coverage" role="status" aria-label="Unindexed folders"><div>
      <p>{state.missing.length} folders in this window are not indexed</p>
      <ul class="wk-unindexed-list">{state.missing.map(folder => <li key={folder.root}><code>{folder.root}</code>
        <button type="button" data-help-action="index-folder" onClick={() => send({ type: 'index', root: folder.root })}>Index this folder</button></li>)}</ul>
    </div>{closeFolders}</section>;
  const preview = c.preview, request = preview?.request;
  const showReview = reviewOpen && !!request && !preview?.blocked && !turnInFlight(c);
  const review = showReview && request ? (() => {
    const receipt = (preview!.receipt ?? {}) as { included_item_ids?: string[]; omissions?: { item_id: string; reason: string; secret_rule?: string | null }[];
      packet_id?: string; packet_sha256?: string; draft_revision?: number };
    const { excerpts, omissions, attached } = reviewRows({
      attachment: request.attachment_utf8, included: receipt.included_item_ids ?? [], omissions: receipt.omissions ?? [],
      warnings: preview!.evidenceWarnings as Parameters<typeof reviewRows>[0]['warnings'], items, live: items, source: sourceName,
      restore: item => send({ type: 'composer.item', id: item.key, action: 'restore' }),
    });
    return page.Review({
      stale: !!c.previewStale, message: request.prompt,
      history: request.history.map(row => ({ role: row.role === 'user' ? 'You' : 'Assistant', text: row.text })),
      scoringLines: contextScoringLines(preview!.screenContextScoring, id => c.items.find(item => item.nativeId === id)?.label),
      bytes: textBytes(request.attachment_utf8), budget: request.attachment_budget_bytes, excerpts,
      prepared: attached ? undefined : request.attachment_utf8 || undefined, omissions,
      details: <details><summary>Details</summary>
        <dl class="reviewed">
          <dt>Packet ID</dt><dd><code>{request.packet_id}</code></dd>
          <dt>Digest</dt><dd><code>{request.packet_sha256}</code></dd>
          {receipt.draft_revision !== undefined ? <><dt>Draft revision</dt><dd><code>{String(receipt.draft_revision)}</code></dd></> : null}
          {attached?.map((row, at) => row.revision ? <><dt key={'t' + at}>{row.title}</dt><dd key={'r' + at}>{indexedVersion(row.revision)}</dd></> : null)}
        </dl>
        {request.skill ? <><h3>Outgoing instructions</h3><pre>{request.skill.text}</pre></> : null}
        {ui.TechnicalDetails({ value: preview!.receipt, filename: 'airk-outgoing-preview.json', allowDownload: false })}
      </details>,
      editSelection: () => go('context'),
      back: () => { setReviewOpen(false); setDestination('search'); requestAnimationFrame(() => query.current?.focus()); },
    });
  })() : null;
  const searchOff = state.step;
  const contextPage = <section class="wk-card wk-task" aria-label="Context for the next message">
    <h2>Context for the next message</h2>
    <p>{itemCount(included.length)} you added · {included.reduce((sum, item) => sum + textBytes(item.evidence.original_text), 0).toLocaleString('en-US')} source bytes</p>
    <label>Evidence attachment limit (KB) <input type="number" min={4} max={32} step="any" value={c.attachmentBudgetBytes / 1024}
      onChange={event => send({ type: 'composer.budget', bytes: Math.round(Number(event.currentTarget.value) * 1024) })} /></label>
    <p class="muted">The review of the outgoing message shows the attachment size and any omitted excerpts.</p>
    {c.itemsCheck === 'checking' ? <p role="status">Checking that this window can still read these items…</p>
      : c.itemsCheck ? <p role="alert">AIRK could not confirm that this window can still read these items. Preview checks them again.</p> : null}
    {c.items.map(item => <EditExcerpt key={item.id} item={item} send={send} folder={
      'screen_context' in item.origin ? '' : indexName(item.origin.index_id) ?? 'Unavailable folder'} />)}
    {!included.length ? <div class="empty"><p>No evidence is selected.</p>
      <button type="button" onClick={() => { go('search'); requestAnimationFrame(() => query.current?.focus()); }}>Search the project</button></div> : null}
  </section>;
  const compare = <CompareSources items={items} sourceName={sourceName} search={() => go('search')} compare={() => go('activity')}
    update={item => send({ type: 'composer.item', id: item.key, action: 'pin' })} />;
  const contextTab = <><h3>Context for the next message</h3>
    <p>{itemCount(included.length)} you added · <button type="button" class="wk-link" onClick={() => go('context')}>Edit</button></p>
    {ContextItems(items, () => go('context'), sourceName)}</>;
  const recordsPage = !showReview && (destination === 'records' || destination === 'activity');
  const work = <>{review ?? (destination === 'search'
    ? searchOff ? <StepPage step={searchOff} send={send} />
      : <>{unindexedBanner}<EditorSearch state={state} send={send} inputRef={query} projectName={projectName}
        node={node} clearNode={() => selectNode(undefined)} /></>
    : destination === 'evidence' ? <section class="wk-card wk-task"><EvidenceDesk key={state.tree?.binding} state={state} send={send} /></section>
    : destination === 'context' ? <>{contextPage}{compare}</>
    : recordsPage && (searchOff ? <StepPage step={searchOff} send={send} showSearch={false} /> : !reviewProject
      ? <section class="wk-card empty"><p role="status">Choose a project to read its records and activity.</p></section> : null))}
    {reviewProject && <EditorRecords key={reviewProject.id} project={reviewProject} offline={!!searchOff}
      transferNotice={state.recordTransferNotice} importRecovery={state.recordImportRecovery}
      destination={recordsPage ? destination : ''} items={items} send={send} navigation={state.navigation}
      search={() => { go('search'); requestAnimationFrame(() => query.current?.focus()); }} records={() => go('records')} />}
  </>;
  const pending = turnInFlight(c) && !!c.pendingPermissions?.length;
  const collapsed = !!state.collapsed && !(recordsPage && pending);
  const notices = [
    ...(state.notices ?? []).map(text => <div key={'n' + text}>{page.Notice(<span role="alert">{text}</span>,
      <button type="button" class="wk-link" onClick={() => send({ type: 'notice.close', text })}>Close</button>)}</div>),
    state.problem ? <div key="problem">{page.Notice(<span role="alert">{state.problem}</span>,
      <button type="button" class="wk-link" onClick={() => send({ type: 'notice.close', text: state.problem })}>Close</button>)}</div> : null,
  ].filter(Boolean);
  return page.Page({
    project: menu, folders, hostTitleBar: true,
    current: showReview ? 'context' : destination,
    title: showReview ? 'Review outgoing message' : PAGE_TITLES[destination],
    headingRef: node => { heading.current = node; },
    counts: { context: included.length }, link: id => '#' + id, navigate: go, files,
    notice: notices.length ? <>{notices}</> : null,
    work, beside: true,
    collapsed: collapsed ? <span class="chat-closed"><button type="button" onClick={() => send({ type: 'collapse', collapsed: false })}>
      {pending || c.prompt.trim() ? <span class="dot" /> : null}{pending ? 'Chat · permission requested' : c.prompt.trim() ? 'Chat · draft' : 'Chat'}</button></span> : null,
    conversation: <div hidden={collapsed}><EditorConversation state={state} send={send} items={items} catalog={catalog()}
      tab={tab} selectTab={setTab} reviewOpen={showReview} context={contextTab} secondaryPreview={recordsPage}
      collapse={() => send({ type: 'collapse', collapsed: true })} editContext={() => go('context')} /></div>,
  }) as JSX.Element;
}

const INITIAL_WORKBENCH_READ_TIMEOUT_MS = 15000;

function InitialWorkbench({ send }: { send: Send }) {
  const [waiting, setWaiting] = useState(true);
  useLayoutEffect(() => {
    if (!waiting) return;
    const timer = window.setTimeout(() => setWaiting(false), INITIAL_WORKBENCH_READ_TIMEOUT_MS);
    return () => window.clearTimeout(timer);
  }, [waiting]);
  return page.Page({
    project: <select aria-label="Project" disabled><option>Loading…</option></select>, folders: 'Loading projects…', hostTitleBar: true,
    current: 'search', title: 'Search', link: id => '#' + id, beside: false,
    navigate: id => {
      if (id === 'help') send({ type: 'help' });
      else if (id === 'management') send({ type: 'management.open', screen: 'open' });
    },
    work: waiting ? <StepPage step={{ id: 'connecting' }} send={send} /> : <section class="wk-card empty" role="alert">
      <h2>AIRK Workbench did not respond</h2>
      <p>Try again, or open Help for setup and readiness guidance.</p>
      <div class="row-actions"><button type="button" class="wk-primary" onClick={() => { setWaiting(true); send({ type: 'ready' }); }}>Try again</button></div>
    </section>,
  }) as JSX.Element;
}

export function presentLoading(send: Send) {
  render(<InitialWorkbench send={send} />, lookup('editorShell'));
}

export function present(state: SearchState, send: Send) {
  render(<Editor state={state} send={send} />, lookup('editorShell'));
}
