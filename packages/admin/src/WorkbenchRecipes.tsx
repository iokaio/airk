// SPDX-License-Identifier: Apache-2.0
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { RecipeMutation, ReusableReadPlanInputs, SavedQueryInputs } from '../../contracts-gen/workbench_reads';
import type { WorkbenchExportPage } from '../../contracts-gen/i3';
import { executePrepared, GUIDE_RECIPES, portablePlanInputs, prepareGuide, prepareReusable, preparedPlan } from '../../ui/src/workbench/recipes';
import { array, fields, string } from '../../ui/src/workbench/search';
import { callProject } from './api';
import { body } from './operations';
import { browserResult, projectSelection } from './projectSpace';
import { readRecordBody, recordAddress, type KnownSpace, type RecordAddress } from './recordBrowser';
import { searchBody } from './SearchScreen';
import { currentSession, onSessionChange } from './session';
import { captureRecipeWindow, recipeReadMatchesScope, serializeRecipeResponse } from '../../vscode/src/workbenchRecipeScope';
import { WorkbenchExportControls } from './WorkbenchExportControls';

const classes = ['saved_query', 'reusable_read_plan'] as const;
const id = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, '0')).join('');

export function WorkbenchRecipes({ project, query }: { project: KnownSpace; query: string }) {
  const members = project.members.filter(member => member.roots.length > 0);
  const [surface, setSurface] = useState(() => ({ session: currentSession(), epoch: 0 }));
  useLayoutEffect(() => onSessionChange(session => setSurface(previous => ({ session, epoch: previous.epoch + 1 }))), []);
  const roster = JSON.stringify([surface.epoch, project.id, project.namespace, project.revision,
    members.map(member => [member.id, member.roots.map(root => root.id)])]);
  const [selected, select] = useState<{ roster: string; id: string }>();
  const member = selected?.roster === roster ? members.find(member => member.id === selected.id) : undefined;
  const index = member?.id ?? '';
  return <section aria-label="Saved searches and workflow guides">
    <label>Recipe index
      <select value={index} onChange={event => select({ roster, id: event.currentTarget.value })}>
        <option value="">Select an index</option>
        {members.map(member => <option key={member.id} value={member.id}>{member.name}</option>)}
      </select>
    </label>
    {member && surface.session?.kind === 'browser' && surface.session.space === project.id && <Recipes
      key={JSON.stringify([surface.epoch, project.id, project.namespace, project.revision, index, member.roots.map(root => root.id)])}
      project={project} index={index} query={query} />}
  </section>;
}

