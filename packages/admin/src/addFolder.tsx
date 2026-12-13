// SPDX-License-Identifier: Apache-2.0
// Add a folder: catalog.index_setup_draft, its review, then
// catalog.index_setup_apply and its receipt.
import { type JSX } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { reviewedCall } from './api';
import { body, isCatalogId, OPS } from './operations';
import { browse, FolderPicker, joinPath } from './folderPicker';
import { dataLocationOf, dataRootChoice, dataRootShown } from './dataRootDefault';
import { Field, Outcome, useCall, type CallState } from './render';
import { ui, Rec, rec, str, arr, okResult, reviewIn, unknownIn, historicalReply, collectionFrom, folderName, parseAdditional, aliasFor, ReviewHint, ReceiptHint } from './catalogChange';

// ---------------------------------------------------------------------------
// Set up an index: index_setup_draft → full draft → index_setup_apply → receipt.

const DATA_ROOT_HINT =
  "AIRK creates a storage folder for the index. You can use the default or choose an empty folder.";

/** Readable reasons for definitive setup refusals. */
const SETUP_FAILURES: Record<string, string> = {
  index_name_conflict: 'An existing index already uses this name. Choose a different name.',
  catalog_revision_changed: 'The index library changed after review. Refresh the library and review the setup again.',
  index_setup_already_registered: 'This storage is already registered. Refresh the library to find the existing index.',
  index_setup_path_missing:
    "A folder does not exist: the folder to index, or the data root's parent folder. Check the paths, or use Browse….",
  index_setup_paths_overlap:
    "The folders overlap: the folder to index, the additional folders and the data root must not contain each other or AIRK's own service folders.",
  index_setup_storage_occupied:
    'The data root already holds files that belong to something else. Choose an empty or new folder (the default does this).',
  index_setup_path_redirected:
    'A path goes through a link or junction. Choose the real folder instead.',
  index_setup_path_not_a_folder: 'A path names a file, not a folder.',
  index_setup_alias_unavailable:
    "An additional folder's alias is already taken inside the folder to index (it holds a folder named @alias). Change the alias.",
};

function setupFailure(state: CallState): string | undefined {
  if (state.phase !== 'done' || state.result.kind !== 'failed') return undefined;
  const { code } = state.result.envelope.error;
  return SETUP_FAILURES[code];
}

function DraftSummary(props: { draft: Rec }): JSX.Element {
  const request = rec(props.draft.request);
  const registration = rec(request?.registration);
  const folder = str(registration?.root);
  const storage = str(registration?.data_root);
  const sources = arr(request?.sources).flatMap(value => {
    const source = rec(value);
    const path = str(source?.canonical_path);
    return path && source?.owner !== true ? [path] : [];
  });
  return <>
    <h3>Review {str(request?.name) ?? 'the folder'}</h3>
    <dl class="summary">
      {folder && <><dt>Folder</dt><dd>{folder}</dd></>}
      {storage && <><dt>Index storage</dt><dd>{storage}</dd></>}
      {sources.length > 0 && <><dt>Additional folders</dt><dd><ul>{sources.map(path => <li key={path}>{path}</li>)}</ul></dd></>}
      <dt>Update after file changes</dt><dd>{request?.setup_watch === true ? 'On' : 'Off'}</dd>
    </dl>
    <p>AIRK will add this folder to the index library. Your original files stay in place.</p>
  </>;
}

