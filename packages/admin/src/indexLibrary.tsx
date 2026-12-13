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
import { observeBrowserIndexStatus, type CallResult } from './api';
import { currentSession } from './session';
import { isCatalogId } from './operations';
import { PageVisible } from './pageVisibility';
import { useQueryConcurrency } from './concurrencyNote';
import { Panel } from './render';
import { text } from './catalogChange';
import { useIndexStatuses, CatalogList } from './catalogList';
import { SetupIndex } from './addFolder';
import { CreateSet, SetDetail } from './projectCatalog';
import { IndexStatusTarget, IndexDetail } from './indexPage';

// ---------------------------------------------------------------------------
// The page.

export function IndexLibrary(props: { params: URLSearchParams; seq: number; onActivity: (job?: string) => void;
  onOpenItem?(selection?: { index?: string; set?: string }): void; onUseScope?(id: string): void; onSetupGuide?(): void;
  readIndexStatus?(id: string): Promise<CallResult> }): JSX.Element {
  const session = currentSession();
  const sessionScope = useRef({ session, generation: 0 });
  if (sessionScope.current.session !== session) sessionScope.current = { session, generation: sessionScope.current.generation + 1 };
  const [observation, setObservation] = useState<{ session: unknown; revision: number; namespace: string | null } | null>(null);
  const accepted = observation?.session === session ? observation : null;
  const revision = accepted?.revision ?? null, namespace = accepted?.namespace ?? null;
  const [reload, setReload] = useState(0);
  const [indexRows, setIndexRows] = useState<{ session: unknown; reload: number; header: CatalogHeader; items: Item[]; complete: boolean } | null>(null);
  const currentRows = indexRows?.session === session && indexRows.reload === reload && indexRows.header.namespace === namespace ? indexRows : null;
  const indexItems = currentRows?.items ?? [];
  const [openIndex, setOpenIndex] = useState<string | null>(null);
  const [detailTarget, setDetailTarget] = useState<{ session: unknown; reload: number; target: IndexStatusTarget } | null>(null);
  useLayoutEffect(() => setDetailTarget(null), [openIndex, session, reload]);
  const [progressIndex, setProgressIndex] = useState<string | null>(null);
  const [openSet, setOpenSet] = useState<string | null>(null);
  const [view, setView] = useState<'indexes' | 'create' | 'sets'>(() => props.params.has('root') ? 'create' : props.params.has('set') ? 'sets' : 'indexes');
  const concurrency = useQueryConcurrency();
  const pageVisible = useContext(PageVisible);
  // Only a current catalog page or detail may supply a status target.
  const statusIds = useMemo(() => {
    if (!pageVisible || view !== 'indexes') return [];
    const detail = detailTarget?.session === session && detailTarget.reload === reload &&
      detailTarget.target.id === openIndex && detailTarget.target.namespace === namespace ? detailTarget.target : null;
    const listed = new Set(indexItems
      .filter((item) => item.kind === 'index' && item.value.tombstone !== true)
      .map((item) => text(item.value.id)));
    const listKnowsDetail = detail !== null && currentRows !== null &&
      (currentRows.complete || currentRows.items.some(item => item.kind === 'index' && item.value.id === detail.id));
    if (detail !== null && (!listKnowsDetail || detail.revision >= currentRows.header.revision)) {
      if (detail.live) listed.add(detail.id);
      else listed.delete(detail.id);
    }
    return [...listed];
  }, [indexItems, currentRows, detailTarget, session, reload, openIndex, namespace, pageVisible, view]);
  const statuses = useIndexStatuses(statusIds, session, reload, props.readIndexStatus ?? observeBrowserIndexStatus);

  useEffect(() => {
    const index = props.params.get('index');
    const set = props.params.get('set');
    if (index !== null && isCatalogId('idx_', index)) setOpenIndex(index);
    else if (props.onOpenItem) setOpenIndex(null);
    if (set !== null && isCatalogId('prj_', set)) setOpenSet(set);
    else if (props.onOpenItem) setOpenSet(null);
    if (props.params.has('root')) setView('create');
    else if (set !== null) setView('sets');
    else if (index !== null) setView('indexes');
  }, [props.seq]);

  const openItem = (kind: 'index' | 'set', id: string | null) => {
    setProgressIndex(null);
    if (kind === 'index') setOpenIndex(id);
    else setOpenSet(id);
    props.onOpenItem?.(id === null ? undefined : { [kind]: id });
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

  return (
    <>
      <div class="actions" aria-label="Index library views">
        {([['indexes', 'Indexes'], ['create', 'Add a folder'], ['sets', 'Index sets']] as const).map(([id, label]) =>
          <button type="button" class={view === id ? 'wk-primary' : 'secondary'} aria-pressed={view === id} onClick={() => setView(id)}>{label}</button>)}
      </div>
      <div hidden={view !== 'indexes'}>
      <Panel title="Indexes">
        <CatalogList
          kind="indexes"
          reload={reload}
          onRevision={onRevision}
          onItems={(items, complete, header) => {
            if (header !== undefined) setIndexRows({ session, reload, header, items, complete });
          }}
          empty="Add your first folder"
          statuses={statuses}
          openIndex={id => openItem('index', id)}
          onEmptyAction={() => setView('create')}
          onSetupGuide={props.onSetupGuide}
        />
      </Panel>
      {openIndex !== null ? (
        <>
          <div class="row">
            <button type="button" class="small secondary" onClick={() => openItem('index', null)}>
              Close index details
            </button>
          </div>
          <IndexDetail key={`${sessionScope.current.generation}:${openIndex}`} id={openIndex} namespace={namespace}
            startAtProgress={openIndex === progressIndex} onUseScope={props.onUseScope} onActivity={props.onActivity} reload={reload} onRevision={onRevision} onChanged={refresh}
            onStatusTarget={(target, observedReload) => setDetailTarget({ session, reload: observedReload, target })}
            statuses={statuses} />
        </>
      ) : null}
      </div>
      <div hidden={view !== 'create'}>
      <Panel title="Add a folder">
        <SetupIndex
          revision={revision}
          root={props.params.get('root')}
          seq={props.seq}
          onRefresh={refresh}
          onActivity={props.onActivity}
          onIndex={id => { openItem('index', id); setProgressIndex(id); setView('indexes'); refresh(); }}
        />
      </Panel>
      </div>
      <div hidden={view !== 'sets'}>
      <Panel title="Index sets">
        <CatalogList
          kind="projects"
          reload={reload}
          onRevision={onRevision}
          empty="No index sets yet."
          actions={(item) => (
            <button type="button" class="small" onClick={() => openItem('set', text(item.value.id))}>
              Open
            </button>
          )}
        />
        <h3>Create an index set</h3>
        <CreateSet revision={revision} onApplied={refresh} />
      </Panel>
      {openSet !== null ? (
        <>
          <div class="row">
            <button type="button" class="small secondary" onClick={() => openItem('set', null)}>
              Close index set details
            </button>
          </div>
          <SetDetail
            key={`${sessionScope.current.generation}:${openSet}`}
            id={openSet}
            namespace={namespace}
            reload={reload}
            revision={revision}
            indexes={indexItems}
            concurrency={concurrency}
            onRevision={onRevision}
            onChanged={refresh}
            onOpenIndex={id => { setOpenIndex(id); setView('indexes'); }}
          />
        </>
      ) : null}
      </div>
    </>
  );
}
