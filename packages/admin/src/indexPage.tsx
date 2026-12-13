// SPDX-License-Identifier: Apache-2.0
// One index: its state, projects, sources, settings and retirement.
import { indexDetailValue, itemOf, type Item } from './catalogRequests';
import { type JSX } from 'preact';
import { useContext, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { isUnknownOutcome, reviewedCall, reviewOf } from './api';
import { currentSession } from './session';
import { body, isCatalogId, isDigest, isIncarnation, newProjectId, OPS, type ScopeAtom, type SourceMutationSelection } from './operations';
import { joinPath, readableFolderPath } from './folderPicker';
import { ProgressPanel } from './progress';
import { JOB_STATE } from './activity';
import { CatalogProjectSettings } from './CatalogProjectSettings';
import { PageVisible } from './pageVisibility';
import { Field, Outcome, Panel, Text, useCall, type CallState } from './render';
import { ui, Rec, rec, str, num, arr, okResult, unknownIn, text, historicalReply, indexName, describe, ItemView, sourceChangeReview, ReviewHint, ReceiptHint, useNavigationCustody, publishCustody, useGeneratedReceipt, ReviewedChange, fromPreview, fromDraft, previewOf } from './catalogChange';
import { IndexStatuses, IndexStatusFacts, CatalogList } from './catalogList';

// ---------------------------------------------------------------------------
// Make readable (U103): an index outside every index set gets a set named after
// it and a whole-source membership, through the same catalog.preview →
// catalog.apply review the Index sets panel uses. One click runs both reviewed
// changes; neither needs a typed confirmation in that panel either.

/** Index-set pages read while looking for a set with the index's name. */
const MAX_SET_PAGES = 16;

/** The refusal code of a failed call, for the step's message. */
function MakeReadable(props: { index: Rec; memberCount: number | null; sourcePaths?: readonly string[]; onChanged: () => void }): JSX.Element {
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
  const tokens = custody.tokens;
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
      const sourceResult = await runSources(OPS.catalogPage, body.catalogPage('sources', { indexId }, null, null));
      if (!live()) return;
      const sourcePage = sourceResult.kind === 'ok' ? rec(rec(sourceResult.envelope.result)?.page) : null;
      let revision = num(sourcePage?.revision);
      if (sourcePage === null || revision === null) return stop("The index's sources could not be read.");
      if (sourcePage.continuation !== null && sourcePage.continuation !== undefined) {
        return stop('The index has more source roots than one catalog page; add it to an index set with airk.');
      }
      const enabledSources = arr(sourcePage.items)
        .map(itemOf)
        .filter((item): item is Item => item !== null && item.kind === 'source')
        .filter((item) => item.value.enabled === true && str(item.value.index_id) === indexId);
      const scope: ScopeAtom[] = enabledSources.map(item => ({ source_root_id: text(item.value.id), kind: 'subtree', path: '' }));
      if (scope.length === 0) return stop('The index has no enabled source root, so a membership would grant nothing.');
      note(`${scope.length} enabled source folder${scope.length === 1 ? '' : 's'} found.`, enabledSources.map(item => describe(item).name));

      // 2. Only an empty index set named after the index is reused: one an
      //    interrupted Make readable left behind. A set that already holds
      //    indexes (another index's own set may share the name) is never merged.
      let after: unknown = null;
      let pages = 0;
      const named: Rec[] = [];
      do {
        const setResult = await runSets(OPS.catalogPage, body.catalogPage('projects', {}, after, revision));
        if (!live()) return;
        const page = setResult.kind === 'ok' ? rec(rec(setResult.envelope.result)?.page) : null;
        if (page === null) return stop('The index sets could not be read.');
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
        if (page === null) return stop('The index sets could not be read.');
        if (arr(page.items).length === 0 && (page.continuation === null || page.continuation === undefined)) {
          found = candidate;
          break;
        }
      }

      // 3. Otherwise a new set with the index's name.
      let projectId: string;
      if (found !== null) {
        projectId = text(found.id);
        note(`Using the empty index set "${name}" left by an earlier attempt.`);
      } else {
        projectId = newProjectId();
        const method = previewOf(revision, { operation: 'create_project', id: projectId, name });
        const preview = await runCreatePreview(OPS.catalogPreview, method);
        if (!live()) return;
        const token = reviewOf(preview);
        const staged = preview.kind === 'ok' ? fromPreview(rec(preview.envelope.result) ?? {}, method) : null;
        const requestDigest = preview.kind === 'ok' ? str(rec(rec(preview.envelope.result)?.preview)?.request_digest) : null;
        if (token === null || staged === null || requestDigest === null || !isDigest(requestDigest)) {
          return stop(`The review of a new index set "${name}" was refused or incomplete.`);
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
          if (isUnknownOutcome(applied)) hold({ step: 'create', token, requestDigest, indexId });
          publishCustody(cell);
        }
        if (!live()) return;
        if (applied.kind !== 'ok') {
          return stop(`Creating the index set "${name}" did not complete.`);
        }
        note(`Created the index set "${name}".`);
      }

      // 4. The set's current scope revision.
      const detailResult = await runSetRead(
        OPS.catalogDetail,
        body.catalogDetail({ kind: 'project', id: projectId }, null),
      );
      if (!live()) return;
      const detail = detailResult.kind === 'ok' ? rec(rec(detailResult.envelope.result)?.detail) : null;
      const project = itemOf(detail?.item);
      const scopeRevision = project !== null && project.kind === 'project' ? num(project.value.scope_revision) : null;
      revision = num(detail?.revision);
      if (scopeRevision === null || revision === null) return stop('The index set could not be read back.');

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
      if (token === null || staged === null || requestDigest === null || !isDigest(requestDigest)) return stop('The review of the membership was refused or incomplete.');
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
        if (isUnknownOutcome(applied)) hold({ step: 'member', token, requestDigest, indexId });
        if (applied.kind === 'ok') custody.completed = true;
        publishCustody(cell);
      }
      if (!live()) return;
      if (applied.kind !== 'ok') {
        return stop('Adding the index to the index set did not complete.');
      }
      note(`Added the enabled folders to "${name}". Workbench and agents can search them using this index set.`);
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
        ? 'The original index set creation is acknowledged. Choose Make readable to review the remaining membership.'
        : 'The original membership change is acknowledged by its receipt.' }]);
    }
    if (step === 'member' && original.indexId === indexId) {
      setFinished(true);
      props.onChanged();
    }
  };
  const shownCreate = custody.applyStep === 'create' ? custody.apply : createApply;
  const shownMember = custody.applyStep === 'member' ? custody.apply : memberApply;
  const shownReceipt = custody.receipt.phase === 'idle' ? receipt : custody.receipt;
  const outcomeUnknown = unknownIn(shownCreate) || unknownIn(shownMember);
  const calls: [string, CallState][] = [
    ['Sources', sources],
    ['Index sets', sets],
    ['New index set: review', createPreview],
    ['New index set: apply', shownCreate],
    ['Index set read back', setRead],
    ['Membership: review', memberPreview],
    ['Membership: apply', shownMember],
    ['Receipt', shownReceipt],
  ];
  const started = calls.some(([, state]) => state.phase !== 'idle');
  const failedStep = calls.find(([, state]) => state.phase === 'done' && state.result.kind !== 'ok');
  return (
    <div class="make-readable">
      {props.memberCount === null ? (
        <p class="muted">Reading the index sets that contain it…</p>
      ) : props.memberCount > 0 ? (
        <p class="muted">
          It belongs to {props.memberCount} index set{props.memberCount === 1 ? '' : 's'}, so it is readable.
        </p>
      ) : (
        <>
          <p>
            Add the enabled folders in this index to the <strong><Text value={name} /></strong> index set.
            Workbench and agents that select that set will be able to search these folders.
          </p>
          {props.sourcePaths && props.sourcePaths.length > 0 &&
            <ul aria-label="Enabled source folders currently listed">{props.sourcePaths.map(path => <li key={path}>{path}</li>)}</ul>}
          <button type="button" disabled={running || custody.active || unresolved !== null || finished || custody.completed} onClick={() => void go()}>
            Make readable
          </button>
        </>
      )}
      {steps.length > 0 || running ? (
        <ul class="summary-lines" role="status" aria-live="polite">
          {steps.map(({ message, folders }) => (
            <li key={message}>
              <Text value={message} />
              {folders && <ul aria-label="Enabled source folders">{folders.map((folder, i) =>
                <li key={i}><Text value={folder} /></li>)}</ul>}
            </li>
          ))}
          {running ? <li class="muted">Working…</li> : null}
        </ul>
      ) : null}
      {problem !== null ? (
        <p class="error" role="alert">
          <Text value={problem} />
          {failedStep ? ' ' + failedStep[0] + ' could not be completed. ' : ' '}
          {unresolved !== null ? 'Read the matching receipt before starting another Make readable operation.' : 'Running Make readable again reuses an index set it already created.'}
        </p>
      ) : null}
      {finished || custody.completed ? (
        <p>
          The index is readable through the index set <Text value={`"${name}"`} />.
        </p>
      ) : null}
      <ReviewHint state={shownCreate} confirm={null} onReviewAgain={() => void go()} />
      <ReviewHint state={shownMember} confirm={null} onReviewAgain={() => void go()} />
      {finished || custody.completed || outcomeUnknown ? (
        <div class="row">
          {tokens.create !== null ? (
            <button
              type="button"
              class="secondary"
              onClick={() => { if (tokens.create !== null) void readReceipt('create', tokens.create); }}
            >
              Read index set receipt
            </button>
          ) : null}
          {tokens.member !== null ? (
            <button
              type="button"
              class="secondary"
              onClick={() => { if (tokens.member !== null) void readReceipt('member', tokens.member); }}
            >
              Read membership receipt
            </button>
          ) : null}
        </div>
      ) : null}
      <ReceiptHint state={shownReceipt} />
      {started ? (
        <details class="complete">
          <summary>Technical details</summary>
          {calls
            .filter(([, state]) => state.phase !== 'idle')
            .map(([label, state]) => (
              <div key={label}>
                <h4>{label}</h4>
                <Outcome state={state} receiptOnly={label === 'Receipt'} />
              </div>
            ))}
        </details>
      ) : null}
    </div>
  );
}


