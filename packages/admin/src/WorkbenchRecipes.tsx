// SPDX-License-Identifier: Apache-2.0
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { RecipeMutation, ReusableReadPlanInputs, SavedQueryInputs } from '../../contracts-gen/workbench_reads';
import type { WorkbenchExportPage } from '../../contracts-gen/i3';
import { executePrepared, GUIDE_RECIPES, portablePlanInputs, prepareGuide, prepareReusable, preparedPlan, readPlanFacts, withheldCitationOrdinals } from '../../ui/src/workbench/recipes';
import { array, fields, relativePath, string, type SearchCitation } from '../../ui/src/workbench/search';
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
import { combinedRows } from '../../vscode/src/explorerSearch';
import { browserWorkbenchSearch } from './workbenchSearch';
import { contextItem, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { RECORD_SETTINGS } from './browserRoutes';

type AddPassage = (item: ContextItem, asked: number) => string | undefined;

function recipeCitations(payload: Record<string, unknown>, project: KnownSpace, index: string): SearchCitation[] {
  const member = project.members.find(row => row.id === index);
  if (!member) return [];
  const sources: Array<{ row: unknown; root: unknown; path?: string; revision: unknown }> = [];
  if (payload.schema === 'airk.combined-read/1') {
    let combined: NonNullable<ReturnType<typeof combinedRows>>;
    try { combined = combinedRows(payload) ?? []; } catch { return []; }
    for (const { row, origin } of combined) {
      if (origin.index_id !== index || origin.project_ids.length !== 1 || origin.project_ids[0] !== project.id) continue;
      sources.push({ row, root: origin.source_root_id, path: origin.source_relative_path, revision: origin.publication.token });
    }
  } else {
    const [binding] = array(fields(payload.scope_observation).members).map(fields);
    const roots = array(binding?.source_root_ids);
    if (binding?.index_id !== index || roots.length !== 1) return [];
    const scope = fields(fields(payload.scope_observation).selection);
    if (scope.owner !== 'admin' || scope.catalog_revision !== project.revision
      || !array(binding.memberships).some(row => fields(row).project_id === project.id)) return [];
    const revision = fields(payload.publication).token;
    const source = Object.keys(fields(payload.evidence)).length ? fields(payload.evidence) : payload;
    for (const row of ['hits', 'facts', 'symbols', 'references', 'items'].flatMap(key => array(source[key]))) {
      sources.push({ row, root: roots[0], revision });
    }
  }
  const citations = new Map<string, SearchCitation>();
  for (const source of sources) {
    const row = fields(source.row), citation = fields(row.citation);
    const path = relativePath(citation.path ?? row.path), relative = relativePath(source.path ?? path);
    const rootId = string(source.root), revision = string(source.revision);
    const start = Number(citation.start_line ?? row.start_line ?? row.line), end = Number(citation.end_line ?? row.end_line ?? row.line);
    const hash = /^[0-9a-f]{64}$/.test(string(citation.content_hash)) ? string(citation.content_hash) : undefined;
    if (!path || !relative || !member.roots.some(root => root.id === rootId && !root.missing)
      || !/^airk-r1:[0-9a-f]{32}:(0|[1-9][0-9]{0,19}):[0-9a-f]{64}$/.test(revision)
      || !Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 1 || end < start) continue;
    const key = JSON.stringify([index, rootId, relative, revision, start, end, hash ?? null]);
    citations.set(key, { key, indexId: index, indexName: member.name, rootId, projects: [project.id], path, relative, revision,
      title: string(row.title ?? row.name) || relative, label: start === end ? 'Line ' + start : 'Lines ' + start + '–' + end,
      text: string(row.text), range: { start, end }, hash, kind: 'Passage', sourceState: 'document' });
  }
  return [...citations.values()];
}

function RecipeSource({ project, source, add, active }: {
  project: KnownSpace; source: SearchCitation; add?: AddPassage; active: boolean;
}) {
  const [opened, setOpened] = useState<Awaited<ReturnType<ReturnType<typeof browserWorkbenchSearch>['openCitation']>>>();
  const [loading, setLoading] = useState(false);
  const [notice, setNotice] = useState<string | { recordingOff: string }>('');
  const [problem, setProblem] = useState('');
  const ticket = useRef(0);
  useLayoutEffect(() => {
    setLoading(false);
    return () => { ticket.current++; };
  }, [project, source.key, active]);
  async function open() {
    if (!active || loading) return;
    const sequence = ++ticket.current, session = currentSession();
    const current = () => sequence === ticket.current && session === currentSession();
    setProblem(''); setNotice(''); setLoading(true);
    try {
      const outcome = await browserWorkbenchSearch(project).openCitation(source, () => {
        if (!current()) throw Error('The evidence view changed.');
      });
      if (!current()) return;
      if (!outcome.content) throw Error(outcome.error || 'The indexed passage is unavailable.');
      setOpened(outcome);
      if (outcome.refused) setProblem(outcome.refused);
    } catch (error) {
      if (current()) setProblem(workbenchReadProblem(error, 'opening indexed text'));
    } finally {
      if (current()) setLoading(false);
    }
  }
  return <article aria-label={source.title}>
    <strong>{source.title}</strong>
    <p>{source.relative} · {source.label}</p>
    {source.text && <p>{source.text}</p>}
    <div class="wb-actions">
      <button type="button" disabled={loading} onClick={() => void open()}>Open indexed passage</button>
      {add && opened?.origin && opened.content && <button type="button" onClick={() => {
        if (!active || !opened.origin || !opened.content) return;
        const item = contextItem(source.key, source.title, opened.origin, opened.content.text,
          { first: source.range.start, last: source.range.end });
        const refused = add({ ...item, sourceHash: source.hash }, performance.now());
        setNotice(refused ?? 'Added to Context.');
      }}>Add to Context</button>}
    </div>
    {loading && <p role="status">Opening indexed text…</p>}
    {problem && <p role="alert">{problem}</p>}
    {notice && <p role="status">{notice}</p>}
    {opened?.content && <pre class="wb-record-text">{opened.content.text}</pre>}
  </article>;
}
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

export function WorkbenchRecipes({ project, query, add, active = true, importRequest = 0, allowTransfer = true }: {
  project: KnownSpace; query: string; active?: boolean; importRequest?: number; add?: AddPassage; allowTransfer?: boolean;
}) {
  const members = project.members.filter(member => member.roots.length > 0);
  const [surface, setSurface] = useState(() => ({ session: currentSession(), epoch: 0 }));
  useLayoutEffect(() => onSessionChange(session => setSurface(previous => ({ session, epoch: previous.epoch + 1 }))), []);
  const roster = JSON.stringify([surface.epoch, project.id, project.namespace, project.revision,
    members.map(member => [member.id, member.roots.map(root => root.id)])]);
  const [selected, select] = useState<{ roster: string; id: string }>();
  const [visited, setVisited] = useState<{ roster: string; ids: string[] }>();
  const member = selected?.roster === roster ? members.find(member => member.id === selected.id) : undefined;
  const index = member?.id ?? '';
  return <section aria-label="Saved searches and workflow guides">
    <label class="wb-recipe-folder">Folder for saved searches and guides
      <select value={index} onChange={event => {
        const id = event.currentTarget.value;
        select({ roster, id });
        if (id) setVisited(previous => ({ roster, ids: [...new Set([...(previous?.roster === roster ? previous.ids : []), id])] }));
      }}>
        <option value="">Choose a folder</option>
        {members.map(member => <option key={member.id} value={member.id}>{member.name}</option>)}
      </select>
    </label>
    {visited?.roster === roster && surface.session?.kind === 'browser' && surface.session.space === project.id &&
      visited.ids.filter(id => members.some(row => row.id === id)).map(id => <div key={roster + '/' + id} hidden={index !== id}>
        <Recipes active={active && index === id} importRequest={importRequest} add={add} project={project} index={id} query={query} allowTransfer={allowTransfer}/>
      </div>)}
  </section>;
}

function Recipes({ project, index, query, allowTransfer, add, active, importRequest }:  {
  project: KnownSpace; index: string; query: string; allowTransfer: boolean; active: boolean; add?: AddPassage; importRequest: number;
}) {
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
  const [guideTitle, setGuideTitle] = useState('');
  const [searchInput, setSearchInput] = useState(query);
  const [searchFolder, setSearchFolder] = useState('');
  const [omitFolder, setOmitFolder] = useState('');
  const [plan, setPlan] = useState<Record<string, unknown>>();
  const [guideOutcome, setGuideOutcome] = useState<GuideOutcome & { source: 'preview' | 'saved' }>();
  const [preview, setPreview] = useState<WorkbenchExportPage>();
  const [receipt, setReceipt] = useState<WorkbenchExportPage>();
  const [records, setRecords] = useState<{ address: RecordAddress; title: string }[]>([]);
  const [selected, select] = useState<{ address: RecordAddress; title: string; inputs: Record<string, unknown> }>();
  const [results, setResults] = useState<{ rows: EvidenceRow[]; citations: SearchCitation[] }>();
  const [listed, setListed] = useState(false);
  const [cursor, setCursor] = useState<string>();
  const [review, setReview] = useState<{ address: RecordAddress; snapshot: string; title: string }>();
  const [transfer, setTransfer] = useState<{ bundle: string; review: string; filename: string; classes: (typeof classes)[number][];
    items: string[]; omissions: { title: string; citations: number[] }[]; hasNew: boolean }>();
  const [transferClasses, setTransferClasses] = useState<ReadonlyArray<(typeof classes)[number]>>(classes);
  const [imported, setImported] = useState<{
    title: string; class: unknown; inputs: Record<string, unknown>; outcome: string;
  }[]>([]);
  const [loading, setLoading] = useState(false);
  const [notice, setNotice] = useState<string | { recordingOff: string }>('');
  const [problem, setProblem] = useState('');
  const busy = useRef(false);
  const savedGroup = useRef<HTMLDetailsElement>(null);
  useLayoutEffect(() => {
    if (importRequest && active && savedGroup.current) savedGroup.current.open = true;
  }, [importRequest, active]);
  const visibility = useRef(0);
  const [unknownWrite, setUnknownWrite] = useState<{ name: string; check: () => Promise<void> }>();
  const lastSave = useRef<{ content: string; id: string }>();
  useLayoutEffect(() => { visibility.current++; }, [active]);
  function checkReading(epoch: number) {
    check();
    if (epoch !== visibility.current) throw Error('The recipe view changed.');
  }

  const current = () => lifetime.current.live && lifetime.current.session === currentSession();
  function check() {
    if (!current()) throw Error('The project view has changed.');
  }

  async function act(run: () => Promise<void>) {
    if (busy.current || !current() || !active) return;
    const epoch = visibility.current;
    busy.current = true;
    setLoading(true);
    setProblem('');
    setNotice('');
    try { await run(); }
    catch (error) { if (current() && epoch === visibility.current) setProblem(workbenchReadProblem(error, 'reading saved searches and workflow guides')); }
    finally { busy.current = false; if (current()) setLoading(false); }
  }

  async function read(tool: string, arguments_: Record<string, unknown>) {
    const epoch = visibility.current;
    check();
    const selection = projectSelection(project, [index]);
    const admitted = fields(browserResult(await callProject(project.id, 'workbench.scope', selection)));
    checkReading(epoch);
    const authority = fields(admitted.selection);
    const scope = captureRecipeWindow({ scope_identity: authority.scope_identity, window_scope_selection: selection });
    const roots = project.members.find(member => member.id === index)?.roots.map(root => root.id) ?? [];
    if (!scope || authority.owner !== 'admin' || authority.catalog_revision !== scope.revision
        || !Array.isArray(admitted.index_ids) || admitted.index_ids.length !== 1 || admitted.index_ids[0] !== index
        || !Array.isArray(admitted.project_ids) || admitted.project_ids.length !== 1 || admitted.project_ids[0] !== project.id
        || !roots.length) throw Error('The service did not grant this recipe selection.');
    const request = { selection, method: body.searchCall(tool, arguments_, 'full') };
    const result = await callProject(project.id, 'search.call', request);
    checkReading(epoch);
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

  async function mutate(request: RecipeMutation, readingEpoch?: number) {
    if (readingEpoch === undefined) check();
    else checkReading(readingEpoch);
    const input = { selection: projectSelection(project, [index]), request };
    const result = await callProject(project.id, 'workbench.record.recipe', input);
    if (readingEpoch === undefined) check();
    else checkReading(readingEpoch);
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

  async function save(request: Extract<RecipeMutation, { operation: 'save_query' | 'save_read_plan' }>) {
    if (unknownWrite) return;
    const content = JSON.stringify([request.operation, request.recipe]);
    if (lastSave.current?.content !== content) lastSave.current = { content, id: request.id };
    const address: RecordAddress = { indexId: index,
      ref: { class: request.operation === 'save_query' ? 'saved_query' : 'reusable_read_plan', id: lastSave.current.id } };
    try {
      const result = await mutate({ ...request, id: address.ref.id });
      if (result.status === 'recording_off') {
        lastSave.current = undefined;
        setNotice({ recordingOff: 'Recording is off for this saved item.' });
        return;
      }
      if (result.status !== 'saved' || result.id !== address.ref.id) throw Error('The save was not confirmed.');
      lastSave.current = undefined;
      setNotice('Saved ' + request.recipe.title.trim() + '.');
      if (active) await list();
    } catch {
      if (!current() || !lastSave.current) { if (current()) setNotice('Saved. Reload the saved list to see it.'); return; }
      setUnknownWrite({ name: 'save', async check() {
        const item = await readRecordBody(project, address);
        if (!current()) return;
        if (item) {
          lastSave.current = undefined;
          setNotice('The saved item is in Records.');
        } else setNotice('The item was not found in Records. You can try saving again.');
        setUnknownWrite(undefined);
      } });
    }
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
    const epoch = visibility.current;
    select(undefined);
    setResults(undefined);
    setReview(undefined);
    if (address.indexId !== index) throw Error('The saved recipe is outside this index.');
    const saved = await readRecordBody(project, address, page => {
      checkReading(epoch);
      serializeRecipeResponse(page);
      setReceipt(page);
    });
    checkReading(epoch);
    const inputs = fields(saved?.recipe).inputs;
    if (!inputs) throw Error('This record has no retained inputs.');
    select({ address, title: name, inputs: fields(inputs) });
    if (address.ref.class === 'reusable_read_plan') await prepare(prepareReusable(inputs as ReusableReadPlanInputs));
  }

  async function runSearch(inputs: Record<string, unknown>) {
    const { payload } = await read('airk_search', inputs);
    setResults({ rows: projectEvidenceRows(payload, () => folderName, index), citations: recipeCitations(payload, project, index) });
  }

  async function exportRecord(address: RecordAddress) {
    const epoch = visibility.current;
    const preview = await mutate({ operation: 'preview_removal', ...address.ref }, epoch);
    const snapshot = fields(preview.preview).snapshot;
    if (typeof snapshot !== 'string') throw Error('The saved recipe is unavailable.');
    const result = await mutate({ operation: 'export_record', ...address.ref, expected_snapshot: snapshot }, epoch);
    checkReading(epoch);
    download(result, 'airk-saved-search-or-guide');
  }

  function download(result: Record<string, unknown>, fileName: string) {
    if (typeof result.bundle !== 'string') throw Error('The service did not return a transfer bundle.');
    const url = URL.createObjectURL(new Blob([result.bundle], { type: 'application/json' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = fileName + '.json';
    link.click();
    setNotice('Download started: ' + link.download + '.');
    window.setTimeout(() => URL.revokeObjectURL(url), 0);
  }

  async function previewImport(file: File) {
    setTransfer(undefined);
    setImported([]);
    if (file.size > 60 * 1024) throw Error('Recipe bundle exceeds the browser upload budget.');
    const epoch = visibility.current;
    const bundle = await file.text();
    checkReading(epoch);
    await reviewBundle(bundle, file.name, transferClasses);
  }

  async function reviewBundle(bundle: string, filename: string, wanted: readonly (typeof classes)[number][]) {
    const epoch = visibility.current;
    const contents = fields(JSON.parse(bundle));
    const bundleItems = array(contents.items).map(fields);
    const offered = array(fields(contents.manifest).classes);
    const selected = wanted.filter(kind => offered.includes(kind));
    if (!selected.length) throw Error('The bundle contains none of the selected recipe classes.');
    const result = await mutate({ operation: 'preview_bundle', bundle, classes: selected });
    checkReading(epoch);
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
    setTransfer({ bundle, review: result.review, filename, classes: selected, items, omissions,
      hasNew: array(plan.items).some(value => fields(value).outcome === 'imported') });
  }

  async function importBundle(review: NonNullable<typeof transfer>) {
    if (unknownWrite) return;
    setTransfer(undefined);
    let result: Record<string, unknown>;
    try {
      result = await mutate({ operation: 'apply_bundle', bundle: review.bundle, review: review.review });
      if (result.status !== 'applied' || !Array.isArray(fields(result.result).items)) throw Error('The import was not confirmed.');
    } catch {
      if (current()) setUnknownWrite({ name: 'import', async check() {
        await reviewBundle(review.bundle, review.filename, review.classes);
        setUnknownWrite(undefined);
        setNotice('AIRK checked this bundle again. Review which items are already imported and which can still be imported.');
      } });
      return;
    }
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

  function sources(payload: Record<string, unknown>) {
    const citations = recipeCitations(payload, project, index);
    return citations.map(source => <li key={source.key}><RecipeSource project={project} source={source} add={add} active={active}/></li>);
  }

  function searchResults() {
    if (!results) return;
    return <section aria-label="Saved search results">
      {results.rows.length ? <ul>{results.rows.map((row, position) => <li key={position}><strong>{row.title}</strong> {row.location}
        {row.text && <p>{row.text}</p>}{row.problem && <p>{row.problem.message} {row.problem.nextStep}</p>}</li>)}</ul>
        : <p>No matching passages returned.</p>}
      {results.citations.length > 0 && <ul aria-label="Sources">{results.citations.map(source =>
        <li key={source.key}><RecipeSource project={project} source={source} add={add} active={active}/></li>)}</ul>}
    </section>;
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
          {guideOutcome?.source === 'preview' && <WorkbenchGuideOutcome {...guideOutcome} folder={folderName} sources={sources} />}
          <label>Workflow guide name<input value={guideTitle} maxLength={256} onInput={event => setGuideTitle(event.currentTarget.value)} /></label>
          <button type="button" disabled={!guideTitle.trim() || !!unknownWrite} onClick={() => void act(async () => {
            const inputs = portablePlanInputs(plan);
            await save({ operation: 'save_read_plan', id: id(), recipe: { title: guideTitle, capture: 'full_text', inputs } });
          })}>Save workflow guide</button>
        </section>}
      </fieldset>
    </details>
    <details ref={savedGroup}>
      <summary>Saved searches and guides</summary>
      <fieldset disabled={loading}>
        <div class="wb-recipe-fields"><label>Record name<input value={title} maxLength={256} onInput={event => setTitle(event.currentTarget.value)} /></label>
        <label>Search query<input value={searchInput} onInput={event => setSearchInput(event.currentTarget.value)} /></label>
        <label>Search within folder<input value={searchFolder} onInput={event => setSearchFolder(event.currentTarget.value)} /></label>
        <label>Skip folder<input value={omitFolder} onInput={event => setOmitFolder(event.currentTarget.value)} /></label></div>
        <button type="button" disabled={!query.trim()} onClick={() => setSearchInput(query)}>Use current search text</button>
        <button type="button" disabled={!title.trim() || !searchInput.trim() || !!unknownWrite} onClick={() => void act(async () => {
          const inputs: SavedQueryInputs = { query: searchInput.trim(),
            path_prefix: searchFolder.trim(), ...(omitFolder.trim() && { exclude_path_prefix: omitFolder.trim() }) };
          if (new TextEncoder().encode(JSON.stringify(inputs)).length > 24 * 1024) throw Error('Shorten the search query or folder filters.');
          await save({ operation: 'save_query', id: id(), recipe: { title, capture: 'full_text', inputs } });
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

            </> : planFacts && <><ol>{planFacts.steps.map((step, position) => <li key={position}>{step}</li>)}</ol>
              <button type="button" onClick={() => plan && void act(() => runGuide(plan, 'saved'))}>Run reviewed guide</button>
              {guideOutcome?.source === 'saved' && <WorkbenchGuideOutcome {...guideOutcome} folder={folderName} sources={sources} />}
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
            const epoch = visibility.current;
            const result = await mutate({ operation: 'export_classes', classes: [...transferClasses] }, epoch);
            checkReading(epoch);
            download(result, 'airk-recipe-classes');
          })}>Export selected types</button>
        </fieldset>
        <p>Import accepts saved searches and workflow guides in JSON files up to 60 KiB.</p>
        <label>Import saved searches and workflow guides<input type="file" accept=".json,application/json" disabled={!transferClasses.length || !!unknownWrite} onChange={event => {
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
          {transfer.hasNew && <button type="button" disabled={!!unknownWrite}
            onClick={() => void act(() => importBundle(transfer))}>Import reviewed items</button>}
          <button type="button" onClick={() => setTransfer(undefined)}>Cancel</button>
        </section>}
        {imported.length > 0 && <ul aria-label="Import outcomes">{imported.map((item, offset) => <li key={offset}>
          {item.title} · {importLabels[item.outcome] ?? 'Import status unavailable'}
          {(item.outcome === 'imported' || item.outcome === 'already_imported') && Object.keys(item.inputs).length > 0
            && (item.class === 'saved_query' || item.class === 'reusable_read_plan')
            && <button type="button" onClick={() => void act(async () => {
              if (item.class === 'saved_query') await runSearch(item.inputs);
              else {
                await prepare(prepareReusable(item.inputs as unknown as ReusableReadPlanInputs));
                setNotice('Guide ready to review. Open Workflow guide to see its steps.');
              }
            })}>{item.class === 'saved_query' ? 'Run saved search' : 'Review workflow guide'}</button>}
        </li>)}</ul>}</>}
        {!allowTransfer && <p>To import, open Local records from the Workbench navigation.</p>}
        {cursor && <button type="button" onClick={() => void act(() => list(cursor))}>More saved recipes</button>}
        {review && <div role="group" aria-label="Review recipe removal">
          <p>Remove {review.title}?</p>
          <button type="button" disabled={!!unknownWrite} onClick={() => void act(async () => {
            setReview(undefined);
            try {
              const result = await mutate({ operation: 'remove', ...review.address.ref, expected_snapshot: review.snapshot });
              if (result.status !== 'removed' && result.status !== 'missing') throw Error('Removal was not confirmed.');
              setRecords(prev => prev.filter(item => item.address.ref.id !== review.address.ref.id));
              select(undefined);
              setNotice(result.status === 'removed' ? 'Saved item removed.' : 'The saved item is already unavailable.');
            } catch {
              if (current()) setUnknownWrite({ name: 'removal', async check() {
                const item = await readRecordBody(project, review.address);
                if (!current()) return;
                if (item) setNotice('The saved item is still available. Review removal again before trying.');
                else {
                  setRecords(prev => prev.filter(item => item.address.ref.id !== review.address.ref.id));
                  select(undefined);
                  setNotice('The saved item is no longer available.');
                }
                setUnknownWrite(undefined);
              } });
            }
          })}>Remove saved recipe</button>
          <button type="button" onClick={() => setReview(undefined)}>Keep recipe</button>
        </div>}
      </fieldset>
    </details>
    {searchResults()}
    {unknownWrite && <section aria-label="Check saved records">
      <p role="status">AIRK could not confirm the {unknownWrite.name}. Check saved records before trying again.</p>
      <button type="button" disabled={loading} onClick={() => void act(unknownWrite.check)}>Check saved records</button>
    </section>}
    {problem && <p role="alert">{problem}</p>}
    {notice && <p role="status">{typeof notice === 'string' ? notice : <>{notice.recordingOff}{' '}
      <a href={RECORD_SETTINGS} target="_blank" rel="noopener">Record settings</a></>}</p>}
    {receipt && <>
      {workbenchPresentation.TechnicalDetails({ value: preview && preview !== receipt ? [preview, receipt] : [receipt], filename: 'airk-saved-search-or-guide.json' })}
      <WorkbenchExportControls project={project.id} kind="evidence" pages={preview && preview !== receipt ? [preview, receipt] : [receipt]} />
    </>}
  </>;
}
