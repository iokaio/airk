// SPDX-License-Identifier: Apache-2.0
// Index library (split plan §7.3 "Index library and index sets"; U6, U97, U98).
//
// Index management lives only in these pages. Every change follows the
// service's own review: a draft or preview read (a "generate" row that answers
// a session-held `review` token), the complete review shown as text, then the
// apply as a ReviewedCall carrying that token and, for destructive catalog
// operations, the target's display name typed by the user (contracts §4.3b).
// Fragment routes (`#index-library?root=|index=|set=`) only prefill; they
// never start a call that changes anything.
import { type Item, type CatalogHeader } from './catalogRequests';
import { type JSX } from 'preact';
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { TERMS } from '../../ui/src/terms';
import { observeBrowserIndexStatus, type CallResult } from './api';
import { currentSession } from './session';
import { isCatalogId } from './operations';
import { PageVisible } from './pageVisibility';
import { indexName, text } from './catalogChange';
import { indexTarget, IndexList, useCatalogPages, useIndexStatuses, type IndexTarget } from './catalogList';
import { SetupIndex } from './addFolder';
import { IndexDetail, NoIndex, type IndexStatusTarget } from './indexPage';
import { BackLink, LoadFailure, PageHead } from './pageParts';
import { ProjectsPage, type WorkbenchEntry } from './projectsPage';

const LIBRARY = 'Indexes and sources';
const asksToAdd = (params: URLSearchParams) => params.has('root') || params.get('view') === 'add';

/** `airk open --show-index <name>` gives a name. The page works with IDs. */
function NamedIndex({ name, onFound, onBack }: { name: string; onFound(id: string): void; onBack(): void }): JSX.Element {
  const [reload, setReload] = useState(0);
  const indexes = useCatalogPages({ kind: 'indexes', all: true, reload, onRevision: () => undefined });
  const matches = indexes.items.filter(item => item.kind === 'index' && indexName(item.value) === name);
  const found = matches.find(item => item.value.tombstone !== true) ?? matches[0];
  useEffect(() => { if (found) onFound(text(found.value.id)); }, [found]);
  if (indexes.failed || indexes.problem !== null) return <><BackLink to={LIBRARY} onClick={onBack} />
    <LoadFailure what="indexes" state={indexes.state} problem={indexes.problem} retry={() => setReload(value => value + 1)} /></>;
  return indexes.settled && !found ? <NoIndex name={name} onBack={onBack} />
    : <><BackLink to={LIBRARY} onClick={onBack} /><PageHead title={name} /><p role="status">Looking for this index…</p></>;
}

// ---------------------------------------------------------------------------
// The page. One of its views is open at a time; each of the others keeps what
// the user typed and the requests that are still running.

