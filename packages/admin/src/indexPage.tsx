// SPDX-License-Identifier: Apache-2.0
// One index: its state, projects, sources, settings and retirement.
import { indexDetailValue, itemOf, type Item } from './catalogRequests';
import { type JSX } from 'preact';
import { useContext, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { TERMS } from '../../ui/src/terms';
import { isUnconfirmedChange, reviewedCall, reviewOf } from './api';
import { currentSession } from './session';
import { body, isCatalogId, isDigest, isIncarnation, newProjectId, OPS, type ScopeAtom, type SourceMutationSelection } from './operations';
import { FolderPicker, joinPath, readableFolderPath } from './folderPicker';
import { ProgressPanel } from './progress';
import { JOB_STATE } from './activity';
import { IndexSettings, ReindexAction, SettingCheck, useWatchSetting } from './CatalogProjectSettings';
import { indexActivity, indexStatusView, type IndexActivity } from './indexStatus';
import { BackLink, FolderPath, LoadFailure, MoreDetails, PageHead, PageTabs } from './pageParts';
import { PageVisible } from './pageVisibility';
import type { LeftOut } from './omissions';
import { OpenWorkbench, type WorkbenchEntry } from './projectsPage';
import { Field, Outcome, Panel, Text, useCall, type CallState } from './render';
import { ui, Rec, rec, str, num, arr, okResult, text, historicalReply, indexName, describe, aliasFor, sourceChangeReview, ReviewHint, ReceiptHint, useNavigationCustody, publishCustody, useGeneratedReceipt, ReviewedChange, fromPreview, fromDraft, previewOf } from './catalogChange';
import { IndexState, indexTarget, useKeptPages, type IndexStatuses, type IndexTarget } from './catalogList';

// ---------------------------------------------------------------------------
// Make this folder searchable: an index in no project gets a project named
// after it and a whole-source membership, through the same catalog.preview →
// catalog.apply review that the Projects page uses. One click runs both reviewed
// changes; neither needs a typed confirmation there either.

/** Project pages read while looking for one with the index's name. */
const MAX_SET_PAGES = 16;

function MakeSearchable(props: { index: Rec; memberCount: number; onChanged: () => void }): JSX.Element | null {
  const session = currentSession();
  const indexId = text(props.index.id);
  const name = indexName(props.index);
  const [sources, runSources] = useCall();
  const [sets, runSets] = useCall();
  const [createPreview, runCreatePreview] = useCall();
  const [createApply, runCreateApply] = useCall();
  const [setRead, runSetRead] = useCall();
  const [memberPreview, runMemberPreview] = useCall();
  const [memberApply, runMemberApply] = useCall();
  const [receipt, runReceipt] = useCall();
  const [steps, setSteps] = useState<{ message: string; folders?: string[] }[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const [finished, setFinished] = useState(false);
  type HeldStep = { step: 'create' | 'member'; token: string; requestDigest: string; indexId: string };
  type Tokens = { create: string | null; member: string | null };
  type ReadableCustody = { waiting: HeldStep | null; active: boolean; completed: boolean; tokens: Tokens;
    applyStep: 'create' | 'member' | null; apply: CallState; receipt: CallState; receiptTicket: number };
  const cell = useNavigationCustody<ReadableCustody>(`make-readable:${indexId}`, () => ({
    waiting: null, active: false, completed: false, tokens: { create: null, member: null },
    applyStep: null, apply: { phase: 'idle' }, receipt: { phase: 'idle' }, receiptTicket: 0,
  }), value => value.active || value.waiting !== null);
  const custody = cell.value;
  const unresolved = custody.waiting;
  const setTokens = (next: Tokens | ((previous: Tokens) => Tokens)): void => {
    custody.tokens = typeof next === 'function' ? next(custody.tokens) : next;
    publishCustody(cell);
  };
  const hold = (value: HeldStep | null): void => { custody.waiting = value; publishCustody(cell); };
  // Unmount stops the remaining chain; a sent apply still updates session custody.
  const ticket = useRef(0);
  useLayoutEffect(
    () => () => {
      ticket.current++;
    },
    [indexId],
  );

  const go = async (): Promise<void> => {
    if (session === null || session !== currentSession() || custody.active || custody.waiting !== null || custody.completed) return;
    custody.active = true;
    custody.applyStep = null;
    custody.apply = { phase: 'idle' };
    custody.receipt = { phase: 'idle' };
    custody.receiptTicket++;
    publishCustody(cell);
    const mine = ++ticket.current;
    const live = (): boolean => mine === ticket.current && session === currentSession();
    setRunning(true);
    setSteps([]);
    setProblem(null);
    setFinished(false);
    setTokens({ create: null, member: null });
    const note = (message: string, folders?: string[]): void => setSteps(current => [...current, { message, folders }]);
    const stop = (why: string): void => {
      if (live()) setProblem(why);
    };
    try {
      // 1. Every enabled source root of the index, whole.
      const sourceItems: unknown[] = [];
      let revision: number | null = null;
      let nextSource: unknown = null;
      for (let read = 0; read === 0 || nextSource !== null; read++) {
        const sourceResult = await runSources(OPS.catalogPage, body.catalogPage('sources', { indexId }, nextSource, revision));
        if (!live()) return;
        const sourcePage = sourceResult.kind === 'ok' ? rec(rec(sourceResult.envelope.result)?.page) : null;
        revision = num(sourcePage?.revision);
        if (sourcePage === null || revision === null || read >= MAX_SET_PAGES) return stop("AIRK could not read this index's folders.");
        sourceItems.push(...arr(sourcePage.items));
        nextSource = sourcePage.continuation ?? null;
      }
      const enabledSources = sourceItems
        .map(itemOf)
        .filter((item): item is Item => item !== null && item.kind === 'source')
        .filter((item) => item.value.enabled === true && str(item.value.index_id) === indexId);
      const scope: ScopeAtom[] = enabledSources.map(item => ({ source_root_id: text(item.value.id), kind: 'subtree', path: '' }));
      if (scope.length === 0) return stop('This index has no folder that can be searched.');
      note(`${scope.length} folder${scope.length === 1 ? '' : 's'} found.`, enabledSources.map(item => describe(item).name));

      // 2. Only an empty project named after the index is reused: one that an
      //    interrupted attempt left behind. A project that already holds indexes
      //    (another index's own project may share the name) is never merged.
      let after: unknown = null;
      let pages = 0;
      const named: Rec[] = [];
      do {
        const setResult = await runSets(OPS.catalogPage, body.catalogPage('projects', {}, after, revision));
        if (!live()) return;
        const page = setResult.kind === 'ok' ? rec(rec(setResult.envelope.result)?.page) : null;
        if (page === null) return stop('AIRK could not read your projects.');
        for (const item of arr(page.items).map(itemOf)) {
          if (item !== null && item.kind === 'project' && str(item.value.name) === name) named.push(item.value);
        }
        after = page.continuation ?? null;
        pages++;
      } while (after !== null && pages < MAX_SET_PAGES);
      let found: Rec | null = null;
      for (const candidate of named) {
        const members = await runSets(
          OPS.catalogPage,
          body.catalogPage('memberships', { projectId: text(candidate.id) }, null, revision),
        );
        if (!live()) return;
        const page = members.kind === 'ok' ? rec(rec(members.envelope.result)?.page) : null;
        if (page === null) return stop('AIRK could not read your projects.');
        if (arr(page.items).length === 0 && (page.continuation === null || page.continuation === undefined)) {
          found = candidate;
          break;
        }
      }

      // 3. Otherwise a new project with the index's name.
      let projectId: string;
      if (found !== null) {
        projectId = text(found.id);
        note(`Using the empty project "${name}" from an earlier attempt.`);
      } else {
        projectId = newProjectId();
        const method = previewOf(revision, { operation: 'create_project', id: projectId, name });
        const preview = await runCreatePreview(OPS.catalogPreview, method);
        if (!live()) return;
        const token = reviewOf(preview);
        const staged = preview.kind === 'ok' ? fromPreview(rec(preview.envelope.result) ?? {}, method) : null;
        const requestDigest = preview.kind === 'ok' ? str(rec(rec(preview.envelope.result)?.preview)?.request_digest) : null;
        if (token === null || staged === null || requestDigest === null || !isDigest(requestDigest)) {
          return stop(`AIRK could not review a new project "${name}".`);
        }
        setTokens((current) => ({ ...current, create: token }));
        custody.applyStep = 'create';
        custody.apply = { phase: 'pending', operation: OPS.catalogApply };
        publishCustody(cell);
        const applied = await runCreateApply(
          OPS.catalogApply,
          reviewedCall(body.catalogApply(staged.request, staged.previewDigest), token, null),
        );
        if (session === currentSession()) {
          custody.apply = { phase: 'done', operation: OPS.catalogApply, result: applied, at: Date.now() };
          if (isUnconfirmedChange(applied)) hold({ step: 'create', token, requestDigest, indexId });
          publishCustody(cell);
        }
        if (!live()) return;
        if (applied.kind !== 'ok') {
          return stop(`The project "${name}" was not created.`);
        }
        note(`Created the project "${name}".`);
      }

      // 4. The project's current scope revision.
      const detailResult = await runSetRead(
        OPS.catalogDetail,
        body.catalogDetail({ kind: 'project', id: projectId }, null),
      );
      if (!live()) return;
      const detail = detailResult.kind === 'ok' ? rec(rec(detailResult.envelope.result)?.detail) : null;
      const project = itemOf(detail?.item);
      const scopeRevision = project !== null && project.kind === 'project' ? num(project.value.scope_revision) : null;
      revision = num(detail?.revision);
      if (scopeRevision === null || revision === null) return stop('AIRK could not read the project again.');

      // 5. The whole-source membership (a first membership has revision 1).
      const method = previewOf(revision, {
        operation: 'set_membership',
        membership: { project_id: projectId, index_id: indexId, revision: 1, scope },
        expected_scope_revision: scopeRevision,
        expected_membership_revision: null,
      });
      const preview = await runMemberPreview(OPS.catalogPreview, method);
      if (!live()) return;
      const token = reviewOf(preview);
      const staged = preview.kind === 'ok' ? fromPreview(rec(preview.envelope.result) ?? {}, method) : null;
      const requestDigest = preview.kind === 'ok' ? str(rec(rec(preview.envelope.result)?.preview)?.request_digest) : null;
      if (token === null || staged === null || requestDigest === null || !isDigest(requestDigest)) return stop('AIRK could not review adding this index to the project.');
      setTokens((current) => ({ ...current, member: token }));
      custody.applyStep = 'member';
      custody.apply = { phase: 'pending', operation: OPS.catalogApply };
      publishCustody(cell);
      const applied = await runMemberApply(
        OPS.catalogApply,
        reviewedCall(body.catalogApply(staged.request, staged.previewDigest), token, null),
      );
      if (session === currentSession()) {
        custody.apply = { phase: 'done', operation: OPS.catalogApply, result: applied, at: Date.now() };
        if (isUnconfirmedChange(applied)) hold({ step: 'member', token, requestDigest, indexId });
        if (applied.kind === 'ok') custody.completed = true;
        publishCustody(cell);
      }
      if (!live()) return;
      if (applied.kind !== 'ok') {
        return stop('This index was not added to the project.');
      }
      note(`Added this index to "${name}".`);
      setFinished(true);
      props.onChanged();
    } finally {
      custody.active = false;
      if (session === currentSession()) publishCustody(cell);
      if (live()) setRunning(false);
    }
  };

  const readReceipt = async (step: 'create' | 'member', token: string): Promise<void> => {
    if (session === null || session !== currentSession()) return;
    const original = custody.waiting;
    const mine = ticket.current;
    const receiptTicket = ++custody.receiptTicket;
    custody.receipt = { phase: 'pending', operation: OPS.catalogReceipt };
    publishCustody(cell);
    const result = await runReceipt(OPS.catalogReceipt, reviewedCall(body.catalogReceipt(), token));
    if (session !== currentSession() || receiptTicket !== custody.receiptTicket) return;
    custody.receipt = { phase: 'done', operation: OPS.catalogReceipt, result, at: Date.now() };
    publishCustody(cell);
    if (!original || custody.waiting !== original || original.step !== step || original.token !== token || result.kind !== 'ok') return;
    const native = rec(result.envelope.result);
    const acknowledgment = rec(native?.receipt);
    if (native?.status !== 'catalog_receipt' || acknowledgment?.schema !== 1
        || acknowledgment.request_digest !== original.requestDigest) return;
    hold(null);
    if (step === 'member') custody.completed = true;
    publishCustody(cell);
    if (mine !== ticket.current) return;
    if (original.indexId === indexId) {
      setProblem(null);
      setSteps(current => [...current, { message: step === 'create'
        ? `The project was created. Choose ${TERMS.makeSearchable} to finish.`
        : 'AIRK confirmed that this index was added to the project.' }]);
    }
    if (step === 'member' && original.indexId === indexId) {
      setFinished(true);
      props.onChanged();
    }
  };
  const shownCreate = custody.applyStep === 'create' ? custody.apply : createApply;
  const shownMember = custody.applyStep === 'member' ? custody.apply : memberApply;
  const shownReceipt = custody.receipt.phase === 'idle' ? receipt : custody.receipt;
  const calls: [string, CallState][] = [
    ['Folders', sources],
    ['Projects', sets],
    ['New project: review', createPreview],
    ['New project: create', shownCreate],
    ['Project read again', setRead],
    ['Add to project: review', memberPreview],
    ['Add to project: apply', shownMember],
    ['Original request', shownReceipt],
  ];
  const done = finished || custody.completed;
  if (props.memberCount > 0 && !done && !running && unresolved === null && problem === null) return null;
  return (
    <section class={'make-searchable airk-outcome airk-outcome-' + (done ? 'success' : 'accepted')}>
      <h3>{done ? 'Added to a project' : TERMS.notInProject}</h3>
      {done ? <p role="status">The Workbench and your agents can search this folder in the project “{name}”.</p> : <>
        <p>The Workbench and your agents can’t search this folder until it belongs to a project.</p>
        <div class="actions"><button type="button" disabled={running || custody.active || unresolved !== null} onClick={() => void go()}>{TERMS.makeSearchable}</button></div>
      </>}
      {!done && (steps.length > 0 || running) ? (
        <ul class="summary-lines" role="status" aria-live="polite">
          {steps.map(({ message, folders }) => (
            <li key={message}>
              <Text value={message} />
              {folders && <ul aria-label="Folders to search">{folders.map((folder, i) =>
                <li key={i}><Text value={folder} /></li>)}</ul>}
            </li>
          ))}
          {running ? <li class="muted">Working…</li> : null}
        </ul>
      ) : null}
      {problem !== null ? (
        <p class="error" role="alert">
          <Text value={problem} />{' '}
          {unresolved !== null ? 'The change may already have taken effect. Check the original request before you try again.'
            : 'You can try again. AIRK reuses a project it already created.'}
        </p>
      ) : null}
      <ReviewHint state={shownCreate} confirm={null} onReviewAgain={() => void go()} />
      <ReviewHint state={shownMember} confirm={null} onReviewAgain={() => void go()} />
      {unresolved !== null && <div class="actions">
        <button type="button" class="secondary" onClick={() => void readReceipt(unresolved.step, unresolved.token)}>Check original request</button>
      </div>}
      <ReceiptHint state={shownReceipt} />
      {(problem !== null || unresolved !== null) && <MoreDetails>
        {calls.filter(([, state]) => state.phase !== 'idle').map(([label, state]) => <div key={label}>
          <h4>{label}</h4>
          <Outcome state={state} receiptOnly={label === 'Original request'} />
        </div>)}
      </MoreDetails>}
    </section>
  );
}

// ---------------------------------------------------------------------------
// Index detail: rename, sources, retire, policy.

function SourceChange(props: { index: Rec; revision: number; sources: readonly Item[]; policy: Rec | null; resolvedSource?: string;
  /** The exclusion that Remove exclusion… was chosen for. */
  exclusion?: string; onChanged(): void; onApplied: (result: Rec) => void; onCancel(): void }): JSX.Element {
  const [mode, setMode] = useState<'add_root' | 'remove_root' | 'trim_path' | 'unblock_path'>(props.exclusion ? 'unblock_path' : 'add_root');
  const [picking, setPicking] = useState(false);
  const [alias, setAlias] = useState('');
  const [path, setPath] = useState('');
  const [rootId, setRootId] = useState('');
  const [kind, setKind] = useState<'exact' | 'subtree'>('subtree');
  const [ruleId, setRuleId] = useState(props.exclusion ?? '');
  const indexId = text(props.index.id);
  const roots = props.sources.filter(item => item.kind === 'source' && item.value.enabled === true);
  const exclusions = arr(props.policy?.denies).flatMap(value => {
    const item = rec(value);
    const id = str(item?.rule_id), relative = str(item?.path);
    const root = roots.find(row => row.value.id === item?.source_root_id);
    const folder = str(root?.value.canonical_path);
    return id && isCatalogId('deny_', id) && folder && relative !== null
      ? [{ id, label: readableFolderPath(relative ? joinPath(folder, relative) : folder) }] : [];
  });
  const aliases = roots.filter(item => item.value.owner !== true).flatMap(item => {
    const path = str(item.value.canonical_path);
    return path ? arr(item.value.aliases).flatMap(alias => typeof alias === 'string' ? [{ name: alias, path }] : []) : [];
  });
  let change: SourceMutationSelection | null = null;
  if (mode === 'add_root' && alias !== '' && path !== '') change = { operation: 'add_root', alias, path };
  if (mode === 'remove_root' && aliases.some(item => item.name === alias)) change = { operation: 'remove_root', alias };
  if (mode === 'trim_path' && isCatalogId('src_', rootId) && roots.some(item => item.value.id === rootId) && path !== '')
    change = { operation: 'trim_path', source_root_id: rootId, kind, path };
  if (mode === 'unblock_path' && exclusions.some(item => item.id === ruleId)) change = { operation: 'unblock_path', rule_id: ruleId };
  return (
    <div class="form">
      <div class="row">
        <label class="field half">
          Change
          <select
            value={mode}
            onChange={(event) => {
              const value = event.currentTarget.value;
              if (value === 'add_root' || value === 'remove_root' || value === 'trim_path' || value === 'unblock_path')
                setMode(value);
            }}
          >
            <option value="add_root">Add a source folder</option>
            <option value="remove_root">Remove a source folder</option>
            <option value="trim_path">Exclude a path</option>
            <option value="unblock_path">Remove an exclusion</option>
          </select>
        </label>
        {mode === 'add_root' && <Field label="Folder name in this index" value={alias} onInput={setAlias} />}
        {mode === 'remove_root' && <label class="field">Source folder
          <select value={alias} onChange={event => setAlias(event.currentTarget.value)}>
            <option value="">Choose an additional folder</option>
            {aliases.map(item => <option key={item.name} value={item.name}>{readableFolderPath(item.path)} · {item.name}</option>)}
          </select>
        </label>}
        {mode === 'trim_path' ? (
          <>
            <label class="field">Source folder
              <select value={rootId} onChange={event => setRootId(event.currentTarget.value)}>
                <option value="">Choose a source folder</option>
                {roots.map(item => <option key={text(item.value.id)} value={text(item.value.id)}>
                  {readableFolderPath(str(item.value.canonical_path) ?? 'Folder unavailable')}
                </option>)}
              </select>
            </label>
            <label class="field narrow">
              Scope
              <select
                value={kind}
                onChange={(event) => setKind(event.currentTarget.value === 'exact' ? 'exact' : 'subtree')}
              >
                <option value="subtree">Folder and its contents</option>
                <option value="exact">Only this path</option>
              </select>
            </label>
          </>
        ) : null}
        {mode === 'trim_path' && <Field label="Path inside this folder" wide value={path} onInput={setPath} />}
        {mode === 'unblock_path' ? (
          <label class="field">Excluded path
            <select value={ruleId} onChange={event => setRuleId(event.currentTarget.value)}>
              <option value="">{exclusions.length ? 'Choose an excluded path' : 'Nothing is excluded'}</option>
              {exclusions.map(item => <option key={item.id} value={item.id}>{item.label}</option>)}
            </select>
          </label>
        ) : null}
      </div>
      {mode === 'add_root' && <div class="row">
        <Field label="Folder path" wide value={path} onInput={setPath} />
        <button type="button" class="secondary" onClick={() => setPicking(true)}>Browse…</button>
      </div>}
      {picking && <FolderPicker title="Choose a source folder" initial={path} onClose={() => setPicking(false)} onPick={folder => {
        setPath(folder);
        if (!alias) setAlias(aliasFor(folder, aliases.map(item => ({ alias: item.name, path: item.path }))));
        setPicking(false);
      }} />}
      <ReviewedChange
        reviewLabel="Review source change"
        disabled={change === null}
        why={mode === 'add_root' ? 'Enter a name and a folder first.' : 'Choose what to change first.'}
        draftOperation={OPS.catalogSourceDraft}
        about={[{ kind: 'index', value: props.index }]} revision={props.revision} onChanged={props.onChanged}
        makeDraft={(at = props.revision) => (change === null ? null : body.sourceDraft(at ?? props.revision, indexId, change))}
        extract={(result) => fromDraft(result)}
        confirm={indexName(props.index)}
        applyLabel="Apply source change"
        target={indexName(props.index)}
        resolvedSource={props.resolvedSource}
        onApplied={props.onApplied}
        onCancel={props.onCancel}
      />
    </div>
  );
}

function sourceChangeObservation(value: unknown, name: string) {
  const observation = rec(value);
  if (!observation) return { title: 'Pending source change for ' + name, status: 'No pending source change was reported.' };
  const operation = rec(rec(rec(observation.begin)?.request)?.operation);
  const review = operation ? sourceChangeReview(operation) : undefined;
  const state = str(rec(observation.job)?.state);
  const phase = state ? JOB_STATE[state]?.text : undefined;
  const title = (review?.title ?? 'Source change') + ' in ' + name;
  const status = rec(observation.completion) ? 'AIRK confirmed the folder update.'
    : state === 'succeeded' ? 'The configuration job finished. The folder update has yet to be confirmed.'
    : phase ? 'Configuration job: ' + phase + '.' : 'AIRK found a source change. Its configuration status was not reported.';
  return { title, status, facts: review?.folder ? [{ label: 'Source folder', value: review.folder }] : [] };
}

function PendingSource(props: { indexId: string; name: string; original?: string; onResolved(id: string): void }): JSX.Element {
  const [pending, runPending] = useCall();
  const [observation, runObservation] = useCall();
  const [resolve, runResolve] = useCall();
  const valueOf = (state: CallState) => rec(okResult(state)?.observation ??
    (state.phase === 'done' && state.result.kind === 'failed' ? rec(state.result.envelope.error.native)?.observation : null));
  const operationOf = (value: Rec | null) => str(rec(rec(value?.begin)?.metadata)?.operation_id);
  const calls = [resolve, observation, pending];
  const finished = calls.flatMap(call => call.phase === 'done' ? [call] : []).sort((a, b) => b.at - a.at);
  const inFlight = calls.find(call => call.phase === 'pending');
  const current = inFlight ?? finished.at(0) ?? pending;
  const latest = valueOf(current);
  const begin = operationOf(latest) ?? operationOf(valueOf(pending)) ?? props.original ?? operationOf(valueOf(resolve)) ?? '';
  const valid = isIncarnation(begin);
  const completed = finished.some(call => {
    const value = valueOf(call);
    return operationOf(value) === begin && rec(value?.completion) !== null;
  });
  useLayoutEffect(() => {
    if (valid && completed) props.onResolved(begin);
  }, [begin, valid, completed]);
  const checkOriginal = () => void runObservation(OPS.catalogSourceObservation, body.sourceObservation(begin));
  const history = finished.filter(call => call !== current).map(historicalReply);
  const operation = current.phase === 'idle' ? undefined : current.operation;
  const title = operation === OPS.catalogSourceResolve ? 'Resolve the source change for ' + props.name :
    operation === OPS.catalogSourceObservation ? 'Check the original source change for ' + props.name
      : 'Check pending source changes for ' + props.name;
  return (
    <>
      <div class="row">
        <button type="button" class="secondary" disabled={inFlight !== undefined}
          onClick={() => void runPending(OPS.catalogPendingSource, body.pendingSource(props.indexId))}>
          Check for a pending source change
        </button>
        <button type="button" class="secondary" disabled={!valid || inFlight !== undefined} onClick={checkOriginal}>
          Check original source change
        </button>
        {!completed && <button type="button" disabled={!valid || inFlight !== undefined}
          onClick={() => void runResolve(OPS.catalogSourceResolve, body.sourceResolve(begin))}>Resolve</button>}
      </div>
      {current === resolve && resolve.phase === 'done' && resolve.result.kind === 'failed' && latest !== null && <p>
        Last observed for {props.name}. {sourceChangeObservation(latest, props.name).status}
      </p>}
      <Outcome state={current} description={{
        title, pending: title + '…',
        success: result => sourceChangeObservation(rec(result)?.observation, props.name),
      }} checkOriginalRequest={valid ? { label: 'Check original source change', run: checkOriginal } : undefined} />
      {history.length > 0 && ui.TechnicalDetails({ filename: 'airk-source-observation-history.json',
        description: 'Earlier observations for this source change.', value: history })}
    </>
  );
}

function RetireIndex(props: { index: Rec; revision: number; onChanged(): void; onApplied: () => void }): JSX.Element {
  const [evidence, runEvidence] = useCall();
  const indexId = text(props.index.id);
  const read = evidence.phase === 'done' && evidence.result.kind === 'ok';
  const retired = rec(rec(okResult(evidence)?.evidence)?.index)?.tombstone === true;
  const name = indexName(props.index);
  return (
    <>
      <h3>Retire this index</h3>
      <p>Retiring this index removes it from every project and keeps its history. Your original files stay in place.</p>
      <div class="actions">
        <button type="button" class="secondary" onClick={() => void runEvidence(OPS.catalogRetirementEvidence, body.retirementEvidence(indexId))}>
          Check what will change
        </button>
      </div>
      {read && !retired ? <p role="status">No earlier retirement was reported for this index.</p> : <Outcome state={evidence} description={{
        title: 'Check retirement for ' + name, pending: 'Checking the retirement record…',
        success: result => {
          const record = rec(rec(result)?.evidence);
          const operation = rec(rec(rec(record?.retirement)?.request)?.operation);
          const reason = rec(operation?.reason)?.reason;
          return {
            title: 'Retirement confirmed for ' + name,
            status: 'AIRK kept the retirement record. This index is in no project.',
            facts: (reason === 'confirmed_missing_source' || reason === 'explicit')
              ? [{ label: 'Recorded reason', value: reason === 'explicit' ? 'Retirement requested' : 'Source folder was confirmed missing' }] : [],
          };
        },
      }} />}
      <ReviewedChange
        reviewLabel="Review retirement"
        disabled={!read}
        why="Check what will change first."
        evidence={read ? historicalReply(evidence) : undefined}
        draftOperation={OPS.catalogSourceDraft}
        about={[{ kind: 'index', value: props.index }]} revision={props.revision} onChanged={props.onChanged}
        makeDraft={(at = props.revision) => body.sourceDraft(at ?? props.revision, indexId, { operation: 'retire_index' })}
        extract={(result) => fromDraft(result)}
        confirm={indexName(props.index)}
        applyLabel="Retire index"
        target={indexName(props.index)}
        onApplied={props.onApplied}
      />
    </>
  );
}

function policyPaths(policy: Rec, selectors: unknown[]) {
  return selectors.flatMap(value => {
    const selector = rec(value);
    const root = arr(policy.roots).map(rec).find(item => item?.id === selector?.source_root_id);
    const folder = str(root?.canonical_path);
    const relative = str(selector?.path);
    if (relative === null || (selector?.kind !== 'exact' && selector?.kind !== 'subtree')) return [];
    const path = folder ? readableFolderPath(relative ? joinPath(folder, relative) : folder) : relative || 'Source folder unavailable';
    const scope = selector.kind === 'subtree' ? 'Folder and its contents' : 'Only this path';
    return [{ path, scope }];
  });
}

function PolicyScope({ policy }: { policy: Rec }) {
  const includes = policyPaths(policy, arr(policy.positive_includes));
  const exclusions = policyPaths(policy, arr(policy.denies));
  return <section aria-label="Observed source policy">
    <h4>Included paths</h4>
    {policy.positive_includes === null ? <p>All configured source folders are eligible, subject to the exclusions below.</p>
      : includes.length > 0 ? <ul>{includes.map(({ path, scope }) => <li key={path + scope}>{path} · {scope}</li>)}</ul>
      : <p>{Array.isArray(policy.positive_includes) && policy.positive_includes.length === 0 ? 'No paths are included.' : 'Included paths were not reported.'}</p>}
    <h4>Excluded paths</h4>
    {exclusions.length > 0 ? <ul>{exclusions.map(({ path, scope }) => <li key={path + scope}>{path} · {scope}</li>)}</ul>
      : <p>{Array.isArray(policy.denies) && policy.denies.length === 0 ? 'No exclusions were reported.' : 'Excluded paths were unavailable.'}</p>}
  </section>;
}

function policyStage(job: unknown, application: unknown): string {
  const applied = rec(application);
  const state = str(rec(job)?.state);
  const phase = state && JOB_STATE[state]?.text;
  if (applied) {
    if (applied.no_index === true) return 'The policy was applied. No published index required cleanup.';
    return applied.physical_cleanup_pending === true ? 'The policy was applied. Storage cleanup is still pending.' : 'The policy was applied.';
  }
  if (state === 'succeeded') return 'The configuration job finished. Policy publication was not reported.';
  return phase ? 'Policy job: ' + phase + '.' : 'The policy application status was not reported.';
}

type PolicyRead = { policy: Rec | null; failed: boolean };

/** The saved policy, read each time the Sources tab opens on new catalog data. */
function PolicyPanel(props: { indexId: string; name?: string; open: boolean; reload: number; onRead(read: PolicyRead): void }): JSX.Element {
  const [status, runStatus] = useCall();
  const [resume, runResume] = useCall();
  const [receipt, runReceipt] = useCall();
  const [dismissed, setDismissed] = useState(false);
  const [showCurrentStatus, setShowCurrentStatus] = useState(true);
  const observed = okResult(status);
  const snapshot = observed?.index_id === props.indexId ? rec(observed.snapshot) : null;
  const policy = rec(snapshot?.policy);
  const failed = status.phase === 'done' && status.result.kind !== 'ok';
  useEffect(() => { if (status.phase === 'done') props.onRead({ policy, failed }); }, [status.phase, policy, failed]);
  const readFor = useRef(-1);
  useEffect(() => {
    if (!props.open || readFor.current === props.reload) return;
    readFor.current = props.reload;
    void runStatus(OPS.catalogPolicyStatus, body.policyStatus(props.indexId));
  }, [props.open, props.reload]);
  const operationId = str(snapshot?.operation_id) ?? '';
  const application = rec(snapshot?.application);
  const cleanupPending = application?.physical_cleanup_pending === true;
  const jobState = rec(observed?.job)?.state;
  const canResume = isIncarnation(operationId) && (snapshot?.application === null || cleanupPending) &&
    (jobState === 'failed' || jobState === 'canceled' || cleanupPending && jobState === 'succeeded');
  const latestComplete = showCurrentStatus && application?.physical_cleanup_pending === false;
  const name = props.name ?? 'the selected folder';
  const generated = useGeneratedReceipt(OPS.catalogPolicyResume, OPS.catalogPolicyResumeReceipt, props.indexId, runResume, runReceipt);
  const resumeNow = (): void => {
    if (!canResume || dismissed) return;
    setShowCurrentStatus(false);
    void generated.generate(body.policyResume(props.indexId, operationId), body.policyResumeReceipt(props.indexId, operationId));
  };
  const checkOriginal = () => void generated.receipt();
  const original = generated.held?.method;
  const retainedReceipt = generated.receiptState.phase === 'idle' ? receipt : generated.receiptState;
  const shownReceipt: CallState = generated.visibleReceipt || retainedReceipt.phase === 'pending' ? retainedReceipt : { phase: 'idle' };
  const shownResume = generated.result.phase === 'idle' ? resume : generated.result;
  const originalScope = rec(rec(original)?.catalog_policy_resume);
  const observedReceipt = okResult(shownReceipt);
  const originalReceipt = observedReceipt?.status === 'catalog_policy_resume_receipt' && observedReceipt.expired === false &&
    observedReceipt.index_id === props.indexId && observedReceipt.operation_id === originalScope?.operation_id
    ? rec(observedReceipt.receipt) : null;
  const savedJob = rec(originalReceipt?.job);
  const previous = savedJob !== null;
  const supersededResume = previous && generated.resultInput === original;
  return (
    <section aria-label="Source policy actions">
      <div class="row">
        <button
          type="button"
          class="secondary"
          onClick={() => {
            setDismissed(false);
            setShowCurrentStatus(true);
            void runStatus(OPS.catalogPolicyStatus, body.policyStatus(props.indexId));
          }}
        >
          Check source policy
        </button>
      </div>
      {policy && <PolicyScope policy={policy} />}
      {previous && !showCurrentStatus && status.phase === 'done' && status.result.kind === 'ok'
        ? ui.TechnicalDetails({ filename: 'airk-previous-source-policy-check.json', description: 'Earlier source policy check.', value: historicalReply(status) })
        : <Outcome state={status} description={{
          title: 'Check source policy for ' + name, pending: 'Checking source policy…',
          success: result => ({ title: (previous ? 'Current source policy for ' : 'Source policy for ') + name, status: snapshot
            ? policyStage(rec(result)?.job, snapshot.application) : 'No source policy change was reported.' }),
        }} />}
      {canResume && !dismissed && <p>Review resuming the saved source policy change for {name}.</p>}
      <div class="row">
        {canResume && <button
          type="button"
          disabled={dismissed || shownResume.phase === 'pending' || generated.locked}
          onClick={resumeNow}
        >
          Resume policy change
        </button>}
        <button
          type="button"
          class="secondary"
          disabled={generated.held?.review == null && !generated.held?.prepared}
          onClick={checkOriginal}
        >
          Check original request
        </button>
        {canResume && !dismissed && !generated.locked && <button type="button" class="secondary" onClick={() => setDismissed(true)}>Cancel</button>}
      </div>
      {original ? <p class="muted">Original source policy request for {name}. {generated.held?.unresolved ? 'Check this request before making another change.' : ''}</p> : null}
      {original !== undefined && ui.TechnicalDetails({ filename: 'airk-original-source-policy-request.json',
        value: { input: original, earlierResponse: supersededResume ? historicalReply(shownResume) : undefined } })}
      {!supersededResume && <Outcome state={shownResume} description={{
        title: 'Resume the source policy change for ' + name, pending: 'Requesting a policy resume…',
        submitted: () => ({ title: 'Policy resume sent for ' + name, status: 'AIRK has yet to confirm the request.' }),
        accepted: () => ({ title: 'Policy resume accepted for ' + name, status: 'Check the original request for progress.' }),
        success: result => {
          const value = rec(result);
          const job = rec(value?.job);
          return str(value?.accepted_job_id) !== null && value?.accepted_job_id === job?.id
            ? { title: 'Policy resume for ' + name, status: policyStage(job, rec(value?.snapshot)?.application) }
            : { title: 'Policy resume for ' + name, status: 'Check the original request for the recorded job status.' };
        },
      }} checkOriginalRequest={generated.held?.review != null || generated.held?.prepared
        ? { label: 'Check original request', run: checkOriginal } : undefined} />}
      <Outcome state={shownReceipt} receiptOnly description={{
        title: 'Check the original policy request for ' + name, pending: 'Checking the policy request…',
        success: result => {
          const value = rec(result);
          const report = rec(originalReceipt?.result);
          const application = typeof report?.no_index === 'boolean' && typeof report?.physical_cleanup_pending === 'boolean' ? report : null;
          return { title: 'Original policy request for ' + name, status: savedJob
            ? savedJob.state === 'failed' ? 'The resumed policy job failed.' + (latestComplete ? '' : ' Check the current source policy before trying again.')
              : policyStage(savedJob, application)
            : value?.expired === true ? 'The original record has expired. Check the current source policy before trying again.'
              : 'No saved result was found for the original request.' };

        },
      }} />
      <ReceiptHint state={shownReceipt} />
    </section>
  );
}

// ---------------------------------------------------------------------------
// The page of one index.

const PHASE: Readonly<Record<string, string>> = {
  waiting: 'Waiting to run', starting: 'Starting', discovering: 'Finding files', extracting: 'Reading files', preparing: 'Preparing changes', publishing: 'Publishing',
  verifying: 'Verifying', recovering: 'Recovering', retiring: 'Retiring', finished: 'Finished',
};
const files = (count: number) => count.toLocaleString('en-US');

/** What AIRK is doing with one index now, with the way to its job. */
export function IndexingLine({ activity, onActivity }: { activity: IndexActivity | null; onActivity?(job?: string): void }): JSX.Element {
  if (activity === null) return <div class="page-facts"><span role="status">Reading indexing status…</span></div>;
  const { work } = activity;
  const job = work?.job ?? undefined;
  const link = (label: string) => onActivity && <button type="button" class="link" onClick={() => onActivity(job)}>{label}</button>;
  if (work) {
    const counted = work.done !== null && work.total ? { done: work.done, total: work.total } : null;
    const name = PHASE[work.phase ?? ''] ?? 'Indexing';
    return <div class="page-facts">
      <span role="status">{name}{counted && ` · ${files(counted.done)} of ${files(counted.total)} files`}</span>
      {counted && <progress aria-label={name} max={counted.total} value={counted.done} />}
      {link(job ? 'View job' : 'View jobs')}
    </div>;
  }
  const line = activity.paused ? 'Paused. Resume indexing under Settings.'
    : activity.changes === 'idle' ? 'Idle. No indexing work is waiting.'
    : activity.changes === 'failed' ? 'The latest source update failed.'
    : activity.changes === 'interrupted' ? 'The latest source update did not finish.'
    : activity.changes === 'running' || activity.changes === 'pending' ? 'Source changes are waiting to be indexed.'
    : 'No indexing work was reported.';
  return <div class="page-facts"><span role="status">{line}</span>{link('View jobs')}</div>;
}

const scopeWords = (selector: Rec | null) => selector?.kind === 'subtree' ? 'folder and its contents' : 'only this path';

/** Folders and exclusions in one list. */
function SourceTable({ sources, read, removeExclusion }: {
  sources: readonly Item[]; read: PolicyRead | null; removeExclusion(id: string): void;
}): JSX.Element {
  const policy = read?.policy ?? null;
  const included = policy && Array.isArray(policy.positive_includes) ? policyPaths(policy, policy.positive_includes) : null;
  const rows: { key: string; path: string; state: string; exclusion?: string }[] = sources.map(item => ({
    key: text(item.value.id), path: readableFolderPath(str(item.value.canonical_path) ?? 'Folder unavailable'),
    state: item.value.enabled !== true ? 'Not included' : included ? 'Only the paths below' : 'Included',
  }));
  for (const { path, scope } of included ?? []) rows.push({ key: 'in ' + path + scope, path, state: 'Included · ' + scope.toLowerCase() });
  for (const value of arr(policy?.denies)) {
    const rule = rec(value), id = str(rule?.rule_id);
    const [entry] = policy ? policyPaths(policy, [value]) : [];
    if (entry) rows.push({ key: 'out ' + (id ?? entry.path), path: entry.path, state: 'Excluded · ' + scopeWords(rule),
      exclusion: id && isCatalogId('deny_', id) ? id : undefined });
  }
  return <>
    {ui.CompactTable({ label: 'Sources', rows, key: row => row.key, columns: [
      { label: 'Folder or path', cell: row => <FolderPath value={row.path} /> },
      { label: 'In this index', cell: row => row.state },
      { label: 'Action', cell: row => row.exclusion ? <button type="button" class="link" aria-label={`Remove the exclusion of ${row.path}…`}
        onClick={() => removeExclusion(row.exclusion!)}>Remove exclusion…</button> : null },
    ] })}
    {read?.failed && <p class="error" role="alert">AIRK could not read what is excluded. Check the source policy under Details.</p>}
  </>;
}

export type IndexStatusTarget = IndexTarget & { namespace: string; revision: number; live: boolean };
const TABS = [['overview', 'Overview'], ['sources', 'Sources'], ['settings', 'Settings']] as const;

/** Files and folders that the published index does not contain. */
function LeftOutPanel({ value }: { value: LeftOut }): JSX.Element {
  return <Panel title="Left out of this index">
    <div data-field="left-out">
      {value.formats && <>
        <p>{value.formats.summary}</p>
        <ul class="airk-compact-list" aria-label="File formats left out">{value.formats.rows.map(row => <li key={row}>{row}</li>)}</ul>
      </>}
      {value.folders.length > 0 && <>
        <p>AIRK could not read the ignore rules of these folders, so it left them out:</p>
        <ul class="airk-compact-list" aria-label="Folders left out">{value.folders.map(folder => <li key={folder}>{folder}</li>)}</ul>
      </>}
      {value.notes.map(note => <p key={note} class="muted">{note}</p>)}
    </div>
  </Panel>;
}

export function IndexDetail(props: {
  id: string;
  namespace?: string | null;
  reload: number;
  onRevision: (revision: number, namespace?: string) => void;
  onChanged: () => void;
  onBack(): void;
  /** Open one of the projects that can search this index. */
  onOpenProject(id: string): void;
  workbench?: WorkbenchEntry;
  /** The project opened last, used when several contain this index. */
  preferred?: string | null;
  onActivity(job?: string): void;
  onStatusTarget(target: IndexStatusTarget, reload: number): void;
  statuses: IndexStatuses;
}): JSX.Element {
  const [detail, runDetail] = useCall();
  const [newName, setNewName] = useState('');
  const pageVisible = useContext(PageVisible);
  const [tab, setTab] = useState<(typeof TABS)[number][0]>('overview');
  const [following, setFollowing] = useState(false);
  const [policy, setPolicy] = useState<PolicyRead | null>(null);
  const [editing, setEditing] = useState<{ exclusion?: string } | null>(null);
  const [sourceChange, setSourceChange] = useState<string>();
  const [resolvedSource, setResolvedSource] = useState<string>();
  const requestedReload = useRef(props.reload);
  const load = (): void => {
    requestedReload.current = props.reload;
    void runDetail(OPS.catalogDetail, body.catalogDetail({ kind: 'index', id: props.id }, null));
  };
  // Indexing can include a new source folder, so its end reads the catalog again.
  const [finished, setFinished] = useState(0);
  const changing = useRef(false);
  const current = props.reload + finished;
  useLayoutEffect(load, [props.id, current]);
  // While a reload of the same index is pending, the last loaded details stay
  // shown, so the panels below (progress, running reviews) keep their state.
  const lastGood = useRef<{ id: string; detail: Rec } | null>(null);
  const loaded = rec(okResult(detail)?.detail);
  const d = indexDetailValue(props, detail, loaded, lastGood);
  const item = itemOf(d?.item);
  const index = item !== null && item.kind === 'index' ? item.value : null;
  const revision = num(d?.revision);
  useEffect(() => {
    if (revision !== null) props.onRevision(revision, str(d?.namespace) ?? undefined);
  }, [revision, d?.namespace]);
  const statusReload = requestedReload.current;
  useEffect(() => {
    // Retained details can stay visible during a reload. They do not authorize status reads.
    const namespace = str(d?.namespace);
    if (d !== null && d === loaded && namespace !== null && revision !== null) {
      props.onStatusTarget({ ...indexTarget(index ?? { id: props.id }), namespace, revision, live: index !== null && index.tombstone !== true }, statusReload);
    }
  }, [d, loaded, statusReload]);
  const request = { reload: props.reload, onRevision: props.onRevision };
  const sources = useKeptPages({ kind: 'sources', indexId: props.id, ...request, reload: current });
  const memberships = useKeptPages({ kind: 'memberships', indexId: props.id, ...request });
  const projects = useKeptPages({ kind: 'projects', ...request });
  const binding = text(rec(index?.backing)?.binding);
  const name = index !== null ? indexName(index) : 'this index';
  const retired = index?.tombstone === true;
  // The last status stays in place while a new one is read, so a rebuild's own
  // result does not vanish. The state beside the name says that AIRK is checking.
  const latest = props.statuses.entries.get(props.id);
  const known = useRef<typeof latest>();
  if (latest?.phase === 'done') known.current = latest;
  const entry = retired ? undefined : known.current;
  const status = entry?.phase === 'done' ? indexStatusView(entry.result, entry.progress) : null;
  const activity = entry?.phase === 'done' ? indexActivity(entry.result, entry.progress) : null;
  useEffect(() => {
    if (entry?.phase !== 'done') return;
    const now = entry.result.kind !== 'ok' || status?.readiness === 'indexing' || activity?.work != null;
    if (changing.current && !now) setFinished(value => value + 1);
    changing.current = now;
  }, [entry]);
  const watching = useWatchSetting(binding, props.reload, pageVisible && index !== null && !retired);
  const indexing = { on: activity?.paused == null ? null : !activity.paused, checking: latest?.phase !== 'done' };
  const searchableIn = memberships.rows?.map(row => {
    const id = text(row.value.project_id);
    const project = projects.rows?.find(value => value.value.id === id);
    return { id, name: project ? describe(project).name : 'a project' };
  });
  if (d !== null && d.item === null) return <NoIndex name={null} onBack={props.onBack} />;
  const back = <BackLink to="Indexes and sources" onClick={props.onBack} />;
  if (index === null || revision === null) return <>{back}
    <PageHead title={detail.phase === 'done' ? 'Index' : 'Loading index…'} />
    {detail.phase === 'done' ? <LoadFailure what="index" state={detail} retry={load} /> : <p role="status">Loading this index…</p>}
  </>;
  const bound = props.workbench !== undefined && 'href' in props.workbench;
  const target = searchableIn?.find(row => row.id === props.preferred) ?? searchableIn?.[0];
  return <>{back}
    <PageHead title={name}>
      <button type="button" class="secondary" onClick={props.onChanged}>Refresh</button>
      {props.workbench && !retired && (target || (!bound && searchableIn?.length === 0) ? <OpenWorkbench entry={props.workbench} project={target?.id ?? ''} />
        : <>{searchableIn && <span class="why">Not in a project yet</span>}<button type="button" disabled>Open Workbench</button></>)}
    </PageHead>
    <div class="page-facts">
      <span data-field="readiness"><IndexState id={props.id} statuses={props.statuses} retired={retired} /></span>
      {status?.freshness !== undefined && <span class="muted" data-field="freshness">{status.freshness}</span>}
      {status?.files != null && <span data-field="files" data-value={String(status.files)}>{files(status.files)} {status.files === 1 ? 'file' : 'files'}</span>}
      {!retired && watching.on !== null && <span class="muted" data-field="watching">{!watching.on ? 'Not watching for file changes'
        : watching.stopped ? 'Watching stopped. AIRK checks for changes about every 5 minutes' : 'Watching for file changes'}</span>}
      <FolderPath value={readableFolderPath(str(rec(index.backing)?.root) ?? 'Folder unavailable')} />
    </div>
    {detail.phase === 'done' && detail.result.kind !== 'ok' && <LoadFailure what="index" state={detail} retry={load} />}
    {retired ? <p class="muted">This index is retired. It can no longer be searched or changed.</p>
      : <PageTabs label="Index views" tabs={TABS} current={tab} choose={id => setTab(id)} />}
    {!retired && status?.reindexRequired && <Panel title="Rebuild required">
      <p>Rebuild {name} to search it again.</p>
      <ReindexAction project={binding} name={name} onActivity={props.onActivity} />
    </Panel>}
    <section hidden={retired || tab !== 'overview'}>
      {searchableIn && <MakeSearchable index={index} memberCount={searchableIn.length} onChanged={props.onChanged} />}
      {searchableIn?.length !== 0 && <Panel title="Projects using this index">
        {searchableIn ? <p>Searchable in: {searchableIn.map((row, at) => <span key={row.id}>{at > 0 && ', '}
            <button type="button" class="link" onClick={() => props.onOpenProject(row.id)}>{row.name}</button></span>)}
          </p>
          : memberships.failed || memberships.problem !== null
            ? <p class="error" role="alert">AIRK could not read the projects that use this index. Choose Refresh to try again.</p>
            : <p role="status">Reading the projects that use this index…</p>}
      </Panel>}
      <Panel title="Indexing">
        <IndexingLine activity={activity} onActivity={props.onActivity} />
        {/* It can arrive late, so it stands where it moves no control. */}
        {status?.reason && !status.reindexRequired && status.readiness !== 'indexing' &&
          <p class="need" data-field="reason"><Text value={status.reason} /></p>}
      </Panel>
      {status?.leftOut && <LeftOutPanel value={status.leftOut} />}
      <details class="airk-technical-details" onToggle={event => setFollowing(event.currentTarget.open)}>
        <summary>Details</summary>
        {status?.retiredVectorInputs && status.retiredVectorInputs.length > 0 &&
          <p>Saved vector settings and model assets were left in place. Ignored inputs: {status.retiredVectorInputs.join(', ')}.</p>}
        <h3>Indexing progress</h3>
        <PageVisible.Provider value={pageVisible && tab === 'overview' && following}><ProgressPanel binding={binding} /></PageVisible.Provider>
        {ui.TechnicalDetails({ filename: 'airk-index.json', label: 'Raw data', value: {
          input: { index: props.id }, result: detail.phase === 'done' ? detail.result : null, status: entry?.phase === 'done' ? entry : null,
        } })}
      </details>
    </section>
    <section hidden={retired || tab !== 'sources'}>
      <Panel title="Sources">
        {sources.failed || sources.problem !== null ? <LoadFailure what="sources" state={sources.state} problem={sources.problem} retry={props.onChanged} />
          : sources.rows === null ? <p role="status">Reading sources…</p>
          : sources.rows.length === 0 ? <p>This index has no source folders.</p>
          : <SourceTable sources={sources.rows} read={policy} removeExclusion={exclusion => setEditing({ exclusion })} />}
        {!editing && <div class="actions"><button type="button" class="secondary" onClick={() => setEditing({})}>Edit sources</button></div>}
        <MoreDetails filename="airk-index-sources.json" value={{ pages: sources.exportPages }}>
          {!sourceChange && <><h3>Pending source change</h3>
            <PendingSource indexId={props.id} name={name} onResolved={setResolvedSource} /></>}
          <h3>Source policy</h3>
          {!retired && <PolicyPanel indexId={props.id} name={name} open={tab === 'sources'} reload={current} onRead={setPolicy} />}
        </MoreDetails>
      </Panel>
      {editing && <Panel title="Edit sources">
        <SourceChange key={editing.exclusion ?? ''} index={index} revision={revision} sources={sources.rows ?? []} policy={policy?.policy ?? null}
          exclusion={editing.exclusion} resolvedSource={resolvedSource} onChanged={props.onChanged} onCancel={() => setEditing(null)} onApplied={result => {
            const id = str(rec(result.receipt)?.operation_id);
            if (id !== null && isIncarnation(id)) setSourceChange(id);
            changing.current = true;
            props.onChanged();
          }} />
      </Panel>}
      {sourceChange && <Panel title="Source change">
        <PendingSource key={sourceChange} indexId={props.id} name={name} original={sourceChange} onResolved={setResolvedSource} />
      </Panel>}
    </section>
    <section hidden={retired || tab !== 'settings'}>
      <IndexSettings project={binding} name={name}
        indexing={indexing} watching={watching} changes={activity?.changes ?? null}
        onActivity={props.onActivity} onChanged={props.onChanged} />
      <Panel title="Rename">
        <div class="form">
          <div class="row"><Field label="New name" value={newName} onInput={setNewName} />
          <ReviewedChange reviewLabel="Review rename" disabled={newName.trim() === ''} why="Enter a new name first."
            draftOperation={OPS.catalogPreview} extract={fromPreview} confirm={null} applyLabel="Rename index" onApplied={props.onChanged}
            about={[{ kind: 'index', value: index }]} revision={revision} onChanged={props.onChanged}
            makeDraft={(at = revision) => previewOf(at, { operation: 'rename_index', id: props.id,
              expected_definition_revision: num(index.definition_revision), name: newName.trim() })} /></div>
        </div>
      </Panel>
      <MoreDetails name="Advanced"><RetireIndex index={index} revision={revision} onChanged={props.onChanged} onApplied={props.onChanged} /></MoreDetails>
      <MoreDetails><SettingCheck project={binding} name={name} /></MoreDetails>
    </section>
  </>;
}

/** A link or command named an index that is not in the library. */
export function NoIndex({ name, onBack }: { name: string | null; onBack(): void }): JSX.Element {
  return <><BackLink to="Indexes and sources" onClick={onBack} />
    <PageHead title="Index not found" />
    <section class="airk-outcome airk-outcome-error">
      <div role="alert"><h3>{name ? `No index is named ${name}` : 'This index is not in the library'}</h3><p>It may have been renamed or retired.</p></div>
      <div class="actions"><button type="button" onClick={onBack}>Back to Indexes and sources</button></div>
    </section></>;
}