// ---------------------------------------------------------------------------
// Index detail: rename, sources, retire, policy.

function SourceChange(props: { index: Rec; revision: number; sources: readonly Item[]; policy: Rec | null; resolvedSource?: string; onApplied: (result: Rec) => void }): JSX.Element {
  const [mode, setMode] = useState<'add_root' | 'remove_root' | 'trim_path' | 'unblock_path'>('add_root');
  const [alias, setAlias] = useState('');
  const [path, setPath] = useState('');
  const [rootId, setRootId] = useState('');
  const [kind, setKind] = useState<'exact' | 'subtree'>('subtree');
  const [ruleId, setRuleId] = useState('');
  const indexId = text(props.index.id);
  const roots = props.sources.filter(item => item.kind === 'source' && item.value.enabled === true);
  const exclusions = arr(props.policy?.denies).flatMap(value => {
    const item = rec(value);
    const id = str(item?.rule_id), relative = str(item?.path);
    const root = roots.find(row => row.value.id === item?.source_root_id);
    const folder = str(root?.value.canonical_path);
    return id && isCatalogId('deny_', id) && folder && relative !== null
      ? [{ id, label: relative ? `${folder} / ${relative}` : folder }] : [];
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
    <>
      <div class="row">
        <label class="field">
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
            {aliases.map(item => <option key={item.name} value={item.name}>{item.path} · {item.name}</option>)}
          </select>
        </label>}
        {mode === 'trim_path' ? (
          <>
            <label class="field">Source folder
              <select value={rootId} onChange={event => setRootId(event.currentTarget.value)}>
                <option value="">Choose a source folder</option>
                {roots.map(item => <option key={text(item.value.id)} value={text(item.value.id)}>
                  {str(item.value.canonical_path) ?? 'Folder path unavailable'}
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
        {mode === 'add_root' || mode === 'trim_path' ? (
          <Field
            label={mode === 'add_root' ? 'Folder path' : 'Path inside the root'}
            wide
            value={path}
            onInput={setPath}
          />
        ) : null}
        {mode === 'unblock_path' ? (
          <label class="field">Excluded path
            <select value={ruleId} onChange={event => setRuleId(event.currentTarget.value)}>
              <option value="">{exclusions.length ? 'Choose an excluded path' : 'Check source policy for exclusions'}</option>
              {exclusions.map(item => <option key={item.id} value={item.id}>{item.label}</option>)}
            </select>
          </label>
        ) : null}
      </div>
      <ReviewedChange
        reviewLabel="Review source change"
        disabled={change === null}
        draftOperation={OPS.catalogSourceDraft}
        makeDraft={() => (change === null ? null : body.sourceDraft(props.revision, indexId, change))}
        extract={(result) => fromDraft(result)}
        confirm={indexName(props.index)}
        applyLabel="Apply source change"
        target={indexName(props.index)}
        resolvedSource={props.resolvedSource}
        onApplied={props.onApplied}
      />
    </>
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

function RetireIndex(props: { index: Rec; revision: number; onApplied: () => void }): JSX.Element {
  const [evidence, runEvidence] = useCall();
  const indexId = text(props.index.id);
  const read = evidence.phase === 'done' && evidence.result.kind === 'ok';
  const name = indexName(props.index);
  return (
    <>
      <p>
        Retiring this index removes it from every index set and keeps its history.
      </p>
      <div class="row">
        <button
          type="button"
          class="secondary"
          onClick={() => void runEvidence(OPS.catalogRetirementEvidence, body.retirementEvidence(indexId))}
        >
          Check what will change
        </button>
      </div>
      <Outcome state={evidence} description={{
        title: 'Check retirement for ' + name, pending: 'Checking the retirement record…',
        success: result => {
          const record = rec(rec(result)?.evidence);
          const operation = rec(rec(rec(record?.retirement)?.request)?.operation);
          const retired = rec(record?.index)?.tombstone === true;
          const reason = rec(operation?.reason)?.reason;
          return {
            title: retired ? 'Retirement confirmed for ' + name : 'Retirement check for ' + name,
            status: retired ? 'AIRK retained the retirement record. This index is outside every index set.'
              : 'No prior retirement was reported for this index. Retiring it leaves the original files in place.',
            facts: retired && (reason === 'confirmed_missing_source' || reason === 'explicit')
              ? [{ label: 'Recorded reason', value: reason === 'explicit' ? 'Retirement requested' : 'Source folder was confirmed missing' }] : [],
          };
        },
      }} />
      <ReviewedChange
        reviewLabel="Review retirement"
        disabled={!read}
        draftOperation={OPS.catalogSourceDraft}
        makeDraft={() => body.sourceDraft(props.revision, indexId, { operation: 'retire_index' })}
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

function PolicyPanel(props: { indexId: string; name?: string; onSnapshot?(policy: Rec | null): void }): JSX.Element {
  const [status, runStatus] = useCall();
  const [resume, runResume] = useCall();
  const [receipt, runReceipt] = useCall();
  const [dismissed, setDismissed] = useState(false);
  const [showCurrentStatus, setShowCurrentStatus] = useState(true);
  const observed = okResult(status);
  const snapshot = observed?.index_id === props.indexId ? rec(observed.snapshot) : null;
  const policy = rec(snapshot?.policy);
  useEffect(() => { props.onSnapshot?.(policy); }, [policy]);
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

export type IndexStatusTarget = { id: string; namespace: string; revision: number; live: boolean };

export function IndexDetail(props: {
  id: string;
  namespace?: string | null;
  reload: number;
  onRevision: (revision: number, namespace?: string) => void;
  onChanged: () => void;
  startAtProgress?: boolean;
  onUseScope?(id: string): void;
  onActivity(job?: string): void;
  onStatusTarget(target: IndexStatusTarget, reload: number): void;
  statuses: IndexStatuses;
}): JSX.Element {
  const [detail, runDetail] = useCall();
  const [newName, setNewName] = useState('');
  const pageVisible = useContext(PageVisible);
  const [section, setSection] = useState<'overview' | 'sources' | 'access' | 'settings' | 'progress' | 'maintenance'>(props.startAtProgress ? 'progress' : 'overview');
  const [memberCount, setMemberCount] = useState<number | null>(null);
  const [sourceItems, setSourceItems] = useState<Item[]>([]);
  const [sourcePolicy, setSourcePolicy] = useState<Rec | null>(null);
  const [sourceChange, setSourceChange] = useState<string>();
  const [resolvedSource, setResolvedSource] = useState<string>();
  const requestedReload = useRef(props.reload);
  const load = (): void => {
    requestedReload.current = props.reload;
    void runDetail(OPS.catalogDetail, body.catalogDetail({ kind: 'index', id: props.id }, null));
  };
  useLayoutEffect(load, [props.id, props.reload]);
  useEffect(() => setMemberCount(null), [props.id]);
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
      props.onStatusTarget({ id: props.id, namespace, revision, live: index !== null && index.tombstone !== true }, statusReload);
    }
  }, [d, loaded, statusReload]);
  const name = index !== null ? indexName(index) : null;
  return (
    <Panel title={name ? `Selected index · ${name}` : 'Selected index'}>
      {props.onUseScope && index !== null && index.tombstone !== true && <button type="button" class="secondary"
        onClick={() => props.onUseScope?.(props.id)}>Open Workbench</button>}
      {index !== null && <div class="actions" aria-label="Index details views">
        {([['overview', 'Overview'], ['sources', 'Sources'], ['access', 'Access'], ['settings', 'Settings'],
          ['progress', 'Progress'], ['maintenance', 'Maintenance']] as const).map(([id, label]) =>
          <button type="button" class={section === id ? 'wk-primary' : 'secondary'} aria-pressed={section === id}
            disabled={index.tombstone === true && (id === 'settings' || id === 'progress' || id === 'maintenance')}
            onClick={() => setSection(id)}>{label}</button>)}
      </div>}
      <div class="row">
        <button type="button" class="secondary" onClick={load}>
          Reload details
        </button>
      </div>
      {d !== null && d.item === null ? <p class="error">This index does not exist at this revision.</p> : null}
      {item !== null && section === 'overview' ? (
        <ul class="items">
          <ItemView item={item} status={index !== null && index.tombstone !== true ? <IndexStatusFacts id={props.id} name={name ?? 'this folder'} project={text(rec(index.backing)?.binding)}
            statuses={props.statuses} onActivity={props.onActivity} /> : null} />
        </ul>
      ) : null}
      {detail.phase === 'done' && detail.result.kind === 'ok' ? ui.TechnicalDetails({
        filename: 'airk-index-details.json', value: { input: { index: props.id }, result: detail.result },
      }) : <Outcome state={detail} />}
      {index !== null && revision !== null ? (
        <>
          <section hidden={section !== 'sources'}>
            <h3>Sources</h3>
            <CatalogList
              kind="sources"
              indexId={props.id}
              reload={props.reload}
              onRevision={props.onRevision}
              onItems={setSourceItems}
              empty="No sources listed."
            />
          </section>
          <section hidden={section !== 'access'}>
            <h3>Index sets containing it</h3>
            <CatalogList
              kind="memberships"
              indexId={props.id}
              reload={props.reload}
              onRevision={props.onRevision}
              onItems={(items) => setMemberCount(items.length)}
              empty="It is not a member of any index set."
            />
          </section>
          {index.tombstone === true ? (
            <p class="muted">This index is retired; it can no longer be changed.</p>
          ) : (
            <>
              <section hidden={section !== 'overview'}>
                <h3>Make readable</h3>
                <MakeReadable index={index} memberCount={memberCount}
                  sourcePaths={sourceItems.flatMap(item => {
                    const path = str(item.value.canonical_path);
                    return item.value.enabled === true && path ? [path] : [];
                  })} onChanged={props.onChanged} />
              </section>
              <section hidden={section !== 'progress'}>
                <h3>Indexing progress</h3>
                <PageVisible.Provider value={pageVisible && section === 'progress'}>
                  <ProgressPanel binding={text(rec(index.backing)?.binding)} />
                </PageVisible.Provider>
              </section>
              <section hidden={section !== 'settings'}>
                <CatalogProjectSettings key={props.id + ':' + text(rec(index.backing)?.binding)} project={text(rec(index.backing)?.binding)} name={name ?? 'this index'} onActivity={props.onActivity} />
                <h3>Rename</h3>
                <div class="row">
                  <Field label="New name" wide value={newName} onInput={setNewName} />
                </div>
                <ReviewedChange
                  reviewLabel="Review rename"
                  disabled={newName.trim() === ''}
                  draftOperation={OPS.catalogPreview}
                  makeDraft={() =>
                    previewOf(revision, {
                      operation: 'rename_index',
                      id: props.id,
                      expected_definition_revision: num(index.definition_revision),
                      name: newName.trim(),
                    })
                  }
                  extract={fromPreview}
                  confirm={null}
                  applyLabel="Rename index"
                  onApplied={props.onChanged}
                />
              </section>
              <section hidden={section !== 'sources'}>
                <h3>Change sources</h3>
                <SourceChange index={index} revision={revision} sources={sourceItems} policy={sourcePolicy} resolvedSource={resolvedSource} onApplied={result => {
                  const id = str(rec(result.receipt)?.operation_id);
                  if (id !== null && isIncarnation(id)) setSourceChange(id);
                  props.onChanged();
                }} />
                <h4>Pending source change</h4>
                <PendingSource indexId={props.id} name={name ?? 'the selected index'} original={sourceChange} onResolved={setResolvedSource} />
                <h3>Source policy</h3>
                <PolicyPanel indexId={props.id} name={name ?? undefined} onSnapshot={setSourcePolicy} />
              </section>
              <section hidden={section !== 'maintenance'}>
                <h3>Retire</h3>
                <RetireIndex index={index} revision={revision} onApplied={props.onChanged} />
              </section>
            </>
          )}
        </>
      ) : null}
    </Panel>
  );
}