function ApplySetup(props: {
  token: string;
  draft: Rec;
  onRefresh: () => void;
  onActivity: (job?: string) => void;
  onIndex: (id: string) => void;
  onReviewAgain: () => void;
  onCancel: () => void;
  onChooseFolder?(): void;
}): JSX.Element {
  const [apply, runApply] = useCall();
  const [receipt, runReceipt] = useCall();
  const confirmButton = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => confirmButton.current?.focus(), []);
  const applied = okResult(apply);
  const refusal = setupFailure(apply);
  const saved = rec(okResult(receipt)?.receipt);
  const originalConfirmed = saved?.stage === 'ready' && isCatalogId('idx_', str(saved.index_id) ?? '');
  const unresolved = unknownIn(apply) && !originalConfirmed;
  const request = rec(props.draft.request);
  const submittedDraft = body.indexSetupApply(props.draft);
  const name = str(request?.name) ?? 'The folder';
  const indexId = str(applied?.index_id) ?? str(rec(applied?.receipt)?.index_id) ?? (originalConfirmed ? str(saved.index_id) : null);
  const checkOriginal = () => void runReceipt(OPS.catalogIndexSetupReceipt,
    reviewedCall(body.indexSetupReceipt(), props.token), { publicInput: { folder: rec(request?.registration)?.root } });
  const setupResult = (result: unknown, original: boolean) => {
    const stage = rec(rec(result)?.receipt)?.stage;
    const title = original ? 'Original folder request for ' + name : 'Add ' + name;
    if (stage === 'ready') return { title: original ? title : 'Folder added',
      status: name + ' was added. Follow indexing in Jobs and logs.' };
    if (stage === 'reserved' || stage === 'prepared') return {
      title: original ? title : 'Folder request accepted',
      status: stage === 'reserved' ? 'AIRK reserved a place for ' + name + '. Setup is still pending.'
        : 'AIRK prepared setup for ' + name + '. The folder registration has yet to complete.',
    };
    return { title, status: 'AIRK found no receipt that confirms that ' + name + ' was added.' };
  };
  const resultDescription = {
    title: 'Add a folder', pending: `Adding ${name}…`,
    submitted: () => ({ title: 'Folder request sent', status: `Waiting for AIRK to confirm the request for ${name}.` }),
    accepted: () => ({ title: 'Indexing request accepted', status: `AIRK accepted the request for ${name}. Follow it in Jobs and logs.` }),
    success: (result: unknown) => setupResult(result, false),
    errorTitle: (diagnostic: { code?: string }) => diagnostic.code === 'folder_not_readable' || diagnostic.code?.startsWith('index_setup_path_')
      ? 'Folder could not be read' : undefined,
    recover: (diagnostic: { code?: string }) => props.onChooseFolder && (diagnostic.code === 'folder_not_readable' || diagnostic.code?.startsWith('index_setup_path_'))
      ? { label: 'Choose another folder', run: props.onChooseFolder } : undefined,
  };
  return (
    <section class="panel apply">
      <DraftSummary draft={props.draft} />
      <div class="actions">
        <button ref={confirmButton} type="button" disabled={apply.phase === 'pending' || applied !== null || unknownIn(apply)} onClick={() =>
          void runApply(OPS.catalogIndexSetupApply, reviewedCall(submittedDraft, props.token),
            { publicInput: submittedDraft })
        }>Add folder</button>
        <button type="button" class="secondary" onClick={props.onCancel} disabled={apply.phase === 'pending' || unresolved}>
          {applied !== null || originalConfirmed ? 'Back to folder setup' : 'Cancel'}
        </button>
      </div>
      {refusal !== undefined && <p class="error" role="alert">{refusal}</p>}
      {originalConfirmed && unknownIn(apply) ? ui.TechnicalDetails({
        filename: 'airk-earlier-folder-response.json', description: 'Earlier response before the original receipt confirmed setup.',
        value: historicalReply(apply),
      }) : <>
        <Outcome state={apply} description={resultDescription} checkOriginalRequest={{ label: 'Check original request', run: checkOriginal }} />
        <ReviewHint state={apply} confirm={null} onReviewAgain={props.onReviewAgain} />
      </>}
      {(applied !== null || originalConfirmed) && <div class="actions">
        {!originalConfirmed && <button type="button" class="secondary" onClick={checkOriginal}>Check original request</button>}
        <button type="button" class="secondary" onClick={props.onRefresh}>Check index library</button>
        {indexId !== null && isCatalogId('idx_', indexId) && <button type="button" onClick={() => props.onIndex(indexId)}>View index details</button>}
        <button type="button" class="secondary" onClick={() => props.onActivity()}>Open Jobs and logs</button>
      </div>}
      <Outcome state={receipt} receiptOnly description={{
        title: 'Check the original folder request for ' + name, pending: 'Checking the folder request…',
        success: result => setupResult(result, true),
      }} />
      <ReceiptHint state={receipt} />
    </section>
  );
}

