// SPDX-License-Identifier: Apache-2.0
// Guided presentation over existing I3 catalog, scope and canonical read owners.
import {completeEvidenceMarkdown as completeSearchMarkdown} from './evidenceExports';
import {EvidenceToolsScreen} from './EvidenceToolsScreen';
import {GUIDED_EVIDENCE_ROUTES} from './guidedEvidence';
import type {BrowserEvidenceRoute} from './browserEvidenceRoutes';
import {BrowserReviewScreen,isBrowserReviewRoute} from './ReviewScreen';
import {PageVisible} from './pageVisibility';
import {guardWorkflowCapture} from './workflowLifetime';
import type { JSX } from 'preact';
import type { WorkbenchSearchScoring } from '../../contracts-gen/i3';
import { useContext, useEffect, useRef, useState } from 'preact/hooks';
import { call, type CallResult } from './api';
import { body, isCatalogId, isDigest, isIncarnation, OPS, type CatalogKind, type Operation } from './operations';
import { itemOf, type Item, type CatalogHeader } from './catalogRequests';
import { Field, Panel, Text, type CallState } from './render';
import { currentSession, onSessionChange } from './session';
import { ConcurrencyNote, useQueryConcurrency } from './concurrencyNote';
import { concurrencyNote } from './scopeConcurrency';
import manifest from '../../ui/generated/help-manifest.json';
import { h } from 'preact';
import { hasMembershipReadScope } from '../../vscode/src/indexingCatalog';
import { createBrowserNativeMetadataCodec } from '../../ui/src/nativeMetadataCodec';
import { createNameResolver, type NameResolver } from '../../ui/src/nameResolver';
import { presentError } from '../../ui/src/errorCatalog';
import { presentationComponents } from '../../ui/src/presentation';
import { searchMemberCoverage, searchMemberSummary } from '../../ui/src/workbench/search';
import { combinedRows, locationLabel, orderSearchHits, scoredPassageNote, scoredSearch, scoringMessage, SEARCH_SCORING_META } from '../../vscode/src/explorerSearch';

type Rec = Record<string, unknown>;
const rec = (value: unknown): Rec => value !== null && typeof value === 'object' && !Array.isArray(value) ? value as Rec : {};
const label = (value: unknown): string => typeof value === 'string' ? value : '';
const catalogNames = (items: Item[]) => createNameResolver(items.flatMap(item =>
  item.kind === 'index' || item.kind === 'project'
    ? [{ kind: item.kind === 'index' ? 'index' : 'set', id: label(item.value.id), name: label(item.value.name),
        folder: label(rec(item.value.backing).root) }]
    : []));
