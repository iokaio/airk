// SPDX-License-Identifier: Apache-2.0
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { RecipeMutation, ReusableReadPlanInputs, SavedQueryInputs } from '../../contracts-gen/workbench_reads';
import type { WorkbenchExportPage } from '../../contracts-gen/i3';
import { executePrepared, GUIDE_RECIPES, portablePlanInputs, prepareGuide, prepareReusable, preparedPlan, readPlanFacts, withheldCitationOrdinals } from '../../ui/src/workbench/recipes';
import { array, fields, string } from '../../ui/src/workbench/search';
import { callProject } from './api';
import { body } from './operations';
import { browserResult, projectSelection } from './projectSpace';
import { readRecordBody, recordAddress, type KnownSpace, type RecordAddress } from './recordBrowser';
import { searchBody } from './SearchScreen';
import { currentSession, onSessionChange } from './session';
import { captureRecipeWindow, recipeReadMatchesScope, serializeRecipeResponse } from '../../vscode/src/workbenchRecipeScope';
import { WorkbenchExportControls } from './WorkbenchExportControls';
import { WorkbenchGuideOutcome, type GuideOutcome } from './WorkbenchGuideOutcome';
import { workbenchPresentation, workbenchReadProblem } from './WorkbenchPresentation';
import { projectEvidenceRows, type EvidenceRow } from '../../vscode/src/editorWebview/evidenceDesk';

const classes = ['saved_query', 'reusable_read_plan'] as const;
const id = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join('');

const importLabels: Record<string, string> = {
  class_not_selected: 'Class excluded', removed: 'Previously removed', expired: 'Retention expired',
  recording_off: 'Recording is off for this class', capture_refused: 'Capture policy excludes this item',
  already_imported: 'Already imported', identity_conflict: 'Conflicts with an existing item', imported: 'Imported',
};

function matchedRecipe(items: readonly Record<string, unknown>[], key: Record<string, unknown>, className: unknown) {
  const item = items.find(item => key.id === item.id && key.origin_scope === item.origin_scope && key.kind === item.kind
    && className === fields(fields(item.payload).body).class);
  return fields(fields(fields(item?.payload).body).recipe);
}

function recipeName(recipe: Record<string, unknown>, className: unknown): string {
  return string(recipe.title) || (className === 'saved_query' ? 'Saved search'
    : className === 'reusable_read_plan' ? 'Workflow guide' : 'Saved record');
}

export function WorkbenchRecipes({ project, query, allowTransfer = true }: { project: KnownSpace; query: string; allowTransfer?: boolean }) {
  const members = project.members.filter(member => member.roots.length > 0);
  const [surface, setSurface] = useState(() => ({ session: currentSession(), epoch: 0 }));
  useLayoutEffect(() => onSessionChange(session => setSurface(previous => ({ session, epoch: previous.epoch + 1 }))), []);
  const roster = JSON.stringify([surface.epoch, project.id, project.namespace, project.revision,
    members.map(member => [member.id, member.roots.map(root => root.id)])]);
  const [selected, select] = useState<{ roster: string; id: string }>();
  const member = selected?.roster === roster ? members.find(member => member.id === selected.id) : undefined;
  const index = member?.id ?? '';
  return <section aria-label="Saved searches and workflow guides">
    <label class="wb-recipe-folder">Folder for saved searches and guides
      <select value={index} onChange={event => select({ roster, id: event.currentTarget.value })}>
        <option value="">Choose a folder</option>
        {members.map(member => <option key={member.id} value={member.id}>{member.name}</option>)}
      </select>
    </label>
    {member && surface.session?.kind === 'browser' && surface.session.space === project.id && <Recipes
      key={JSON.stringify([surface.epoch, project.id, project.namespace, project.revision, index, member.roots.map(root => root.id)])}
      project={project} index={index} query={query} allowTransfer={allowTransfer} />}
  </section>;
}