export function SetupIndex(props: {
  revision: number | null;
  root: string | null;
  seq: number;
  onRefresh: () => void;
  onActivity: (job?: string) => void;
  onIndex: (id: string) => void;
}): JSX.Element {
  const [name, setName] = useState('');
  const [primary, setPrimary] = useState('');
  const [dataRoot, setDataRoot] = useState('');
  const [collection, setCollection] = useState('');
  const [additional, setAdditional] = useState('');
  const [watch, setWatch] = useState(true);
  const [nameTouched, setNameTouched] = useState(false);
  const [dataTouched, setDataTouched] = useState(false);
  // The installation's data location (M24 starting list), the default parent.
  const [dataBase, setDataBase] = useState<string | null>(null);
  const [picking, setPicking] = useState<'primary' | 'data' | 'additional' | null>(null);
  const [draft, runDraft] = useCall();
  const [models, runModels] = useCall();
  const [cancelled, setCancelled] = useState(false);
  const reviewControl = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => { if (cancelled) reviewControl.current?.focus(); }, [cancelled]);
  const refusal = setupFailure(draft);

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
  // The installation's data location, from the native starting list. A
  // failed or early lookup (before the session is ready) is retried when the
  // catalog loads, from Try again, and by Review itself.
  const lookupDataBase = async (): Promise<string | null> => {
    const starts = await browse(null, false, null);
    if (!('listing' in starts)) {
      setLookupError(starts.error);
      return null;
    }
    const found = dataLocationOf(starts.listing);
    if (found === null) {
      setLookupError('the service listed no data location');
      return null;
    }
    setLookupError(null);
    setDataBase(found);
    return found;
  };
  useEffect(() => {
    if (dataBase === null) void lookupDataBase();
  }, [props.revision, props.seq]);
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
    if (!ready || props.revision === null) return;
    setCancelled(false);
    let root = 'root' in choice ? choice.root : null;
    if (root === null) {
      // The default was not known yet: look the data location up now.
      const base = await lookupDataBase();
      if (base === null) return;
      root = joinPath(base, collection);
    }
    void runDraft(
      OPS.catalogIndexSetupDraft,
      body.indexSetupDraft({
        expected_catalog_revision: props.revision,
        name: name.trim(),
        primary_root: primary.trim(),
        data_root: root,
        collection,
        additional_roots: extra.filter((entry): entry is { alias: string; path: string } => entry !== null),
        setup_watch: watch,
      }),
    );
  };
  const result = okResult(draft);
  const draftValue = rec(result?.draft);
  const token = reviewIn(draft);
  const reviewing = draftValue !== null && token !== null && !cancelled;
  return (
    <>
      <form hidden={reviewing}
        onSubmit={(event) => {
          event.preventDefault();
          void review();
        }}
      >
        <div class="row">
          <Field
            label="Folder to index"
            wide
            value={primary}
            onInput={(value) => applyRoot(value, false)}
          />
          <button type="button" class="secondary" onClick={() => setPicking('primary')}>
            Browse…
          </button>
        </div>
        <div class="row">
          <Field
            label="Name"
            value={name}
            onInput={(value) => {
              setName(value);
              setNameTouched(true);
            }}
          />
        </div>
        <div class="row">
          <Field
            label="Index storage folder"
            wide
            value={shownDataRoot}
            onInput={(value) => {
              setDataRoot(value);
              // Clearing the field returns to the default.
              setDataTouched(value.trim() !== '');
            }}
          />
          <button type="button" class="secondary" onClick={() => setPicking('data')}>
            Browse…
          </button>
        </div>
        <p class="muted">{DATA_ROOT_HINT}</p>
        {'pending' in choice ? (
          <p class="muted">
            AIRK will check the default storage folder when you review.
          </p>
        ) : null}
        {'missing' in choice && collectionValid ? (
          <p class="error">
            {choice.missing}{' '}
            <button type="button" class="secondary" onClick={() => void lookupDataBase()}>
              Try again
            </button>
          </p>
        ) : null}
        <div class="row">
          <button type="button" class="secondary" onClick={() => setPicking('additional')}>Add another source folder</button>
        </div>
        {extra.length > 0 && <ul aria-label="Additional folders">{extra.map(entry => entry && <li key={entry.alias}>
          {entry.path} <button type="button" class="secondary" onClick={() => setAdditional(current =>
            parseAdditional(current).filter(folder => folder?.alias !== entry.alias && folder !== null)
              .map(folder => `${folder!.alias}=${folder!.path}`).join('\n')
          )}>Remove</button>
        </li>)}</ul>}
        <div class="row">
          <label class="check">
            <input type="checkbox" checked={watch} onChange={(event) => setWatch(event.currentTarget.checked)} />
            Keep the index current after edits (watch sources)
          </label>
        </div>
        <p class="muted">
          {props.revision === null ? 'Check the index library before reviewing setup.' : ''}
        </p>
        <button ref={reviewControl} type="submit" disabled={!ready || draft.phase === 'pending'}>
          Review setup
        </button>
      </form>
      <details hidden={reviewing}><summary>Check local models</summary>
        <button type="button" class="secondary" onClick={() => void runModels('models.catalog', { model_catalog: {} })}>Read model catalog</button>
        <Outcome state={models} description={{
          title: 'Local models', pending: 'Checking local models…',
          success: value => {
            const document = rec(rec(value)?.document);
            const manifest = rec(rec(document?.bundled_model)?.manifest);
            return { title: 'Local model information is available',
              status: 'Open Local scoring status to review how AIRK uses scoring.',
              facts: typeof manifest?.name === 'string' ? [{ label: 'Bundled model', value: manifest.name }] : undefined };
          },
        }} />
      </details>
      {picking !== null ? (
        <FolderPicker
          title={
            picking === 'primary'
              ? 'Choose the folder to index'
              : picking === 'data'
                ? "Choose where this index's storage goes"
                : 'Choose an additional folder to index'
          }
          initial={picking === 'primary' ? primary : picking === 'data' ? shownDataRoot || (dataBase ?? '') : ''}
          allowNew={picking === 'data'}
          onClose={() => setPicking(null)}
          onPick={(chosen) => {
            if (picking === 'primary') applyRoot(chosen, false);
            else if (picking === 'data') {
              setDataRoot(chosen);
              setDataTouched(true);
            } else {
              setAdditional((current) => {
                const alias = aliasFor(chosen, parseAdditional(current));
                return `${current.trim() === '' ? '' : `${current.trimEnd()}\n`}${alias}=${chosen}`;
              });
            }
            setPicking(null);
          }}
        />
      ) : null}
      {refusal !== undefined ? <p class="error">{refusal}</p> : null}
      {!reviewing && <Outcome state={draft} description={{
        title: 'Review the folder', pending: 'Checking the folder…',
        success: () => ({ title: 'Folder reviewed', status: 'Review the folder again to make a change.' }),
      }} />}
      {result !== null && token === null ? (
        <p class="error">AIRK could not prepare this folder. Check the folder and review again.</p>
      ) : null}
      {reviewing ? (
        <ApplySetup
          key={token}
          token={token}
          draft={draftValue}
          onRefresh={props.onRefresh}
          onActivity={props.onActivity}
          onIndex={props.onIndex}
          onReviewAgain={review}
          onCancel={() => setCancelled(true)}
          onChooseFolder={() => { setCancelled(true); setPicking('primary'); }}
        />
      ) : null}
      {reviewing && ui.TechnicalDetails({ filename: 'airk-folder-review.json', value: draftValue })}
    </>
  );
}