const names = (items: Item[], ids: string[]) => {
  const resolved = catalogNames(items);
  return ids.map(id => resolved.resolve(isCatalogId('idx_', id) ? 'index' : 'set', id).label);
};
const ok = (result: CallResult): Rec | null => result.kind === 'ok' ? rec(result.envelope.result) : null;
export function searchBody(value: unknown): Rec {
  const outer = rec(value), result = outer.status === 'tool_result' ? rec(outer.result) : outer;
  if (Object.keys(rec(result.structuredContent)).length) return rec(result.structuredContent);
  const content = Array.isArray(result.content) ? result.content.map(rec) : [];
  const text = content.find(part => part.type === 'text' && typeof part.text === 'string');
  if (text) { try { return rec(JSON.parse(String(text.text))); } catch { /* Full original result is retained below. */ } }
  return result;
}
// Serializes only this existing session-scoped grant operation across page remounts.
// A retired pending selection must settle before a replacement can be sent.
const scopeQueues = new WeakMap<object, Promise<CallResult | null>>();
/** Exact owning canonical scope locations, never a scan of arbitrary evidence. */
export interface ReturnedScopeBinding {scopeIdentity:string;catalogRevision:number;indexIds:readonly string[];projectIds:readonly string[]}
const nativeIds = (value:unknown,prefix:'idx_'|'prj_'):value is string[] => Array.isArray(value)&&value.length>0&&value.length<=32&&value.every(id=>typeof id==='string'&&isCatalogId(prefix,id))&&new Set(value).size===value.length;
export const sameIds=(left:unknown,right:readonly string[],prefix:'idx_'|'prj_')=>nativeIds(left,prefix)&&left.length===right.length&&left.every(id=>right.includes(id));
export function returnedSearchScopeMatches(original: unknown, expected: ReturnedScopeBinding, restored=false): boolean {
  if (!isDigest(expected.scopeIdentity)||!Number.isSafeInteger(expected.catalogRevision)||!nativeIds([...expected.indexIds],'idx_')||!nativeIds([...expected.projectIds],'prj_')) return false;
  const sourceMatches=(value:unknown)=>{const source=rec(value);return source.owner==='admin'&&source.scope_identity===expected.scopeIdentity&&source.catalog_revision===expected.catalogRevision;};
  const observationMatches=(value:unknown,ids:readonly string[])=>{const observation=rec(value);return sourceMatches(observation.selection)&&Array.isArray(observation.members)&&sameIds(observation.members.map(member=>rec(member).index_id),ids,'idx_');};
  const value=searchBody(original);
  if(value.schema!=='airk.combined-read/1')return observationMatches(value.scope_observation,expected.indexIds);
  const selected=rec(value.selection),vector=rec(value.publication_vector);
  // SelectedScopeObservation.selection is the A2 source; vector.authority is
  // the distinct native combined-selection-authority digest, never that selection.
  if(!sourceMatches(selected.selection)
    ||!sameIds(selected.index_ids,expected.indexIds,'idx_')||!sameIds(selected.project_ids,expected.projectIds,'prj_')
    ||!Array.isArray(value.members)||!sameIds(value.members.map(member=>rec(member).index_id),expected.indexIds,'idx_')
    ||!isDigest(label(vector.authority))||!Array.isArray(vector.members)||!sameIds(vector.members.map(member=>rec(member).index_id),expected.indexIds,'idx_'))return false;
  if(Object.hasOwn(value,'scope_observation')&&!observationMatches(value.scope_observation,expected.indexIds))return false;
  return value.members.every(raw=>{const member=rec(raw),body=searchBody(member.result);
    if(Object.hasOwn(body,'scope_observation'))return observationMatches(body.scope_observation,[String(member.index_id)]);
    return !restored||member.outcome!=='complete'||member.is_error===true;
  });
}
export interface ScopedReadObservation {raw:Rec;logical:Rec;request:unknown;scopeIdentity:string}
export interface ScopedReadCapture {readonly indexIds:readonly string[];readonly backingBinding?:string;checkCurrent():void;read(tool:string,args:Rec):Promise<ScopedReadObservation>}
/** Presentation state only; it never grants authority or retries a read. */
export function createSearchWorkspace(deps: { run(operation: Operation, request: unknown): Promise<CallResult>; session(): unknown; changed(): void; materialize(raw: Rec, checkCurrent: () => void): Promise<Rec> }) {
  let epoch = 0, disposed = false, loading = false, applying = false, sessionOwner = deps.session();
  let header: CatalogHeader | null = null, items: Item[] = [], projects: string[] = [], indexes: string[] = [];
  let applied: { epoch: number; session: unknown; title: string; request: unknown; scopeIdentity: string; indexIds:readonly string[] } | null = null;
  let verifiedScope = false, logicalBody: Rec | null = null, metadataError: string | null = null;
  let requestBinding: ReturnedScopeBinding | null = null;
  let originalRequest: { tool: string; arguments: Rec; scope: string; scopeIdentity: string } | null = null;
  let problem: string | null = null, catalog: CallState = { phase: 'idle' }, scope: CallState = { phase: 'idle' }, result: CallState = { phase: 'idle' };
  const live = (generation: number, session: unknown) => !disposed && epoch === generation && session === deps.session();
  const notify = () => { if (!disposed) deps.changed(); };
  const run = async (operation: Operation, request: unknown): Promise<CallResult> => {
    try { return await deps.run(operation, request); } catch (error) { return { kind: 'transport', status: null, message: error instanceof Error ? error.message : String(error) }; }
  };
  const invalidate = () => { epoch++; applied = null; originalRequest = null; requestBinding = null; verifiedScope = false; logicalBody = null; metadataError = null; result = { phase: 'idle' }; };
  const synchronize = () => { if (sessionOwner !== deps.session()) { sessionOwner = deps.session(); invalidate(); header = null; items = []; loading = applying = false; scope = { phase: 'idle' }; problem = 'Session changed. Reload sources before applying a scope.'; } };
  const selection = () => {
    if (!header || loading || problem || !projects.length || projects.some(id => !items.some(item => item.kind === 'project' && item.value.id === id))) return null;
    const eligible = items.filter(item => item.kind === 'membership' && projects.includes(label(item.value.project_id))
      && hasMembershipReadScope(item.value.scope)).map(item => label(item.value.index_id));
    if (!eligible.length || indexes.some(id => !eligible.includes(id)) || projects.length > 32 || indexes.length > 32) return null;
    const chosen = indexes.length ? indexes : [...new Set(eligible)];
    if (chosen.length > 32 || chosen.some(id => !items.some(item => item.kind === 'index' && item.value.id === id && item.value.tombstone !== true))) return null;
    return { request: body.searchSelectScope(header.namespace, header.revision, [...chosen], [...projects]), chosen };
  };
  return {
    view: () => { synchronize(); return ({ loading, applying, header, items, projects, indexes, problem, catalog, scope, result, originalRequest, requestBinding, verifiedScope, logicalBody, metadataError,
      applied: applied && applied.epoch === epoch && applied.session === deps.session() ? applied : null, canApply: selection() !== null && !applying }); },
    choose(nextProjects: string[], nextIndexes: string[] = []) { synchronize(); invalidate(); projects = [...new Set(nextProjects)]; indexes = [...new Set(nextIndexes)]; notify(); },
    async reload() {
      synchronize(); if (applying) return; invalidate(); const generation = epoch, session = deps.session(); loading = true; header = null; items = []; problem = null; notify();
      const accepted: Item[] = []; let pinned: CatalogHeader | null = null;
      try {
        for (const kind of ['indexes', 'projects', 'memberships'] as CatalogKind[]) {
          let after: unknown = null; const cursors = new Set<string>();
          for (let pageNumber = 0; ; pageNumber++) {
            if (pageNumber >= 128) throw new Error('Catalog listing is incomplete. Narrow the library before selecting a scope.');
            const reply = await run(OPS.catalogPage, body.catalogPage(kind, {}, after, pinned?.revision ?? null));
            if (!live(generation, session)) return;
            catalog = { phase: 'done', operation: OPS.catalogPage, result: reply, at: Date.now() };
            if (reply.kind === 'failed' && reply.envelope.error.code === 'catalog_revision_changed') {
              throw new Error('The index library changed while loading. Reload sources before applying a scope.');
            }
            const value = ok(reply), page = rec(value?.page);
            if (!value || !isIncarnation(label(page.namespace)) || !Number.isSafeInteger(page.revision) || !Array.isArray(page.items)) throw new Error('The catalog could not be read completely. Inspect the native result and reload.');
            if (pinned && (pinned.namespace !== page.namespace || pinned.revision !== page.revision)) throw new Error('Catalog changed while listing. Reload before selecting sources.');
            pinned = { namespace: String(page.namespace), revision: Number(page.revision) };
            for (const raw of page.items) { const item = itemOf(raw), expected = kind === 'indexes' ? 'index' : kind === 'projects' ? 'project' : 'membership'; if (!item || item.kind !== expected) throw new Error('The catalog returned an unexpected item. Reload.');
              if (item.kind !== 'membership' && (!isCatalogId(item.kind === 'index' ? 'idx_' : 'prj_', label(item.value.id)) || accepted.some(prior => prior.kind === item.kind && prior.value.id === item.value.id))) throw new Error('Duplicate or malformed catalog identity. Reload.');
              accepted.push(item); }
            if (page.continuation === null) break;
            if (page.continuation === undefined) throw new Error('Catalog continuation is missing. No partial scope was selected.');
            const cursor = JSON.stringify(page.continuation); if (cursors.has(cursor)) throw new Error('Catalog continuation repeated. No partial scope was selected.');
            cursors.add(cursor); after = page.continuation;
          }
        }
        if (live(generation, session)) { header = pinned; items = accepted; projects = projects.filter(id => accepted.some(item => item.kind === 'project' && item.value.id === id)); indexes = []; }
      } catch (error) { if (live(generation, session)) problem = error instanceof Error ? error.message : String(error); }
      finally { if (live(generation, session)) { loading = false; notify(); } }
    },
    async apply() {
      synchronize(); const chosen = selection(); if (!chosen || applying) return;
      invalidate(); const generation = epoch, session = deps.session(); applying = true; scope = { phase: 'pending', operation: OPS.searchSelectScope }; notify();
      const prior = session !== null && typeof session === 'object' ? scopeQueues.get(session) : undefined;
      const submitted = (prior ?? Promise.resolve()).then(() => live(generation, session) ? run(OPS.searchSelectScope, chosen.request) : null);
      if (session !== null && typeof session === 'object') scopeQueues.set(session, submitted);
      const reply = await submitted;
      if (session !== null && typeof session === 'object' && scopeQueues.get(session) === submitted) scopeQueues.delete(session);
      if (reply === null) { applying = false; notify(); return; }
      if (!live(generation, session)) { applying = false; notify(); return; }
      scope = { phase: 'done', operation: OPS.searchSelectScope, result: reply, at: Date.now() }; applying = false;
      const value = ok(reply);
      if (value?.status === 'admin_scope_granted' && isDigest(label(value.scope_identity)) && value.catalog_revision === header?.revision) {
        const setNames = names(items.filter(item => item.kind === 'project'), projects), indexNames = names(items.filter(item => item.kind === 'index'), chosen.chosen);
        applied = { epoch, session, title: `${setNames.join(', ')} · ${indexNames.join(', ')}`, request: chosen.request, scopeIdentity: String(value.scope_identity), indexIds:Object.freeze([...chosen.chosen]) };
      }
      notify();
    },
    captureReads():ScopedReadCapture {
      synchronize();const authority=applied,generation=epoch,session=deps.session();
      if(!authority||authority.epoch!==epoch||authority.session!==session||loading||applying)throw Error('Apply named sources before starting this workflow.');
      const checkCurrent=()=>{if(!live(generation,session)||applied!==authority)throw Error('The captured management scope changed; no further workflow read was sent.');};
      const definitions=authority.indexIds.length===1?items.filter(item=>item.kind==='index'&&item.value.id===authority.indexIds[0]):[];
      const binding=definitions.length===1?rec(definitions[0].value.backing).binding:undefined;
      const backingBinding=typeof binding==='string'&&isDigest(binding)?binding:undefined;
      return {indexIds:authority.indexIds,...(backingBinding?{backingBinding}:{}),checkCurrent,read:async(tool,args)=>{checkCurrent();const result=await this.execute(tool,args,'full');checkCurrent();if(!result)throw Error('The native read was not verified for the captured scope. Complete native failure remains available.');return result;}};
    },
    async execute(tool: string, args: Rec, responseMode: 'terse' | 'full'):Promise<ScopedReadObservation|undefined> {
      synchronize(); if (result.phase === 'pending' || !applied || applied.epoch !== epoch || applied.session !== deps.session() || applying || loading) return;
      const generation = epoch, session = deps.session();
      const granted=rec(rec(applied.request).admin_scope_grant).selection,base=rec(granted),baseProjects=base.project_ids;
      const requestedProjects=Object.hasOwn(args,'project_ids')?args.project_ids:baseProjects;
      // Native read_selection_snapshot prunes projects against ORIGINAL grant
      // indexes before applying a read's narrower index_ids, using this same
      // frozen complete catalog. It never expands an absent membership.
      const effectiveProjects=nativeIds(requestedProjects,'prj_')?requestedProjects.filter(project=>items.some(item=>item.kind==='membership'&&item.value.project_id===project&&applied!.indexIds.includes(String(item.value.index_id))&&hasMembershipReadScope(item.value.scope))):[];
      const permitted=Object.hasOwn(args,'project_ids')?applied.indexIds.filter(index=>items.some(item=>item.kind==='membership'&&item.value.index_id===index&&effectiveProjects.includes(String(item.value.project_id))&&hasMembershipReadScope(item.value.scope))):[...applied.indexIds];
      const requestedIndexes=Object.hasOwn(args,'index_ids')?args.index_ids:permitted;
      const binding:ReturnedScopeBinding|null=nativeIds(requestedProjects,'prj_')&&nativeIds(baseProjects,'prj_')&&requestedProjects.every(id=>baseProjects.includes(id))
        &&nativeIds(effectiveProjects,'prj_')&&nativeIds(requestedIndexes,'idx_')&&requestedIndexes.every(id=>permitted.includes(id))
        &&(!Object.hasOwn(args,'index_ids')||Object.hasOwn(args,'project_ids'))
        ?{scopeIdentity:applied.scopeIdentity,catalogRevision:Number(base.expected_catalog_revision),indexIds:[...requestedIndexes],projectIds:[...effectiveProjects]}:null;
      originalRequest = { tool, arguments: structuredClone(args), scope: applied.title, scopeIdentity: applied.scopeIdentity }; requestBinding = binding; verifiedScope = false; result = { phase: 'pending', operation: OPS.searchCall }; notify();
      const reply = await run(OPS.searchCall, body.searchCall(tool, structuredClone(args), responseMode));
      if (!live(generation, session)) return;
      let matched = reply.kind === 'ok' && binding!==null && returnedSearchScopeMatches(reply.envelope.result, binding);
      let restored: Rec | null = null, failure: string | null = null;
      if (matched && reply.kind === 'ok') {
        const checkCurrent = () => { if (!live(generation, session)) throw new Error('Search selection changed while restoring native metadata.'); };
        try { restored = await deps.materialize(searchBody(reply.envelope.result), checkCurrent);checkCurrent();if(!returnedSearchScopeMatches(restored,binding!,true)){matched=false;throw Error('Native member scope differs from the accepted grant.');} }
        catch { restored=null;failure = 'Native metadata could not be restored. The complete original response remains available; no reference or citation was guessed.'; }
      }
      if (!live(generation, session)) return;
      result = { phase: 'done', operation: OPS.searchCall, result: reply, at: Date.now() };
      verifiedScope = matched; logicalBody = restored; metadataError = failure;
      if (!verifiedScope) applied = null;
      notify();
      if(matched&&restored&&reply.kind==='ok')return {raw:structuredClone(rec(reply.envelope.result)),logical:restored,request:structuredClone(originalRequest),scopeIdentity:originalRequest!.scopeIdentity};
    },
    dispose() { disposed = true; epoch++; applied = null; },
  };
}
export function guidedArguments(text: string, retrieval: string, path: string, limit: number | undefined, advanced: Rec): Rec {
  return { ...advanced, query: text, ...(retrieval ? { mode: retrieval } : {}),
    ...(limit === undefined ? {} : { limit }), ...(path ? { path_prefix: path } : {}) };
}
export {completeEvidenceMarkdown as completeSearchMarkdown} from './evidenceExports';