function Recipes({ project, index, query, allowTransfer }: { project: KnownSpace; index: string; query: string; allowTransfer: boolean }) {
  const lifetime = useRef({ live: true, session: currentSession() });
  useLayoutEffect(() => {
    lifetime.current.live = true;
    return () => { lifetime.current.live = false; };
  }, []);
  const [guide, setGuide] = useState<string>(GUIDE_RECIPES[0].id);
  const [term, setTerm] = useState(query);
  const [symbol, setSymbol] = useState('');
  const [path, setPath] = useState('');
  const [title, setTitle] = useState('');
  const [searchInput, setSearchInput] = useState(query);
  const [searchFolder, setSearchFolder] = useState('');
  const [omitFolder, setOmitFolder] = useState('');
  const [plan, setPlan] = useState<Record<string, unknown>>();
  const [guideOutcome, setGuideOutcome] = useState<GuideOutcome & { source: 'preview' | 'saved' }>();
  const [preview, setPreview] = useState<WorkbenchExportPage>();
  const [receipt, setReceipt] = useState<WorkbenchExportPage>();
  const [records, setRecords] = useState<{ address: RecordAddress; title: string }[]>([]);
  const [selected, select] = useState<{ address: RecordAddress; title: string; inputs: Record<string, unknown> }>();
  const [results, setResults] = useState<EvidenceRow[]>();
  const [listed, setListed] = useState(false);
  const [cursor, setCursor] = useState<string>();
  const [review, setReview] = useState<{ address: RecordAddress; snapshot: string; title: string }>();
  const [transfer, setTransfer] = useState<{ bundle: string; review: string; filename: string; items: string[]; omissions: { title: string; citations: number[] }[] }>();
  const [transferClasses, setTransferClasses] = useState<ReadonlyArray<(typeof classes)[number]>>(classes);
  const [imported, setImported] = useState<{
    title: string; class: unknown; inputs: Record<string, unknown>; outcome: string;
  }[]>([]);
  const [loading, setLoading] = useState(false);
  const [notice, setNotice] = useState('');
  const [problem, setProblem] = useState('');
  const busy = useRef(false);

  const current = () => lifetime.current.live && lifetime.current.session === currentSession();
  function check() {
    if (!current()) throw Error('The project view has changed.');
  }

  async function act(run: () => Promise<void>) {
    if (busy.current || !current()) return;
    busy.current = true;
    setLoading(true);
    setProblem('');
    setNotice('');
    try { await run(); }
    catch (error) { if (current()) setProblem(workbenchReadProblem(error, 'reading saved searches and workflow guides')); }
    finally { busy.current = false; if (current()) setLoading(false); }
  }

  async function read(tool: string, arguments_: Record<string, unknown>) {
    check();
    const selection = projectSelection(project, [index]);
    const admitted = fields(browserResult(await callProject(project.id, 'workbench.scope', selection)));
    check();
    const authority = fields(admitted.selection);
    const scope = captureRecipeWindow({ scope_identity: authority.scope_identity, window_scope_selection: selection });
    const roots = project.members.find(member => member.id === index)?.roots.map(root => root.id) ?? [];
    if (!scope || authority.owner !== 'admin' || authority.catalog_revision !== scope.revision
        || !Array.isArray(admitted.index_ids) || admitted.index_ids.length !== 1 || admitted.index_ids[0] !== index
        || !Array.isArray(admitted.project_ids) || admitted.project_ids.length !== 1 || admitted.project_ids[0] !== project.id
        || !roots.length) throw Error('The service did not grant this recipe selection.');
    const request = { selection, method: body.searchCall(tool, arguments_, 'full') };
    const result = await callProject(project.id, 'search.call', request);
    check();
    const response = browserResult(result);
    const payload = searchBody(response);
    const page = { request, response };
    serializeRecipeResponse(page);
    if (!recipeReadMatchesScope(payload, { ...scope, owner: 'admin', roots }, tool, arguments_)) {
      throw Error('The service returned a recipe result for a different selection.');
    }
    setReceipt(page);
    if (fields(fields(response).result).isError === true) throw Error('The native read was refused. See the complete receipt.');
    return { payload, page };
  }

  async function prepare(request: Record<string, unknown>) {
    edit();
    const result = await read('airk_parse', request);
    setPlan(preparedPlan(result.payload));
    setPreview(result.page);
  }

  async function runGuide(reviewed: Record<string, unknown>, source: 'preview' | 'saved') {
    setGuideOutcome(undefined);
    const { payload } = await read('airk_parse', executePrepared(reviewed));
    setGuideOutcome({ plan: reviewed, result: payload, source });
  }

  async function mutate(request: RecipeMutation) {
    check();
    const input = { selection: projectSelection(project, [index]), request };
    const result = await callProject(project.id, 'workbench.record.recipe', input);
    check();
    const page = { request: input, response: result.kind === 'ok' ? result.envelope : result };
    serializeRecipeResponse(page);
    setReceipt(page);
    if (result.kind === 'failed' && result.envelope.error.code === 'import_archive_reset') {
      setTransfer(undefined);
      setImported([]);
      throw Error('The old import archive was reset. Preview the original bundle again to import it.');
    }
    return fields(browserResult(result));
  }

  async function list(after?: string) {
    const { payload } = await read('read_work', { view: 'list', project_id: project.id, classes, cursor: after });
    const page = fields(payload.result);
    if (payload.schema !== 'airk.workbench.read-work-list/1' || page.project_id !== project.id
        || page.index_id !== index || page.disclosure !== 'titles_only') {
      throw Error('The service did not return a titles-only recipe list for this selection.');
    }
    const next = array(page.records).map(raw => {
      const item = fields(raw), record = fields(item.record);
      const address = recordAddress({ indexId: index, ref: item.ref }, project);
      if (!address || !classes.some(kind => kind === address.ref.class) || record.full_text != null) {
        throw Error('The service returned an invalid recipe entry.');
      }
      return { address, title: string(record.title) };
    });
    setListed(true);
    setRecords(previous => after ? [...previous, ...next] : next);
    setCursor(string(page.next_cursor) || undefined);
  }

  async function selectRecipe(address: RecordAddress, name: string) {
    select(undefined);
    setResults(undefined);
    setReview(undefined);
    if (address.indexId !== index) throw Error('The saved recipe is outside this index.');
    const saved = await readRecordBody(project, address, page => {
      check();
      serializeRecipeResponse(page);
      setReceipt(page);
    });
    check();
    const inputs = fields(saved?.recipe).inputs;
    if (!inputs) throw Error('This record has no retained inputs.');
    select({ address, title: name, inputs: fields(inputs) });
    if (address.ref.class === 'reusable_read_plan') await prepare(prepareReusable(inputs as ReusableReadPlanInputs));
  }

  async function runSearch(inputs: Record<string, unknown>) {
    const { payload } = await read('airk_search', inputs);
    setResults(projectEvidenceRows(payload, id => project.members.find(member => member.id === id)?.name ?? 'Unavailable folder'));
  }

  async function exportRecord(address: RecordAddress) {
    const preview = await mutate({ operation: 'preview_removal', ...address.ref });
    const snapshot = fields(preview.preview).snapshot;
    if (typeof snapshot !== 'string') throw Error('The saved recipe is unavailable.');
    const result = await mutate({ operation: 'export_record', ...address.ref, expected_snapshot: snapshot });
    download(result, 'airk-saved-search-or-guide');
  }

  function download(result: Record<string, unknown>, fileName: string) {
    if (typeof result.bundle !== 'string') throw Error('The service did not return a transfer bundle.');
    const url = URL.createObjectURL(new Blob([result.bundle], { type: 'application/json' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = fileName + '.json';
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 0);
  }

  async function previewImport(file: File) {
    setTransfer(undefined);
    setImported([]);
    if (file.size > 60 * 1024) throw Error('Recipe bundle exceeds the browser upload budget.');
    const bundle = await file.text();
    check();
    const contents = fields(JSON.parse(bundle));
    const bundleItems = array(contents.items).map(fields);
    const offered = array(fields(contents.manifest).classes);
    const selected = transferClasses.filter(kind => offered.includes(kind));
    if (!selected.length) throw Error('The bundle contains none of the selected recipe classes.');
    const result = await mutate({ operation: 'preview_bundle', bundle, classes: selected });
    if (typeof result.review !== 'string') throw Error('The service did not review this bundle.');
    const plan = fields(result.plan);
    const items = array(plan.items).map(value => {
      const item = fields(value);
      const title = recipeName(matchedRecipe(bundleItems, fields(item.key), item.class), item.class);
      const outcome = item.outcome === 'imported' ? 'Ready to import' : importLabels[string(item.outcome)] ?? 'Import status unavailable';
      return title + ' · ' + outcome;
    });
    const omissions = array(plan.citation_omissions).map(value => {
      const item = fields(value);
      return { title: recipeName(matchedRecipe(bundleItems, item, item.class), item.class),
        citations: withheldCitationOrdinals(item) };
    });
    setTransfer({ bundle, review: result.review, filename: file.name, items, omissions });
  }

  async function importBundle(review: { bundle: string; review: string; filename: string }) {
    const result = await mutate({ operation: 'apply_bundle', bundle: review.bundle, review: review.review });
    if (result.status !== 'applied') throw Error('The service did not confirm the import.');
    const accepted = array(fields(result.result).items).map(fields);
    const items = array(fields(JSON.parse(review.bundle)).items).map(fields);
    setImported(accepted.map(row => {
      const recipe = matchedRecipe(items, fields(row.key), row.class);
      return { title: recipeName(recipe, row.class), class: row.class, inputs: fields(recipe.inputs), outcome: string(row.outcome) };
    }));
    setTransfer(undefined);
    const count = accepted.filter(item => item.outcome === 'imported').length;
    setNotice(count === 0 ? `No new items were imported from ${review.filename} into ${folderName}.`
      : `Imported ${count} ${count === 1 ? 'item' : 'items'} from ${review.filename} into ${folderName}.`);
  }

  function edit() { setPlan(undefined); setPreview(undefined); setGuideOutcome(undefined); }
  const needsTerms = GUIDE_RECIPES.find(recipe => recipe.id === guide)?.needsTerms;
  const planFacts = plan && readPlanFacts(plan);
  const folderName = project.members.find(member => member.id === index)?.name ?? 'Unavailable folder';
  return <>
    <details>
      <summary>Workflow guide</summary>
      <fieldset disabled={loading}>
        <label>Guide<select value={guide} onChange={event => { edit(); setGuide(event.currentTarget.value); }}>
          {GUIDE_RECIPES.map(recipe => <option key={recipe.id} value={recipe.id}>{recipe.title}</option>)}
        </select></label>
        <div class="wb-recipe-fields">
          {needsTerms && <>
            <label>Search words<input value={term} onInput={event => { edit(); setTerm(event.currentTarget.value); }} /></label>
            <label>Symbol<input value={symbol} onInput={event => { edit(); setSymbol(event.currentTarget.value); }} /></label>
          </>}
          <label>Limit to a folder within the index<input value={path} onInput={event => { edit(); setPath(event.currentTarget.value); }} /></label>
        </div>
        <button type="button" onClick={() => void act(() => prepare(prepareGuide(guide, term, symbol, path)))}>Preview workflow guide</button>
        {plan && planFacts && <section aria-label="Workflow guide preview">
          <p>Searches {folderName}{planFacts.folder ? ' / ' + planFacts.folder : ''}.</p>
          <ol>{planFacts.steps.map((step, position) => <li key={position}>{step}</li>)}</ol>
          {planFacts.calls !== undefined && planFacts.seconds !== undefined && <p>Up to {planFacts.calls} reads in {planFacts.seconds} seconds{planFacts.output !== undefined ? ', with up to ' + (planFacts.output / 1024).toLocaleString() + ' KB of results' : ''}.</p>}
          <button type="button" onClick={() => void act(() => runGuide(plan, 'preview'))}>Run reviewed plan</button>
          {guideOutcome?.source === 'preview' && <WorkbenchGuideOutcome {...guideOutcome} folder={folderName} />}
          <button type="button" disabled={!title.trim()} onClick={() => void act(async () => {
            const inputs = portablePlanInputs(plan);
            const result = await mutate({ operation: 'save_read_plan', id: id(), recipe: { title, capture: 'full_text', inputs } });
            setNotice(result.status === 'saved' ? 'Saved ' + title.trim() + '.' : 'AIRK could not confirm that this workflow guide was saved.');
          })}>Save workflow guide</button>
        </section>}
      </fieldset>
    </details>
    <details>
      <summary>Saved searches and guides</summary>
      <fieldset disabled={loading}>
        <div class="wb-recipe-fields"><label>Record name<input value={title} maxLength={256} onInput={event => setTitle(event.currentTarget.value)} /></label>
        <label>Search query<input value={searchInput} onInput={event => setSearchInput(event.currentTarget.value)} /></label>
        <label>Search within folder<input value={searchFolder} onInput={event => setSearchFolder(event.currentTarget.value)} /></label>
        <label>Skip folder<input value={omitFolder} onInput={event => setOmitFolder(event.currentTarget.value)} /></label></div>
        <button type="button" disabled={!query.trim()} onClick={() => setSearchInput(query)}>Use current search text</button>
        <button type="button" disabled={!title.trim() || !searchInput.trim()} onClick={() => void act(async () => {
          const inputs: SavedQueryInputs = { query: searchInput.trim(),
            path_prefix: searchFolder.trim(), ...(omitFolder.trim() && { exclude_path_prefix: omitFolder.trim() }) };
          if (new TextEncoder().encode(JSON.stringify(inputs)).length > 24 * 1024) throw Error('Shorten the search query or folder filters.');
          const result = await mutate({ operation: 'save_query', id: id(), recipe: { title, capture: 'full_text', inputs } });
          setNotice(result.status === 'saved' ? 'Saved ' + title.trim() + '.' : 'AIRK could not confirm that this search was saved.');
        })}>Save search</button>
        <button type="button" onClick={() => void act(() => list())}>List saved recipes</button>
        {listed && <div class="wb-list-detail">
          <section aria-label="Saved searches and guides">
            {records.length ? workbenchPresentation.CompactList({ label: 'Saved searches and guides', items: records.map(row => ({
              key: row.address.ref.id,
              content: <button type="button" aria-pressed={selected?.address.ref.id === row.address.ref.id}
                onClick={() => void act(() => selectRecipe(row.address, row.title))}>{row.title}</button>,
            })) }) : <p>No saved searches or guides in this folder.</p>}
          </section>
          {selected ? <section aria-label="Saved search or guide details">
            <h3>{selected.title}</h3><p>Folder {folderName}</p>
            {selected.address.ref.class === 'saved_query' ? <>
              <p>Query {string(selected.inputs.query)}</p>
              {selected.inputs.path_prefix ? <p>Within {string(selected.inputs.path_prefix)}</p> : null}
              {selected.inputs.exclude_path_prefix ? <p>Skip {string(selected.inputs.exclude_path_prefix)}</p> : null}
              <button type="button" onClick={() => void act(() => runSearch(selected.inputs))}>Run saved search</button>
              {results && (results.length ? <ul>{results.map((row, position) => <li key={position}>
                <strong>{row.title}</strong> {row.location}<p>{row.text}</p></li>)}</ul> : <p>No matching passages returned.</p>)}
            </> : planFacts && <><ol>{planFacts.steps.map((step, position) => <li key={position}>{step}</li>)}</ol>
              <button type="button" onClick={() => plan && void act(() => runGuide(plan, 'saved'))}>Run reviewed guide</button>
              {guideOutcome?.source === 'saved' && <WorkbenchGuideOutcome {...guideOutcome} folder={folderName} />}
            </>}
            <button type="button" onClick={() => void act(async () => {
              setReview(undefined);
              const { address } = selected;
              const result = await mutate({ operation: 'preview_removal', ...address.ref });
              const item = fields(result.preview);
              if (typeof item.snapshot === 'string' && item.id === address.ref.id && item.class === address.ref.class) {
                setReview({ address, snapshot: item.snapshot, title: string(item.title) });
              } else setNotice('Could not review removal. Reload the saved list.');
            })}>Preview removal</button>
            <button type="button" onClick={() => void act(() => exportRecord(selected.address))}>Export saved item</button>
          </section> : <p>Select a saved search or guide to review its inputs.</p>}
        </div>}
        {allowTransfer && <><fieldset>
          <legend>What to export</legend>
          {classes.map(kind => <label key={kind}><input type="checkbox" checked={transferClasses.includes(kind)}
            onChange={event => {
              const checked = event.currentTarget.checked;
              setTransfer(undefined);
              setTransferClasses(previous => checked ? [...previous, kind] : previous.filter(value => value !== kind));
            }} />{kind === 'saved_query' ? 'Saved searches' : 'Workflow guides'}</label>)}
          <button type="button" disabled={!transferClasses.length} onClick={() => void act(async () => {
            const result = await mutate({ operation: 'export_classes', classes: [...transferClasses] });
            download(result, 'airk-recipe-classes');
          })}>Export selected types</button>
        </fieldset>
        <p>This importer accepts saved searches and workflow guides.</p>
        <label>Import saved search or guide<input type="file" accept=".json,application/json" disabled={!transferClasses.length} onChange={event => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = '';
          if (file) void act(() => previewImport(file));
        }} /></label>
        {transfer && <section aria-label="Review import">
          <h3>Review import</h3>
          <dl class="wb-transfer-facts"><dt>Source file</dt><dd>{transfer.filename}</dd><dt>Destination</dt><dd>{folderName}</dd>
            <dt>Items reviewed</dt><dd>{transfer.items.length}</dd><dt>Records with omitted citations</dt><dd>{transfer.omissions.length}</dd></dl>
          <ul>{transfer.items.map((item, position) => <li key={position}>{item}</li>)}</ul>
          {transfer.omissions.length > 0 && <ul aria-label="Records with omitted citations">
            {transfer.omissions.map(({ title, citations }, position) => <li key={position}>{title}
              {citations.length ? <ul>{citations.map(ordinal =>
                <li key={ordinal}>Citation {ordinal} · Outside the selected folders</li>)}</ul> : ' · Citations omitted'}
            </li>)}
          </ul>}
          <button type="button" onClick={() => void act(() => importBundle(transfer))}>Import reviewed items</button>
          <button type="button" onClick={() => setTransfer(undefined)}>Cancel</button>
        </section>}
        {imported.length > 0 && <ul aria-label="Import outcomes">{imported.map((item, offset) => <li key={offset}>
          {item.title} · {importLabels[item.outcome] ?? 'Import status unavailable'}
          {(item.outcome === 'imported' || item.outcome === 'already_imported') && Object.keys(item.inputs).length > 0
            && (item.class === 'saved_query' || item.class === 'reusable_read_plan')
            && <button type="button" onClick={() => void act(async () => {
              if (item.class === 'saved_query') await read('airk_search', item.inputs);
              else await prepare(prepareReusable(item.inputs as unknown as ReusableReadPlanInputs));
            })}>{item.class === 'saved_query' ? 'Run saved search' : 'Review workflow guide'}</button>}
        </li>)}</ul>}</>}
        {!allowTransfer && <p>To import, open Local records from the Workbench navigation.</p>}
        {cursor && <button type="button" onClick={() => void act(() => list(cursor))}>More saved recipes</button>}
        {review && <div role="group" aria-label="Review recipe removal">
          <p>Remove {review.title}?</p>
          <button type="button" onClick={() => void act(async () => {
            const result = await mutate({ operation: 'remove', ...review.address.ref, expected_snapshot: review.snapshot });
            setReview(undefined);
            if (result.status === 'removed') {
              setRecords(prev => prev.filter(item => item.address.ref.id !== review.address.ref.id));
              select(undefined);
            }
            setNotice(result.status === 'removed' ? 'Saved item removed.' : 'AIRK could not confirm removal. Reload the saved list.');
          })}>Remove saved recipe</button>
          <button type="button" onClick={() => setReview(undefined)}>Keep recipe</button>
        </div>}
      </fieldset>
    </details>
    {problem && <p role="alert">{problem}</p>}
    {notice && <p role="status">{notice}</p>}
    {receipt && <>
      {workbenchPresentation.TechnicalDetails({ value: preview && preview !== receipt ? [preview, receipt] : [receipt], filename: 'airk-saved-search-or-guide.json' })}
      <WorkbenchExportControls project={project.id} kind="evidence" pages={preview && preview !== receipt ? [preview, receipt] : [receipt]} />
    </>}
  </>;
}
