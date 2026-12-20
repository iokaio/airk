// SPDX-License-Identifier: Apache-2.0
// Add a folder: catalog.index_setup_draft, its review, then
// catalog.index_setup_apply and its receipt. Setup also creates the project
// that can search the new folder.
import { type JSX } from 'preact';
import { useContext, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { folderAdded, TERMS } from '../../ui/src/terms';
import { observeBrowserIndexStatus, reviewedCall, type CallResult } from './api';
import { body, isCatalogId, OPS } from './operations';
import { browse, FolderPicker, joinPath, readableFolderPath } from './folderPicker';
import { dataLocationOf, dataRootChoice, dataRootShown } from './dataRootDefault';
import { Field, Outcome, Panel, useCall, type CallState } from './render';
import { Rec, rec, str, arr, describe, okResult, reviewIn, text, unknownIn, noRecord, uncheckable, historicalReply, collectionFrom, folderName, parseAdditional, aliasFor, catalogMovedIn, recheckItems, ReviewHint, ReceiptHint } from './catalogChange';
import { useIndexStatuses, useKeptPages } from './catalogList';
import { indexActivity } from './indexStatus';
import { IndexingLine } from './indexPage';
import { likelyLeftOut } from './omissions';
import { FolderPath, MoreDetails } from './pageParts';
import { PageVisible } from './pageVisibility';
import type { WorkbenchEntry } from './projectsPage';
import { currentSession } from './session';

/** Readable reasons for definitive setup refusals. */
const SETUP_FAILURES: Record<string, string> = {
  index_name_conflict: 'An existing index already uses this name. Choose a different name.',
  catalog_revision_changed: 'A project or an index was changed after this review, so nothing was added. Run the review again.',
  index_setup_already_registered: 'This storage folder already belongs to an index. Look for it in Indexes and sources.',
  index_setup_path_missing: 'A folder does not exist. Check the folder to index and the index storage folder, or use Browse….',
  index_setup_paths_overlap: 'These source and storage locations overlap. Choose separate locations and review the new paths.',
  index_setup_storage_occupied: 'The index storage folder already holds other files. Choose an empty or new folder, or clear the field to use the default.',
  index_setup_path_redirected: 'A path goes through a link or junction. Choose the real folder instead.',
  index_setup_path_not_a_folder: 'A path names a file, not a folder.',
  index_setup_alias_unavailable: 'The folder to index already holds a folder with the name AIRK needs for an added source folder. Rename one of them.',
  model_unavailable: 'AIRK’s local model is missing, so it cannot index this folder. Install AIRK again, then review the setup again.',
  model_absent: 'AIRK’s local model is missing, so it cannot index this folder. Install AIRK again, then review the setup again.',
};
/** Refusals whose cause is a field under Advanced. */
const UNDER_ADVANCED = ['index_setup_paths_overlap', 'index_setup_storage_occupied', 'index_setup_already_registered', 'index_setup_alias_unavailable'];

const refusalCode = (state: CallState) => state.phase === 'done' && state.result.kind === 'failed' ? state.result.envelope.error.code : undefined;
const unreadable = (code?: string) => code === 'folder_not_readable' || code?.startsWith('index_setup_path_') === true;

function ReviewSummary({ request, likely }: { request: Rec | null; likely: unknown }): JSX.Element {
  const registration = rec(request?.registration);
  const folder = str(registration?.root), storage = str(registration?.data_root), name = str(request?.name) ?? 'this folder';
  const omitted = likelyLeftOut(likely);
  const others = arr(request?.sources).map(rec).flatMap(source => {
    const path = str(source?.canonical_path);
    return path && source?.owner !== true ? [path] : [];
  });
  return <>
    <dl class="summary">
      {folder && <><dt>Folder</dt><dd><FolderPath value={readableFolderPath(folder)} /></dd></>}
      {others.map((path, at) => <><dt>{at === 0 ? 'Other source folders' : ''}</dt><dd><FolderPath value={readableFolderPath(path)} /></dd></>)}
      {storage && <><dt>Index storage</dt><dd><FolderPath value={readableFolderPath(storage)} /></dd></>}
      <dt>Watch for file changes</dt><dd>{request?.setup_watch === true ? 'On' : 'Off'}</dd>
      <dt>Project</dt><dd>A new project named {name}</dd>
      {omitted !== null && <><dt>Files likely left out</dt><dd data-field="likely-omitted">{omitted}</dd></>}
    </dl>
    <p>Your original files stay in place.</p>
  </>;
}

/** The folder is in the library. Its progress and its project come from the service. */
function FolderAdded({ name, indexId, binding, value, workbench, readIndexStatus, onOpenIndex, onBack }: {
  name: string; indexId: string; binding: string; value: unknown; workbench?: WorkbenchEntry;
  readIndexStatus?(id: string): Promise<CallResult>; onOpenIndex(id: string): void; onBack(): void;
}): JSX.Element {
  const visible = useContext(PageVisible);
  const read = { reload: 0, onRevision: () => undefined };
  const memberships = useKeptPages({ kind: 'memberships', indexId, ...read });
  const projects = useKeptPages({ kind: 'projects', ...read });
  const statuses = useIndexStatuses(visible ? [{ id: indexId, binding }] : [], currentSession(), 0, readIndexStatus ?? observeBrowserIndexStatus);
  const status = statuses.entries.get(indexId);
  const project = text(memberships.rows?.[0]?.value.project_id);
  const named = projects.rows?.find(item => item.value.id === project);
  return <section class="airk-outcome airk-outcome-success">
    <div role="status"><h3>Folder added</h3><p>{folderAdded(name, named ? describe(named).name : name)}</p></div>
    <IndexingLine activity={status?.phase === 'done' ? indexActivity(status.result, status.progress) : null} />
    <div class="actions">
      {workbench && ('open' in workbench ? <button type="button" onClick={() => workbench.open(isCatalogId('prj_', project) ? project : undefined)}>{TERMS.openInWorkbench}</button>
        : named ? <a class="admin-action" href={workbench.href(project)}>{TERMS.openInWorkbench}</a>
        : <button type="button" disabled>{TERMS.openInWorkbench}</button>)}
      <button type="button" class="secondary" onClick={() => onOpenIndex(indexId)}>{TERMS.followProgress}</button>
      <button type="button" class="secondary" onClick={onBack}>Back to Indexes and sources</button>
    </div>
    <MoreDetails filename="airk-folder-added.json" value={value} />
  </section>;
}

type Ways = {
  workbench?: WorkbenchEntry;
  readIndexStatus?(id: string): Promise<CallResult>;
  /** The library changed, so its list reads again. */
  onAdded(): void;
  onOpenIndex(id: string): void;
  onBack(): void;
};

function ApplySetup(props: Ways & {
  token: string; draft: Rec; likelyOmitted: unknown; onReviewAgain(): void;
  onSend?(): void;
  /** Leave a request that is settled or can no longer be checked, so that the form is open the next time. */
  onLeave(): void;
  /** Return to the filled form, with the folder picker open when the folder was the problem. */
  onEdit(choose: boolean): void;
}): JSX.Element {
  const [apply, runApply] = useCall();
  const [receipt, runReceipt] = useCall();
  const add = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => add.current?.focus(), []);
  const request = rec(props.draft.request), name = str(request?.name) ?? 'The folder';
  const submitted = body.indexSetupApply(props.draft);
  const applied = okResult(apply), saved = rec(okResult(receipt)?.receipt);
  const result = rec(applied?.receipt) ?? saved;
  const indexId = str(applied?.index_id) ?? str(result?.index_id);
  // Only a finished stage is success. A reserved or prepared setup is still uncertain.
  const ready = result?.stage === 'ready' && indexId !== null && isCatalogId('idx_', indexId);
  // At commit, so that leaving the page at once cannot drop it.
  useLayoutEffect(() => { if (ready) props.onAdded(); }, [ready]);
  const checkOriginal = () => void runReceipt(OPS.catalogIndexSetupReceipt, reviewedCall(body.indexSetupReceipt(), props.token),
    { publicInput: { folder: rec(request?.registration)?.root } });
  if (ready) return <FolderAdded name={name} indexId={indexId!} binding={str(rec(request?.registration)?.binding) ?? ''} workbench={props.workbench} readIndexStatus={props.readIndexStatus}
    onOpenIndex={props.onOpenIndex} onBack={props.onBack} value={{ apply: historicalReply(apply), receipt: historicalReply(receipt) }} />;
  const sent = apply.phase === 'done';
  const uncertain = sent && (unknownIn(apply) || applied !== null);
  const absent = uncertain && applied === null && noRecord(receipt);
  const code = refusalCode(apply);
  const pendingStage = (stage: unknown) => stage === 'reserved' ? `AIRK reserved a place for ${name}. Setup has not finished.`
    : stage === 'prepared' ? `AIRK prepared setup for ${name}. The folder is not in the list yet.`
    : `AIRK found no record that ${name} was added.`;
  const back = { label: 'Back to Indexes and sources', run: uncertain && !absent && !uncheckable(receipt) ? props.onBack : props.onLeave };
  return <>
    {!sent && <Panel title={`Review ${name}`}>
      <ReviewSummary request={request} likely={props.likelyOmitted} />
      <div class="actions">
        <button ref={add} type="button" disabled={apply.phase === 'pending'} onClick={() => {
          props.onSend?.();
          void runApply(OPS.catalogIndexSetupApply, reviewedCall(submitted, props.token), { publicInput: submitted });
        }}>Add folder</button>
        <button type="button" class="secondary" disabled={apply.phase === 'pending'} onClick={() => props.onEdit(false)}>Cancel</button>
      </div>
      <MoreDetails filename="airk-folder-review.json" value={props.draft} />
    </Panel>}
    <Outcome state={apply} checkOriginalRequest={{ label: 'Check original request', run: checkOriginal }} description={{
      title: 'Add a folder', pending: `Adding ${name}…`,
      submitted: () => ({ title: 'Folder request sent', status: `AIRK has not confirmed ${name} yet.` }),
      accepted: () => ({ title: 'Folder request accepted', status: `AIRK has not finished adding ${name}.` }),
      success: () => ({ title: 'Folder request accepted', status: pendingStage(result?.stage) }),
      errorTitle: diagnostic => unreadable(diagnostic.code) ? 'Folder could not be read' : undefined,
      recover: diagnostic => unreadable(diagnostic.code) ? { label: 'Choose another folder', run: () => props.onEdit(true) }
        : diagnostic.code === 'admin_review_unknown' ? undefined : { label: 'Change the setup', run: () => props.onEdit(false) },
      more: [back],
    }} />
    {code && SETUP_FAILURES[code] && !unreadable(code) && <p class="error" role="alert">{SETUP_FAILURES[code]}</p>}
    {uncertain && !unknownIn(apply) && <div class="actions">
      <button type="button" onClick={checkOriginal}>Check original request</button>
      <button type="button" class="secondary" onClick={back.run}>{back.label}</button>
    </div>}
    <ReviewHint state={apply} confirm={null} onReviewAgain={props.onReviewAgain} />
    <Outcome state={receipt} receiptOnly description={{
      title: 'Check the original request for ' + name, pending: 'Checking the original request…',
      success: value => ({ title: 'Original request for ' + name, status: pendingStage(rec(rec(value)?.receipt)?.stage) }),
    }} />
    <ReceiptHint state={receipt} />
    {absent && <div class="actions">
      <button type="button" class="secondary" onClick={() => props.onEdit(false)}>Change the setup</button>
    </div>}
  </>;
}