/** The native schema of an operation, by its native or operation spelling. */
function nativeDefinition(tool: string) {
  const native = tool.startsWith('airk_') ? tool : `airk_${tool}`;
  return manifest.nativeTools.find(item => item.name === native);
}

export function returnedSearchCursor(original: unknown, tool: string): string | null {
  const definition = nativeDefinition(tool);
  if (!definition || !Object.hasOwn(rec(rec(definition.inputSchema).properties), 'cursor')) return null;
  const body = searchBody(original);
  for (const cursor of [body.cursor, rec(body.page).cursor, rec(body.content).cursor, rec(rec(body.content).page).cursor]) if (typeof cursor === 'string' && cursor.length > 0) return cursor;
  return null;
}
function downloadText(name: string, text: string, type: string) {
  const url = URL.createObjectURL(new Blob([text], { type })), anchor = document.createElement('a');
  anchor.href = url; anchor.download = name; anchor.rel = 'noopener noreferrer'; anchor.click(); window.setTimeout(() => URL.revokeObjectURL(url), 0);
}
let browserMetadata: ReturnType<typeof createBrowserNativeMetadataCodec> | undefined;
function metadataOwner() { return browserMetadata ??= createBrowserNativeMetadataCodec(); }
const ui = presentationComponents<JSX.Element>(h);
type SearchResultProps = {
  state: CallState;
  request: { tool: string; arguments: Rec; scope: string; scopeIdentity: string } | null;
  binding: ReturnedScopeBinding | null;
  verifiedScope: boolean;
  logicalBody: Rec | null;
  metadataError: string | null;
  names: NameResolver;
  more?(cursor: string): void;
};

