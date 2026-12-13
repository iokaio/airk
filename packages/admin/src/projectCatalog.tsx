// SPDX-License-Identifier: Apache-2.0
// Create, change and delete a project in the index catalog.
import { setDetailValue, itemOf, type Item } from './catalogRequests';
import { type JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { body, isCatalogId, newProjectId, OPS, type ScopeAtom } from './operations';
import { readableFolderPath } from './folderPicker';
import { ConcurrencyNote } from './concurrencyNote';
import { concurrencyNote, setSizeAfterAdd } from './scopeConcurrency';
import { Field, Outcome, Panel, useCall } from './render';
import { ui, Rec, rec, str, num, arr, okResult, text, historicalReply, indexName, ItemView, ReviewedChange, fromPreview, previewOf } from './catalogChange';
import { CatalogList } from './catalogList';

// ---------------------------------------------------------------------------
// Index sets.

export function CreateSet(props: { revision: number | null; onApplied: () => void }): JSX.Element {
  const [name, setName] = useState('');
  return (
    <>
      <div class="row">
        <Field label="Index set name" wide value={name} onInput={setName} />
      </div>
      <ReviewedChange
        reviewLabel="Review new index set"
        disabled={props.revision === null || name.trim() === ''}
        draftOperation={OPS.catalogPreview}
        makeDraft={() =>
          previewOf(props.revision, { operation: 'create_project', id: newProjectId(), name: name.trim() })
        }
        extract={fromPreview}
        confirm={null}
        applyLabel="Create index set"
        onApplied={props.onApplied}
      />
    </>
  );
}

function AddMember(props: {
  project: Rec;
  revision: number | null;
  indexes: Item[];
  /** (U108) The set's member index ids read so far, and whether every page was read. */
  members: { ids: string[]; complete: boolean } | null;
  concurrency: number | null;
  onApplied: () => void;
}): JSX.Element {
  const [indexId, setIndexId] = useState('');
  const [readIndex, setReadIndex] = useState('');
  const [sources, runSources] = useCall();
  const valid = isCatalogId('idx_', indexId);
  const page = readIndex === indexId ? rec(okResult(sources)?.page) : null;
  const index = props.indexes.find(item => item.value.id === indexId);
  const memberName = index ? indexName(index.value) : 'the selected index';
  const setName = str(props.project.name) ?? 'the selected index set';
  const sourceItems = arr(page?.items)
    .map(itemOf)
    .filter((item): item is Item => item !== null && item.kind === 'source');
  const enabledSources = sourceItems.filter(item => item.value.enabled === true && item.value.index_id === indexId);
  const scope: ScopeAtom[] = enabledSources.map(item => ({ source_root_id: text(item.value.id), kind: 'subtree', path: '' }));
  const projectId = text(props.project.id);
  const scopeRevision = num(props.project.scope_revision);
  const pageRevision = num(page?.revision);
  const truncated = page !== null && page.continuation !== null && page.continuation !== undefined;
  // (U108) Informational only: adding stays available whatever the note says.
  const after = valid && props.members !== null ? setSizeAfterAdd(props.members.ids, props.members.complete, indexId) : null;
  const note =
    after === null
      ? null
      : concurrencyNote({ indexes: after.count, atLeast: !after.exact, concurrency: props.concurrency, subject: 'set' });
  return (
    <>
      <div class="row">
        <label class="field wide">
          Index to add
          <select
            value={indexId}
            onChange={(event) => {
              setIndexId(event.currentTarget.value);
              setReadIndex('');
            }}
          >
            <option value="">Choose an index…</option>
            {props.indexes
              .filter((item) => item.kind === 'index' && item.value.tombstone !== true)
              .map((item) => (
                <option value={text(item.value.id)}>{indexName(item.value)}</option>
              ))}
          </select>
        </label>
        <button
          type="button"
          class="secondary"
          disabled={!valid}
          onClick={() => {
            setReadIndex(indexId);
            void runSources(OPS.catalogPage, body.catalogPage('sources', { indexId }, null, props.revision));
          }}
        >
          Read its sources
        </button>
      </div>
      {page && (enabledSources.length > 0 ? <>
        <p>Adding {memberName} lets {setName} search these enabled source folders and their contents, subject to their source policies.</p>
        <ul aria-label="Folders this index set can search">{enabledSources.map(item =>
          <li key={text(item.value.id)}>{typeof item.value.canonical_path === 'string'
            ? readableFolderPath(item.value.canonical_path) : 'Folder path unavailable'}</li>)}</ul>
      </> : <p>No enabled source folders were found on this page for {memberName}.</p>)}
      {readIndex === indexId && <Outcome state={sources} description={{
        title: 'Check source folders for ' + memberName, pending: 'Checking source folders…',
        success: () => ({ title: 'Source folders checked for ' + memberName, status: '' }),
      }} />}
      {truncated ? <p class="error">The index has more sources than one page; add it with airk.</p> : null}
      <ConcurrencyNote text={note} />
      <ReviewedChange
        key={indexId}
        reviewLabel="Review adding this index"
        disabled={!valid || scope.length === 0 || truncated || scopeRevision === null || pageRevision === null}
        draftOperation={OPS.catalogPreview}
        makeDraft={() =>
          scopeRevision === null
            ? null
            : previewOf(pageRevision ?? props.revision, {
                operation: 'set_membership',
                membership: { project_id: projectId, index_id: indexId, revision: 1, scope },
                expected_scope_revision: scopeRevision,
                expected_membership_revision: null,
              })
        }
        extract={fromPreview}
        confirm={null}
        applyLabel="Add to index set"
        target={memberName + ' to ' + setName}
        onApplied={props.onApplied}
      />
    </>
  );
}

export function SetDetail(props: {
  id: string;
  namespace?: string | null;
  reload: number;
  revision: number | null;
  indexes: Item[];
  concurrency: number | null;
  onRevision: (revision: number, namespace?: string) => void;
  onChanged: () => void;
  onOpenIndex: (id: string) => void;
}): JSX.Element {
  const [detail, runDetail] = useCall();
  const [newName, setNewName] = useState('');
  const [members, setMembers] = useState<{ ids: string[]; complete: boolean } | null>(null);
  useEffect(() => setMembers(null), [props.id]);
  const load = (): void => void runDetail(OPS.catalogDetail, body.catalogDetail({ kind: 'project', id: props.id }, null));
  useEffect(load, [props.id, props.reload]);
  const retained = useRef<{ id: string; detail: Rec } | null>(null);
  const d = setDetailValue(props, detail, rec(okResult(detail)?.detail), retained);
  const item = itemOf(d?.item);
  const project = item !== null && item.kind === 'project' ? item.value : null;
  const revision = num(d?.revision);
  useEffect(() => {
    if (revision !== null) props.onRevision(revision, str(d?.namespace) ?? undefined);
  }, [revision, d?.namespace]);
  const name = project !== null ? text(project.name) : null;
  return (
    <Panel title={name ? `Index set · ${name}` : 'Selected index set'}>
      <div class="row">
        <button type="button" class="secondary" onClick={load}>
          Reload details
        </button>
      </div>
      {d !== null && d.item === null ? <p class="error">This index set does not exist at this revision.</p> : null}
      {item !== null ? (
        <ul class="items">
          <ItemView item={item} />
        </ul>
      ) : null}
      {project !== null && detail.phase === 'done' && detail.result.kind === 'ok'
        ? ui.TechnicalDetails({ filename: 'airk-index-set.json', description: 'Details for ' + name, value: historicalReply(detail) })
        : <Outcome state={detail} />}
      {project !== null && revision !== null ? (
        <>
          <h3>Member indexes</h3>
          <CatalogList
            kind="memberships"
            projectId={props.id}
            reload={props.reload}
            onRevision={props.onRevision}
            onItems={(items, complete) =>
              setMembers({
                ids: items.flatMap((item) => (item.kind === 'membership' ? [text(item.value.index_id)] : [])),
                complete,
              })
            }
            empty="No member indexes."
            displayName={member => {
              const index = props.indexes.find(row => row.value.id === member.value.index_id);
              return index ? indexName(index.value) : 'Index name unavailable';
            }}
            actions={(member) => {
              const index = props.indexes.find(row => row.value.id === member.value.index_id);
              const memberName = index ? indexName(index.value) : 'the selected index';
              return (
              <>
                <button type="button" class="small" onClick={() => props.onOpenIndex(text(member.value.index_id))}>
                  Open index
                </button>
                <details>
                  <summary>Remove from this set</summary>
                  <ReviewedChange
                    reviewLabel="Review removal"
                    draftOperation={OPS.catalogPreview}
                    makeDraft={() =>
                      previewOf(revision, {
                        operation: 'remove_membership',
                        project_id: props.id,
                        index_id: text(member.value.index_id),
                        expected_scope_revision: num(project.scope_revision),
                        expected_membership_revision: num(member.value.revision),
                      })
                    }
                    extract={fromPreview}
                    confirm={name}
                    applyLabel="Remove member"
                    target={memberName + ' from ' + name}
                    onApplied={props.onChanged}
                  />
                </details>
              </>);
            }}
          />
          <h3>Add an index</h3>
          <AddMember
            project={project}
            revision={revision}
            indexes={props.indexes}
            members={members}
            concurrency={props.concurrency}
            onApplied={props.onChanged}
          />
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
                operation: 'rename_project',
                id: props.id,
                expected_definition_revision: num(project.definition_revision),
                name: newName.trim(),
              })
            }
            extract={fromPreview}
            confirm={null}
            applyLabel="Rename index set"
            onApplied={props.onChanged}
          />
          <h3>Delete</h3>
          <p>Deleting an index set removes the set and its memberships. Its indexes and their data stay.</p>
          <ReviewedChange
            reviewLabel="Review deletion"
            draftOperation={OPS.catalogPreview}
            makeDraft={() =>
              previewOf(revision, {
                operation: 'delete_project',
                id: props.id,
                expected_definition_revision: num(project.definition_revision),
                expected_scope_revision: num(project.scope_revision),
                expected_defaults_revision: num(project.defaults_revision),
              })
            }
            extract={fromPreview}
            confirm={name}
            applyLabel="Delete index set"
            onApplied={props.onChanged}
          />
        </>
      ) : null}
    </Panel>
  );
}