function Recipes({ project, index, query }: { project: KnownSpace; index: string; query: string }) {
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
  const [searchInput, setSearchInput] = useState(JSON.stringify({ query, path_prefix: '' }, null, 2));
  const [plan, setPlan] = useState<Record<string, unknown>>();
  const [preview, setPreview] = useState<WorkbenchExportPage>();
  const [receipt, setReceipt] = useState<WorkbenchExportPage>();
  const [records, setRecords] = useState<{ address: RecordAddress; title: string }[]>([]);
  const [cursor, setCursor] = useState<string>();
  const [review, setReview] = useState<{ address: RecordAddress; snapshot: string; title: string }>();
  const [transfer, setTransfer] = useState<{ bundle: string; review: string }>();
  const [transferClasses, setTransferClasses] = useState<ReadonlyArray<(typeof classes)[number]>>(classes);
  const [imported, setImported] = useState<{ title: string; class: string; inputs: Record<string, unknown> }[]>([]);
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
    catch (error) { if (current()) setProblem(error instanceof Error ? error.message : String(error)); }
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
    setPlan(undefined);
    setPreview(undefined);
    const result = await read('airk_parse', request);
    setPlan(preparedPlan(result.payload));
    setPreview(result.page);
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
    setRecords(previous => after ? [...previous, ...next] : next);
    setCursor(string(page.next_cursor) || undefined);
  }

  async function rerun(address: RecordAddress) {
    if (address.indexId !== index) throw Error('The saved recipe is outside this index.');
    const saved = await readRecordBody(project, address, page => {
      check();
      serializeRecipeResponse(page);
      setReceipt(page);
    });
    check();
    const inputs = fields(saved?.recipe).inputs;
    if (!inputs) throw Error('This record has no retained inputs.');
    if (address.ref.class === 'saved_query') await read('airk_search', fields(inputs));
    else await prepare(prepareReusable(inputs as ReusableReadPlanInputs));
  }

  async function exportRecord(address: RecordAddress) {
    const preview = await mutate({ operation: 'preview_removal', ...address.ref });
    const snapshot = fields(preview.preview).snapshot;
    if (typeof snapshot !== 'string') throw Error('The saved recipe is unavailable.');
    const result = await mutate({ operation: 'export_record', ...address.ref, expected_snapshot: snapshot });
    download(result, 'airk-recipe-' + address.ref.id);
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
    const offered = array(fields(fields(JSON.parse(bundle)).manifest).classes);
    const selected = transferClasses.filter(kind => offered.includes(kind));
    if (!selected.length) throw Error('The bundle contains none of the selected recipe classes.');
    const result = await mutate({ operation: 'preview_bundle', bundle, classes: selected });
    if (typeof result.review !== 'string') throw Error('The service did not review this bundle.');
    setTransfer({ bundle, review: result.review });
    setNotice('Review the manifest and item outcomes before importing.');
  }

  async function importBundle(review: { bundle: string; review: string }) {
    const result = await mutate({ operation: 'apply_bundle', ...review });
    if (result.status !== 'applied') throw Error('The service did not confirm the import.');
    const accepted = array(fields(result.result).items).map(fields);
    const items = array(fields(JSON.parse(review.bundle)).items).map(fields);
    setImported(items.flatMap(item => {
      const body = fields(fields(item.payload).body);
      const recipe = fields(body.recipe);
      const inputs = fields(recipe.inputs);
      const retained = accepted.some(row => {
        const key = fields(row.key);
        return key.id === item.id && key.origin_scope === item.origin_scope && key.kind === item.kind
          && row.class === body.class && (row.outcome === 'imported' || row.outcome === 'already_imported');
      });
      return retained && Object.keys(inputs).length > 0 && typeof body.class === 'string'
        ? [{ title: string(recipe.title), class: body.class, inputs }] : [];
    }));
    setTransfer(undefined);
    setNotice('Import complete. Select a retained recipe to use it in this index.');
  }

  function edit() { setPlan(undefined); setPreview(undefined); }
  const needsTerms = GUIDE_RECIPES.find(recipe => recipe.id === guide)?.needsTerms;
  return <>
    <details>
      <summary>Workflow guide</summary>
      <fieldset disabled={loading}>
        <label>Guide<select value={guide} onChange={event => { edit(); setGuide(event.currentTarget.value); }}>
          {GUIDE_RECIPES.map(recipe => <option key={recipe.id} value={recipe.id}>{recipe.title}</option>)}
        </select></label>
        {needsTerms && <>
          <label>Search words<input value={term} onInput={event => { edit(); setTerm(event.currentTarget.value); }} /></label>
          <label>Symbol<input value={symbol} onInput={event => { edit(); setSymbol(event.currentTarget.value); }} /></label>
        </>}
        <label>Relative path prefix<input value={path} onInput={event => { edit(); setPath(event.currentTarget.value); }} /></label>
        <button type="button" onClick={() => void act(() => prepare(prepareGuide(guide, term, symbol, path)))}>Preview read plan</button>
        {plan && <>
          <pre>{JSON.stringify(plan, null, 2)}</pre>
          <button type="button" onClick={() => void act(async () => { await read('airk_parse', executePrepared(plan)); })}>Run reviewed plan</button>
          <button type="button" disabled={!title.trim()} onClick={() => void act(async () => {
            const inputs = portablePlanInputs(plan);
            const result = await mutate({ operation: 'save_read_plan', id: id(), recipe: { title, capture: 'full_text', inputs } });
            setNotice(result.status === 'saved' ? 'Read plan saved.' : String(result.status));
          })}>Save reusable inputs</button>
        </>}
      </fieldset>
    </details>
    <details>
      <summary>Saved searches and plans</summary>
      <fieldset disabled={loading}>
        <label>Record name<input value={title} maxLength={256} onInput={event => setTitle(event.currentTarget.value)} /></label>
        <label>Search arguments (JSON)<textarea value={searchInput} onInput={event => setSearchInput(event.currentTarget.value)} /></label>
        <button type="button" disabled={!query.trim()}
          onClick={() => setSearchInput(JSON.stringify({ query, path_prefix: '' }, null, 2))}>Use current search text</button>
        <button type="button" disabled={!title.trim()} onClick={() => void act(async () => {
          if (new TextEncoder().encode(searchInput).length > 24 * 1024) throw Error('Search arguments exceed 24 KiB.');
          const inputs = JSON.parse(searchInput) as SavedQueryInputs;
          const result = await mutate({ operation: 'save_query', id: id(), recipe: { title, capture: 'full_text', inputs } });
          setNotice(result.status === 'saved' ? 'Search saved.' : String(result.status));
        })}>Save search</button>
        <button type="button" onClick={() => void act(() => list())}>List saved recipes</button>
        {records.map(({ address, title }) => <div key={address.ref.id}>
          <strong>{title}</strong>{' '}
          <button type="button" onClick={() => void act(() => rerun(address))}>
            {address.ref.class === 'saved_query' ? 'Rerun search' : 'Review plan'}
          </button>
          <button type="button" onClick={() => void act(async () => {
            setReview(undefined);
            const result = await mutate({ operation: 'preview_removal', ...address.ref });
            const item = fields(result.preview);
            if (typeof item.snapshot === 'string' && item.id === address.ref.id && item.class === address.ref.class) {
              setReview({ address, snapshot: item.snapshot, title: string(item.title) });
            } else setNotice(String(result.status));
          })}>Preview removal</button>
          <button type="button" onClick={() => void act(() => exportRecord(address))}>Export recipe</button>
        </div>)}
        <fieldset>
          <legend>Transfer classes</legend>
          {classes.map(kind => <label key={kind}><input type="checkbox" checked={transferClasses.includes(kind)}
            onChange={event => {
              const checked = event.currentTarget.checked;
              setTransfer(undefined);
              setTransferClasses(previous => checked ? [...previous, kind] : previous.filter(value => value !== kind));
            }} />{kind === 'saved_query' ? 'Saved queries' : 'Reusable read plans'}</label>)}
          <button type="button" disabled={!transferClasses.length} onClick={() => void act(async () => {
            const result = await mutate({ operation: 'export_classes', classes: [...transferClasses] });
            download(result, 'airk-recipe-classes');
          })}>Export selected recipe classes</button>
        </fieldset>
        <label>Import recipe bundle<input type="file" accept=".json,application/json" disabled={!transferClasses.length} onChange={event => {
          const file = event.currentTarget.files?.[0];
          event.currentTarget.value = '';
          if (file) void act(() => previewImport(file));
        }} /></label>
        {transfer && <button type="button" onClick={() => void act(() => importBundle(transfer))}>Import reviewed bundle</button>}
        {imported.map((item, offset) => <button key={offset} type="button" onClick={() => void act(async () => {
          if (item.class === 'saved_query') await read('airk_search', item.inputs);
          else await prepare(prepareReusable(item.inputs as unknown as ReusableReadPlanInputs));
        })}>Use imported recipe {item.title}</button>)}
        {cursor && <button type="button" onClick={() => void act(() => list(cursor))}>More saved recipes</button>}
        {review && <div role="group" aria-label="Review recipe removal">
          <p>Remove {review.title}?</p>
          <button type="button" onClick={() => void act(async () => {
            const result = await mutate({ operation: 'remove', ...review.address.ref, expected_snapshot: review.snapshot });
            setReview(undefined);
            if (result.status === 'removed') setRecords(prev => prev.filter(item => item.address.ref.id !== review.address.ref.id));
            setNotice(String(result.status));
          })}>Remove saved recipe</button>
          <button type="button" onClick={() => setReview(undefined)}>Keep recipe</button>
        </div>}
      </fieldset>
    </details>
    {problem && <p role="alert">{problem}</p>}
    {notice && <p role="status">{notice}</p>}
    {receipt && <details><summary>Complete recipe receipt</summary>
      <pre>{JSON.stringify(preview ? [preview, receipt] : [receipt], null, 2)}</pre>
      <WorkbenchExportControls project={project.id} kind="evidence" pages={preview && preview !== receipt ? [preview, receipt] : [receipt]} />
    </details>}
  </>;
}