export function IndexLibrary(props: { params: URLSearchParams; seq: number; onActivity: (job?: string) => void;
  onOpenItem?(selection?: { index?: string }): void; onSetupGuide?(): void;
  /** How this host opens a Workbench. A host without one offers no such button. */
  workbench?: WorkbenchEntry;
  /** A host with its own Projects page opens it there. The others show projects here. */
  onProjects?(id?: string): void;
  /** The project opened last in this browser. */
  preferred?: string | null;
  /** Counts catalog changes made on the host's Projects page. */
  changes?: number;
  /** The editor keeps this form mounted when its service reconnects. */
  keepSetupOnReconnect?: boolean;
  readIndexStatus?(id: string): Promise<CallResult> }): JSX.Element {
  const session = currentSession();
  const sessionScope = useRef({ session, generation: 0 });
  if (sessionScope.current.session !== session) sessionScope.current = { session, generation: sessionScope.current.generation + 1 };
  const [observation, setObservation] = useState<{ session: unknown; revision: number; namespace: string | null } | null>(null);
  const accepted = observation?.session === session ? observation : null;
  const revision = accepted?.revision ?? null, namespace = accepted?.namespace ?? null;
  const [ownReload, setReload] = useState(0);
  const reload = ownReload + (props.changes ?? 0);
  const [indexRows, setIndexRows] = useState<{ session: unknown; reload: number; header: CatalogHeader; items: Item[]; complete: boolean } | null>(null);
  const currentRows = indexRows?.session === session && indexRows.reload === reload && indexRows.header.namespace === namespace ? indexRows : null;
  const indexItems = currentRows?.items ?? [];
  const [openIndex, setOpenIndex] = useState<string | null>(null);
  const [detailTarget, setDetailTarget] = useState<{ session: unknown; reload: number; target: IndexStatusTarget } | null>(null);
  useLayoutEffect(() => setDetailTarget(null), [openIndex, session, reload]);
  const [wanted, setWanted] = useState<string | null>(null);
  const [project, setProject] = useState<{ id?: string; seq: number }>({ seq: 0 });
  const [view, setView] = useState<'list' | 'add' | 'projects'>(() => asksToAdd(props.params) ? 'add' : 'list');
  // A finished form starts empty the next time, without the folder a link filled in.
  const [form, setForm] = useState({ key: 0, used: -1 });
  const finished = useRef(false);
  const [hasList, setHasList] = useState(true);
  const pageVisible = useContext(PageVisible);
  // Only a current catalog page or detail may supply a status target.
  const statusTargets = useMemo(() => {
    if (!pageVisible || view !== 'list') return [];
    const detail = detailTarget?.session === session && detailTarget.reload === reload &&
      detailTarget.target.id === openIndex && detailTarget.target.namespace === namespace ? detailTarget.target : null;
    const listed = new Map<string, IndexTarget>(indexItems
      .filter((item) => item.kind === 'index' && item.value.tombstone !== true)
      .map((item) => [text(item.value.id), indexTarget(item.value)]));
    const listKnowsDetail = detail !== null && currentRows !== null &&
      (currentRows.complete || currentRows.items.some(item => item.kind === 'index' && item.value.id === detail.id));
    if (detail !== null && (!listKnowsDetail || detail.revision >= currentRows.header.revision)) {
      if (detail.live) listed.set(detail.id, detail);
      else listed.delete(detail.id);
    }
    return [...listed.values()];
  }, [indexItems, currentRows, detailTarget, session, reload, openIndex, namespace, pageVisible, view]);
  const statuses = useIndexStatuses(statusTargets, session, reload, props.readIndexStatus ?? observeBrowserIndexStatus);

  useEffect(() => {
    const index = props.params.get('index');
    const known = index !== null && isCatalogId('idx_', index);
    setWanted(known ? null : index);
    if (known) setOpenIndex(index);
    else if (props.onOpenItem) setOpenIndex(null);
    if (asksToAdd(props.params)) {
      if (finished.current) {
        finished.current = false;
        setForm(({ key }) => ({ key: key + 1, used: -1 }));
      }
      setView('add');
    }
    else if (index !== null) setView('list');
  }, [props.seq]);

  const openItem = (id: string | null) => {
    if (finished.current) {
      finished.current = false;
      setForm(({ key }) => ({ key: key + 1, used: props.seq }));
    }
    setWanted(null);
    setOpenIndex(id);
    setView('list');
    props.onOpenItem?.(id === null ? undefined : { index: id });
  };
  const back = () => openItem(null);
  const openProject = (id?: string) => {
    if (props.onProjects) props.onProjects(id);
    else { setProject(previous => ({ id, seq: previous.seq + 1 })); setView('projects'); }
  };
  const refresh = (): void => setReload((n) => n + 1);
  // The revision of the latest catalog read; drafts and previews are reviewed against it.
  const onRevision = (next: number, named?: string): void => {
    if (session !== currentSession()) return;
    setObservation(previous => {
      if (previous === null || previous.session !== session) return { session, revision: next, namespace: named ?? null };
      if (named !== undefined && previous.namespace !== null && previous.namespace !== named) return previous;
      return { session, revision: Math.max(previous.revision, next), namespace: previous.namespace ?? named ?? null };
    });
  };

  const listed = view === 'list' && openIndex === null && wanted === null;
  const generation = sessionScope.current.generation;
  return <>
    <div hidden={!listed}>
      <PageHead title={LIBRARY} hostNamed>
        <button type="button" class="secondary" onClick={refresh}>Refresh</button>
        {!props.onProjects && <button type="button" class="secondary" onClick={() => openProject()}>{TERMS.projects}</button>}
        {hasList && <button type="button" onClick={() => setView('add')}>{TERMS.addFolder}</button>}
      </PageHead>
      <IndexList reload={reload} onRevision={onRevision} statuses={statuses} openIndex={openItem} onRetry={refresh}
        onAddFolder={() => setView('add')} onSetupGuide={props.onSetupGuide} onListed={setHasList} onItems={(items, complete, header) => {
          if (header !== undefined) setIndexRows({ session, reload, header, items, complete });
        }} />
    </div>
    {view === 'list' && wanted !== null && <NamedIndex key={generation + wanted} name={wanted} onFound={openItem} onBack={back} />}
    {openIndex !== null && <div hidden={view !== 'list'}>
      <IndexDetail key={`${generation}:${openIndex}`} id={openIndex} namespace={namespace} reload={reload} onRevision={onRevision} onChanged={refresh}
        onBack={back} onOpenProject={openProject} workbench={props.workbench} preferred={props.preferred} onActivity={props.onActivity} statuses={statuses}
        onStatusTarget={(target, observedReload) => setDetailTarget({ session, reload: observedReload, target })} />
    </div>}
    <div hidden={view !== 'add'}>
      <BackLink to={LIBRARY} onClick={back} />
      <PageHead title={TERMS.addFolder} />
      <SetupIndex key={form.key} revision={revision} root={form.used === props.seq ? null : props.params.get('root')} seq={props.seq} workbench={props.workbench} readIndexStatus={props.readIndexStatus} keepSetupOnReconnect={props.keepSetupOnReconnect}
        onAdded={() => { finished.current = true; refresh(); }} onOpenIndex={openItem} onBack={back} />
    </div>
    {view === 'projects' && <><BackLink to={LIBRARY} onClick={back} />
      <ProjectsPage key={generation} wanted={project.id} seq={project.seq} preferred={props.preferred} workbench={props.workbench}
        onOpenIndex={openItem} onAddFolder={() => setView('add')} onChanged={refresh} readIndexStatus={props.readIndexStatus} /></>}
  </>;
}