export function SetupIndex(props: Ways & {
  revision: number | null;
  root: string | null;
  seq: number;
  keepSetupOnReconnect?: boolean;
}): JSX.Element {
  const session = currentSession();
  const sessionCurrent = () => !props.keepSetupOnReconnect || currentSession() === session;
  const [name, setName] = useState('');
  const [primary, setPrimary] = useState('');
  const [dataRoot, setDataRoot] = useState('');
  const [collection, setCollection] = useState('');
  const [additional, setAdditional] = useState('');
  const [watch, setWatch] = useState(true);
  const [nameTouched, setNameTouched] = useState(false);
  const [dataTouched, setDataTouched] = useState(false);
  // The installation's data location (M24 starting list), the default parent.
  const [dataLocation, setDataLocation] = useState<{ session: typeof session; root: string }>();
  const dataBase = dataLocation && (!props.keepSetupOnReconnect || dataLocation.session === session) ? dataLocation.root : null;
  const [picking, setPicking] = useState<'primary' | 'data' | 'additional' | null>(null);
  const [observedDraft, runDraft] = useCall();
  const draftSession = useRef(session);
  const [sentToken, setSentToken] = useState<string>();
  const reviewExpired = props.keepSetupOnReconnect && draftSession.current !== session
    && observedDraft.phase !== 'idle' && !sentToken;
  const [preparing, setPreparing] = useState(false);
  const draft: CallState = reviewExpired ? { phase: 'idle' } : preparing ? { phase: 'pending', operation: OPS.catalogIndexSetupDraft } : observedDraft;
  const [cancelled, setCancelled] = useState(false);
  const reviewControl = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => { if (cancelled) reviewControl.current?.focus(); }, [cancelled]);
  const code = refusalCode(draft);
  const refusal = code && SETUP_FAILURES[code];
  const hidden = code !== undefined && UNDER_ADVANCED.includes(code);
  // A problem the user cannot see would look like a button that does nothing.
  const [advanced, setAdvanced] = useState(false);
  useEffect(() => { if (hidden) setAdvanced(true); }, [draft]);

  const applyRoot = (root: string, force: boolean): void => {
    setPrimary(root);
    const folder = folderName(root);
    if (force || !nameTouched) setName(folder);
    setCollection(collectionFrom(folder));
    if (force) {
      setNameTouched(false);
    }
  };
  useEffect(() => {
    if (props.root !== null && props.root !== '') applyRoot(props.root, true);
  }, [props.seq]);

  const extra = parseAdditional(additional);
  const extraValid = extra.every((entry) => entry !== null);
  const collectionValid = /^[A-Za-z0-9._-]{1,128}$/.test(collection) && collection !== '.' && collection !== '..';
  const [lookupError, setLookupError] = useState<string | null>(null);
  const [looking, setLooking] = useState(false);
  // The installation's data location, from the native starting list. A
  // failed or early lookup (before the session is ready) is retried when the
  // catalog loads, from Try again, and by Review itself.
  const lookupDataBase = async (): Promise<string | null> => {
    const starts = await browse(null, false, null);
    if (!sessionCurrent()) return null;
    if (!('listing' in starts)) {
      setLookupError(starts.error);
      return null;
    }
    const found = dataLocationOf(starts.listing);
    if (found === null) {
      setLookupError('the service listed no storage location');
      return null;
    }
    setLookupError(null);
    setDataLocation({ session, root: found });
    return found;
  };
  const storageSession = props.keepSetupOnReconnect ? session : undefined;
  useEffect(() => {
    if (dataBase === null && storageSession !== null) void lookupDataBase();
  }, [props.revision, props.seq, storageSession]);
  // Until the user types or picks one, the data root follows the collection.
  const shownDataRoot = dataRootShown({ typed: dataRoot, touched: dataTouched, dataBase, collection, collectionValid });
  const choice = dataRootChoice({
    typed: dataTouched ? dataRoot : '',
    dataBase,
    lookupError,
    collection,
    collectionValid,
  });
  const ready =
    props.revision !== null &&
    name.trim() !== '' &&
    primary.trim() !== '' &&
    collectionValid &&
    extraValid;
  const review = async (): Promise<void> => {
    if (!ready || props.revision === null || looking || draft.phase === 'pending') return;
    setCancelled(false);
    let root = 'root' in choice ? choice.root : null;
    if (root === null) {
      // The default was not known yet: look the data location up now.
      setLooking(true);
      const base = await lookupDataBase();
      setLooking(false);
      if (base === null) return;
      root = joinPath(base, collection);
    }
    if (!sessionCurrent()) return;
    draftSession.current = session;
    setSentToken(undefined);
    const run = (revision: number) => runDraft(
      OPS.catalogIndexSetupDraft,
      body.indexSetupDraft({
        expected_catalog_revision: revision,
        name: name.trim(),
        primary_root: primary.trim(),
        data_root: root,
        collection,
        additional_roots: extra.filter((entry): entry is { alias: string; path: string } => entry !== null),
        setup_watch: watch,
      }),
    );
    setPreparing(true);
    try {
      if (!catalogMovedIn(await run(props.revision)) || !sessionCurrent()) return;
      // The new folder depends on nothing that changed, so its review goes out again at the current revision.
      const check = await recheckItems([], props.revision);
      if (check.found === 'same' && sessionCurrent()) await run(check.revision);
    } finally { setPreparing(false); }
  };
  const result = okResult(draft);
  const draftValue = rec(result?.draft);
  const token = reviewIn(draft);
  const reviewing = draftValue !== null && token !== null && !cancelled;
  // The folder itself was refused, so its message and the next step replace the form.
  const blocked = !reviewing && !cancelled && unreadable(code);
  const needs = [...primary.trim() === '' ? ['choose a folder to index'] : [], ...name.trim() === '' ? ['enter a name'] : []];
  const need = needs.length ? `To continue, ${needs.join(' and ')}.`
    : !collectionValid ? 'To continue, enter a name with at least one letter or digit.'
    : props.revision === null ? 'Waiting for the list of indexes. If this does not change, go back and choose Refresh.' : '';
  return <>
    <section class="panel" hidden={reviewing || blocked}>
      <form class="form" onSubmit={event => { event.preventDefault(); void review(); }}>
        <div class="row">
          <Field label="Folder to index" wide value={primary} onInput={value => applyRoot(value, false)} />
          <button type="button" class="secondary" onClick={() => setPicking('primary')}>Browse…</button>
        </div>
        <div class="row"><Field label="Name" value={name} onInput={value => { setName(value); setNameTouched(true); }} /></div>
        <div class="row"><label class="check">
          <input type="checkbox" checked={watch} onChange={event => setWatch(event.currentTarget.checked)} />
          Watch for file changes and keep the index current
        </label></div>
        <details class="airk-technical-details" open={advanced} onToggle={event => setAdvanced(event.currentTarget.open)}>
          <summary>Advanced</summary>
          <div class="row">
            <Field label="Index storage folder" wide value={shownDataRoot} onInput={value => {
              setDataRoot(value);
              setDataTouched(true);
            }} onLeave={() => {
              // The default comes back only once the field is left empty, so that it can be cleared and retyped.
              if (dataRoot.trim() === '') setDataTouched(false);
            }} />
            <button type="button" class="secondary" onClick={() => setPicking('data')}>Browse…</button>
          </div>
          {hidden && <p class="error" role="alert">{refusal}</p>}
          <p class="muted">AIRK creates a storage folder for the index. You can use the default or choose an empty folder.</p>
          {extra.length > 0 && <ul class="airk-compact-list choices" aria-label="Other source folders">{extra.map(entry => entry && <li key={entry.alias}>
            <FolderPath value={entry.path} />
            <button type="button" class="link" aria-label={`Remove ${entry.path}`} onClick={() => setAdditional(current =>
              parseAdditional(current).filter(folder => folder?.alias !== entry.alias && folder !== null)
                .map(folder => `${folder!.alias}=${folder!.path}`).join('\n'))}>Remove</button>
          </li>)}</ul>}
          <div class="row"><button type="button" class="secondary" onClick={() => setPicking('additional')}>Add another source folder</button></div>
        </details>
        {'missing' in choice && collectionValid && <p class="error" role="alert">{choice.missing}{' '}
          <button type="button" class="link" onClick={() => void lookupDataBase()}>Try again</button></p>}
        {reviewExpired && !cancelled && <p role="status">AIRK Service changed. Review setup again before adding this folder.</p>}
        {need && <p class="need">{need}</p>}
        <div class="actions">
          <button ref={reviewControl} type="submit" disabled={!ready || looking || draft.phase === 'pending'}>Review setup</button>
          <button type="button" class="secondary" onClick={props.onBack}>Cancel</button>
        </div>
      </form>
    </section>
    {picking !== null ? (
      <FolderPicker
        title={picking === 'primary' ? 'Choose the folder to index'
          : picking === 'data' ? "Choose where this index's storage goes" : 'Choose another source folder'}
        initial={picking === 'primary' ? primary : picking === 'data' ? shownDataRoot || (dataBase ?? '') : ''}
        allowNew={picking === 'data'}
        onClose={() => setPicking(null)}
        onPick={chosen => {
          if (picking === 'primary') applyRoot(chosen, false);
          else if (picking === 'data') { setDataRoot(chosen); setDataTouched(true); }
          else setAdditional(current => {
            const alias = aliasFor(chosen, parseAdditional(current));
            return `${current.trim() === '' ? '' : `${current.trimEnd()}\n`}${alias}=${chosen}`;
          });
          setPicking(null);
        }}
      />
    ) : null}
    {refusal && !reviewing && !blocked && <>
      {!hidden && <p class="error" role="alert">{refusal}</p>}
      <MoreDetails filename="airk-folder-review.json" value={historicalReply(draft)} />
    </>}
    {!reviewing && (blocked || !refusal) && !cancelled && (draft.phase === 'pending' || draft.phase === 'done' && draft.result.kind !== 'ok') && <Outcome state={draft} description={{
      title: 'Review the folder', pending: 'Checking the folder…', success: () => ({ title: '', status: '' }),
      errorTitle: diagnostic => unreadable(diagnostic.code) ? 'Folder could not be read' : undefined,
      recover: diagnostic => unreadable(diagnostic.code) ? { label: 'Choose another folder', run: () => { setCancelled(true); setPicking('primary'); } } : undefined,
      more: blocked ? [{ label: 'Back to Indexes and sources', run: () => { setCancelled(true); props.onBack(); } }] : undefined,
    }} />}
    {result !== null && token === null && <p class="error" role="alert">AIRK could not prepare this folder. Check the folder and review again.</p>}
    {reviewing && <ApplySetup key={token} token={token} draft={draftValue} likelyOmitted={result?.likely_omitted} onReviewAgain={review}
      onSend={props.keepSetupOnReconnect ? () => setSentToken(token) : undefined}
      onEdit={choose => { setSentToken(undefined); setCancelled(true); if (choose) setPicking('primary'); }}
      workbench={props.workbench} readIndexStatus={props.readIndexStatus} onAdded={props.onAdded} onOpenIndex={props.onOpenIndex}
      onBack={props.onBack} onLeave={() => { setSentToken(undefined); setCancelled(true); props.onBack(); }} />}
  </>;
}