function Results(props: SearchResultProps): JSX.Element {
  const retained = useRef<SearchResultProps>();
  if (props.state.phase === 'idle') retained.current = undefined;
  if (props.state.phase === 'done' && props.verifiedScope && props.logicalBody) retained.current = props;
  const previous = retained.current;
  if (props.state.phase === 'pending') return <>
    {ui.LoadingState({ message: 'Searching…' })}
    {previous && previous.request?.scopeIdentity === props.request?.scopeIdentity && <>
      <p class="muted">Showing the previous result while the search runs.</p>
      <SearchResultPage {...previous} more={undefined} />
    </>}
  </>;
  return <SearchResultPage {...props} />;
}

function SearchResultPage({ state, request, binding, verifiedScope, logicalBody, metadataError, names, more }: SearchResultProps): JSX.Element | null {
  const [notice, setNotice] = useState('');
  const [ordinaryView, setOrdinaryView] = useState<{ result: unknown; show: boolean }>();
  if (state.phase === 'idle') return ui.EmptyState({ title: 'Search the selected sources' });
  if (state.phase === 'pending') return null;
  if (state.result.kind !== 'ok') {
    const error = state.result.kind === 'failed' ? state.result.envelope.error : undefined;
    const problem = presentError({ ...error, retry_after_ms: error?.retry_after_ms ?? undefined },
      { action: 'the search', dispatch: 'read' });
    return <>
      <p role="alert">{problem.message} {problem.nextStep}</p>
      {ui.TechnicalDetails({ value: { input: request, output: state.result }, filename: 'airk-search-outcome.json' })}
    </>;
  }
  const original = state.result.envelope.result;
  const root = logicalBody ?? searchBody(original);
  const cursor = request ? returnedSearchCursor(original, request.tool) : null;
  const members = root.schema === 'airk.combined-read/1' && Array.isArray(root.members)
    ? root.members.map(rec) : [{ outcome: 'local', result: root, index_id: binding?.indexIds[0] }];
  const envelope = rec(original);
  const native = envelope.status === 'tool_result' ? rec(envelope.result) : envelope;
  const scoringRaw = rec(native._meta)[SEARCH_SCORING_META];
  const memberLabel = (member: Rec) => names.resolve('index', label(member.index_id)).label;
  const locator = (citation: Rec) => locationLabel(citation.location) ??
    (citation.start_line !== undefined ? 'lines ' + String(citation.start_line) + '–' + String(citation.end_line ?? citation.start_line) : '');
  const ordinary = ordinaryView?.result === original && ordinaryView?.show === true;
  let searchScoring: WorkbenchSearchScoring | undefined;
  let scoringError: string | undefined;
  let rated: { hit: Rec; member: Rec; position: number }[] = [];
  if (verifiedScope && logicalBody && binding && scoringRaw !== undefined) {
    try {
      searchScoring = scoredSearch(scoringRaw, root, {
        owner: 'admin', identity: binding.scopeIdentity, revision: binding.catalogRevision,
        indexes: binding.indexIds, projects: binding.projectIds,
      });
      const byIndex = new Map(members.map(member => [member.index_id, member]));
      const rows = combinedRows(root)?.map(({ row, origin }) => ({
        hit: row, member: byIndex.get(origin.index_id) ?? {},
      })) ?? (Array.isArray(root.hits) ? root.hits.map(raw => ({
        hit: rec(raw), member: { index_id: binding.indexIds[0] },
      })) : []);
      rated = rows.map((row, position) => ({ ...row, position: position + 1 }));
    } catch (failure) {
      scoringError = failure instanceof Error ? failure.message : String(failure);
    }
  }
  const markdown = () => completeSearchMarkdown(original, request);
  const copy = async (value: string) => {
    try { await navigator.clipboard.writeText(value); setNotice('Copied the selected export.'); }
    catch { setNotice('Couldn’t copy the result. Export it to save a copy.'); }
  };
  const details = {
    value: { input: request, output: state.result, receivedAt: state.at, interpreted: logicalBody, metadataError, scoringError },
    filename: 'airk-search-observation.json',
    extraActions: <>
      <button type="button" onClick={() => void copy(JSON.stringify(original, null, 2))}>Copy complete JSON</button>
      <button type="button" onClick={() => void copy(markdown())}>Copy complete Markdown</button>
      <button type="button" onClick={() => downloadText('airk-search.json', JSON.stringify(original, null, 2), 'application/json')}>Export complete JSON</button>
      <button type="button" onClick={() => downloadText('airk-search.md', markdown(), 'text/markdown')}>Export complete Markdown</button>
      {notice && <p role="status">{notice}</p>}
    </>,
  };
  const readHits = (packet: Rec) => Array.isArray(packet.hits) ? packet.hits.map(rec) : [];
  const observations = members.map(member => {
    const packet = searchBody(member.result);
    const failed = member.outcome === 'failed' || member.is_error === true || packet.error !== undefined;
    const hasMore = !failed && member.outcome !== 'unqueried' && (typeof packet.cursor === 'string' || !!cursor && members.length === 1);
    const state = searchMemberCoverage(member, packet, failed ? 'unavailable'
      : member.outcome === 'unqueried' ? 'unqueried' : 'complete', hasMore);
    const publication = rec(root.publication_vector).members;
    const indexed = Array.isArray(publication) ? publication.map(rec).find(row => row.index_id === member.index_id) : undefined;
    return { member, packet, failed, state, hasMore, summary: searchMemberSummary(memberLabel(member), member, packet, indexed,
      { state, more: hasMore, returned: readHits(packet).length, total: typeof packet.total === 'number' ? packet.total : undefined }) };
  });
  return <section aria-label="Search results">
    <h3>{verifiedScope ? 'Indexed evidence' : 'Search scope could not be confirmed'}</h3>
    {request && <p>Results for <Text value={label(request.arguments.query) || 'the selected source read'} /> · <Text value={request.scope} /></p>}
    {!verifiedScope && <p role="alert">Apply the intended sources again to search within their current scope.</p>}
    {verifiedScope && cursor && more && <button type="button" onClick={() => more(cursor)}>Load more matches</button>}
    {metadataError && <p role="alert">AIRK couldn’t restore the source details for these results. Apply the selection and search again.</p>}
    {scoringError && <p role="alert">AIRK couldn’t verify local scoring. Showing the ordinary order.</p>}
    {verifiedScope && logicalBody && (root.partial === true || root.truncated === true) && observations.every(row => row.state === 'complete' && !row.hasMore) &&
      <p role="status">Some results or folders are missing from this page.</p>}
    {verifiedScope && logicalBody && observations.length > 0 &&
      <ul aria-label="Selected member evidence">{observations.map(({ summary }, position) => <li key={position}><Text value={summary} /></li>)}</ul>}
    {searchScoring && !scoringError && <section aria-label="Passage order">
      <p role="status"><Text value={scoringMessage(searchScoring)} /></p>
      {searchScoring.state === 'scored' && <button type="button" aria-pressed={ordinary}
        onClick={() => setOrdinaryView({ result: original, show: !ordinary })}>{ordinary ? 'Show scored order' : 'Show ordinary order'}</button>}
      <ol>{orderSearchHits(rated, searchScoring, ordinary).map(({ hit, member, position }) => {
        const citation = rec(hit.citation);
        const scored = searchScoring?.state === 'scored' ? searchScoring.scored.find(row => row.ordinary_rank === position) : undefined;
        return <li key={position}>
          <h4><Text value={[label(citation.path), locator(citation)].filter(Boolean).join(' · ')} /></h4>
          <p><Text value={memberLabel(member)} /></p>
          {scored && !ordinary && <p>Rank before scoring {position}{scoredPassageNote(scored.scored_passage_tokens)}</p>}
          <pre><Text value={label(hit.text)} /></pre>
        </li>;
      })}</ol>
    </section>}
    {verifiedScope && logicalBody && observations.map(({ member, packet, failed, state }, memberNumber) => {
      const hits = readHits(packet);
      const showMatches = rated.length === 0 && hits.length > 0;
      const empty = hits.length === 0 && state === 'complete';
      if (!failed && !showMatches && !empty) return null;
      return <section key={memberNumber} aria-label={memberLabel(member)}>
        {failed && <p role="alert">{presentError(rec(packet.error), { action: 'search', target: memberLabel(member), dispatch: 'read' }).message}</p>}
        {showMatches && hits.map((hit, number) => {
          const citation = rec(hit.citation);
          return <article key={number}>
            <h5><Text value={[label(citation.path), locator(citation)].filter(Boolean).join(' · ')} /></h5>
            <pre><Text value={label(hit.text)} /></pre>
          </article>;
        })}
        {empty && <p>{Array.isArray(packet.hits) ? 'No matches in the files searched.' : 'No passages were returned.'}</p>}
      </section>;
    })}
    {ui.TechnicalDetails(details)}
  </section>;
}
export function Search(props:{guidedRoute?:BrowserEvidenceRoute}={}): JSX.Element {
  const visible=useContext(PageVisible),presentation=useRef({visible,route:props.guidedRoute,epoch:0});
  if(presentation.current.visible!==visible||presentation.current.route!==props.guidedRoute)presentation.current={visible,route:props.guidedRoute,epoch:presentation.current.epoch+1};
  const [, refresh] = useState(0), workspace = useRef<ReturnType<typeof createSearchWorkspace> | null>(null);
  if (!workspace.current) workspace.current = createSearchWorkspace({ run: call, session: currentSession, changed: () => refresh(value => value + 1), materialize: (raw, check) => metadataOwner().materializeNativeMetadata(raw, check) });
  const owner = workspace.current, view = owner.view(), concurrency = useQueryConcurrency();
  const captureFor=(route:BrowserEvidenceRoute):ScopedReadCapture=>{const epoch=presentation.current.epoch;const capture=guardWorkflowCapture(owner.captureReads(),()=>presentation.current.visible&&presentation.current.route===route&&presentation.current.epoch===epoch);capture.checkCurrent();return capture;};
  useEffect(()=>()=>{presentation.current.visible=false;presentation.current.epoch++;},[]);
  useEffect(() => {
    void owner.reload();
    const stop = onSessionChange(() => refresh(value => value + 1));
    return () => { stop(); owner.dispose(); };
  }, [owner]);
  const [query, setQuery] = useState(''), [retrieval, setRetrieval] = useState('lexical'), [path, setPath] = useState(''), [limit, setLimit] = useState('10');
  const [perFolder, setPerFolder] = useState('');
  const [verification, setVerification] = useState('');
  const [sourceChecks, setSourceChecks] = useState('');
  const [filter, setFilter] = useState('');
  const names = catalogNames(view.items);
  const advanced = {
    ...(perFolder !== '' ? { limit_per_index: Number(perFolder) } : {}),
    ...(verification ? { verification } : {}),
    ...(sourceChecks !== '' ? { verification_max_sources: Number(sourceChecks) } : {}),
  };
  const projects = view.items.filter(item => item.kind === 'project'), indexes = view.items.filter(item => item.kind === 'index');
  const allowed = view.items.filter(item => item.kind === 'membership' && view.projects.includes(label(item.value.project_id)) && hasMembershipReadScope(item.value.scope)).map(item => label(item.value.index_id));
  const scopeNote = concurrencyNote({ indexes: view.indexes.length || new Set(allowed).size, concurrency, subject: 'scope' });
  const previousSearch = view.result.phase === 'done' && view.verifiedScope && !!view.logicalBody &&
    view.originalRequest?.tool === 'search' && view.originalRequest.scopeIdentity === view.applied?.scopeIdentity;
  return <>
    <Panel title="Search your indexed sources"><p><strong>Management search scope.</strong> Sources selected here apply to this management session; editor-window and agent searches use their own scopes.</p>
      <p role="status">{view.applied ? <>Applied scope: <Text value={view.applied.title} /></> : 'Choose named sources and apply the scope before reading.'}</p>
      <details open={!view.applied}><summary>Choose sources</summary><div class="row"><Field label="Filter named index sets" value={filter} onInput={setFilter} /><button type="button" disabled={view.loading || view.applying} onClick={() => void owner.reload()}>Reload sources</button></div>
        {view.loading && ui.LoadingState({ message: 'Checking available folders…' })}{view.problem && <p role="alert"><Text value={view.problem} /></p>}
        <fieldset style={{ maxHeight: '16rem', overflowY: 'auto' }}><legend>Named index sets</legend>
        {projects.filter(item => label(item.value.name).toLocaleLowerCase().includes(filter.toLocaleLowerCase())).map(item => { const id = label(item.value.id); return <label><input type="checkbox" disabled={view.loading || view.applying} checked={view.projects.includes(id)} onChange={event => owner.choose(event.currentTarget.checked ? [...view.projects, id] : view.projects.filter(value => value !== id))} /><Text value={names.resolve('set', id).label} />{item.value.description && <span> · <Text value={label(item.value.description)} /></span>}</label>; })}</fieldset>
        {!view.loading && !view.problem && !projects.length && <p>No index sets are available. Create an index in Indexes, then reload.</p>}
        {!!view.projects.length && <fieldset><legend>Indexes in these sets</legend><p>Leave every box clear to read all enabled membership sources of the chosen sets. Checking indexes narrows that exact scope.</p>{indexes.filter(item => allowed.includes(label(item.value.id))).map(item => { const id = label(item.value.id); return <label><input type="checkbox" checked={view.indexes.includes(id)} disabled={view.loading || view.applying || item.value.tombstone === true} onChange={event => owner.choose(view.projects, event.currentTarget.checked ? [...view.indexes, id] : view.indexes.filter(value => value !== id))} /><Text value={names.resolve('index', id).label} /> · {item.value.tombstone === true ? 'retired' : item.value.source_import === 'complete' ? 'Sources registered; search readiness not yet observed' : 'Source setup is incomplete or not observed'}</label>; })}</fieldset>}
        <ConcurrencyNote text={scopeNote} /><button type="button" disabled={!view.canApply} onClick={() => void owner.apply()}>Use selected sources</button>
        {view.applying && ui.LoadingState({ message: 'Checking the selected sources…' })}
        {view.scope.phase === 'done' && view.scope.result.kind !== 'ok' && <p role="alert">AIRK couldn’t use the selected sources. Check the folder selection and try again.</p>}
        {(view.catalog.phase === 'done' || view.scope.phase === 'done') && ui.TechnicalDetails({
          value: { catalog: view.catalog, scope: view.scope, catalogClock: view.header, projects: view.projects, indexes: view.indexes },
          filename: 'airk-search-scope.json',
        })}
      </details>
      <section hidden={!!props.guidedRoute}>
        <form onSubmit={event => {
          event.preventDefault();
          if (!view.applied || !query.trim()) return;
          void owner.execute('search', guidedArguments(query, retrieval, path, limit === '' ? undefined : Number(limit), advanced), 'full');
        }}>
          <Field label="Query" wide value={query} onInput={setQuery} />
          <div class="row">
            <label class="field">Retrieval mode
              <select value={retrieval} onChange={event => setRetrieval(event.currentTarget.value)}>
                <option value="lexical">Text</option><option value="hybrid">Hybrid</option><option value="vector">Semantic</option>
                <option value="">Use default</option>
              </select>
            </label>
            <Field label="Path prefix (optional)" value={path} onInput={setPath} />
            <label class="field narrow">Result limit
              <input type="number" min={1} max={100} value={limit} onInput={event => setLimit(event.currentTarget.value)} />
            </label>
            <button type="submit" disabled={!view.applied || view.loading || view.applying || view.result.phase === 'pending' || !query.trim()}>Search</button>
          </div>
          <details><summary>Search options</summary>
            <div class="row">
              <label class="field narrow">Results per folder
                <input type="number" min={1} max={100} value={perFolder} onInput={event => setPerFolder(event.currentTarget.value)} />
              </label>
              <label class="field">Saved source checks
                <select value={verification} onChange={event => setVerification(event.currentTarget.value)}>
                  <option value="">Use current setting</option><option value="report">Report checks</option>
                  <option value="require">Require matching saved files</option><option value="off">Skip checks</option>
                </select>
              </label>
              <label class="field narrow">Files to check
                <input type="number" min={0} max={256} value={sourceChecks} onInput={event => setSourceChecks(event.currentTarget.value)} />
              </label>
            </div>
          </details>
        </form>
      </section>
      {GUIDED_EVIDENCE_ROUTES.map(route=><section hidden={props.guidedRoute!==route}><EvidenceToolsScreen route={route} scopeIdentity={view.applied?.scopeIdentity} disabled={!view.applied||view.loading||view.applying||view.result.phase==='pending'} capture={()=>captureFor(route)} active={visible&&props.guidedRoute===route}/></section>)}
      <section hidden={!isBrowserReviewRoute(props.guidedRoute)}><BrowserReviewScreen route={isBrowserReviewRoute(props.guidedRoute)?props.guidedRoute:'review/changes'} scopeIdentity={view.applied?.scopeIdentity} disabled={!view.applied||view.loading||view.applying||view.result.phase==='pending'} capture={()=>captureFor(isBrowserReviewRoute(props.guidedRoute)?props.guidedRoute:'review/changes')} active={visible&&isBrowserReviewRoute(props.guidedRoute)}/></section>
    </Panel>
    {props.guidedRoute ? previousSearch && <details><summary>Previous source read</summary><Results state={view.result} request={view.originalRequest} binding={view.requestBinding} verifiedScope={view.verifiedScope} logicalBody={view.logicalBody} metadataError={view.metadataError} names={names}/></details>:<Panel title="Results"><Results state={view.result} request={view.originalRequest} binding={view.requestBinding} verifiedScope={view.verifiedScope} logicalBody={view.logicalBody} metadataError={view.metadataError} names={names} more={cursor => { if (view.originalRequest && view.applied) void owner.execute(view.originalRequest.tool, { ...view.originalRequest.arguments, cursor }, 'full'); }} /></Panel>}
  </>;
}
