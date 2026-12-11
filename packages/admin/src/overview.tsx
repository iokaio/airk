// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { IndexSelect, useIndexes } from './activity';
import { body, isDigest, MAX_INDEX_LIST_LIMIT, OPS } from './operations';
import { ProgressPanel } from './progress';
import { bindingsIn, Field, list, NumberField, Outcome, Panel, resultOf, useCall } from './render';

/** U103: live progress of one registered index, chosen from the catalog names. */
function OverviewProgress(): JSX.Element {
  const names = useIndexes();
  const usable = names.indexes.filter((index) => index.registered && !index.retired);
  const [binding, setBinding] = useState('');
  useEffect(() => {
    void names.reload();
  }, []);
  const chosen = usable.some((index) => index.binding === binding) ? binding : (usable[0]?.binding ?? '');
  const loading = names.catalog.phase === 'pending' || names.projects.phase === 'pending';
  return (
    <Panel title="Indexing progress">
      <div class="row">
        <IndexSelect label="Index" indexes={usable} value={chosen} onChange={setBinding} />
        <button type="button" class="secondary" disabled={loading} onClick={() => void names.reload()}>
          Reload index list
        </button>
      </div>
      {names.partial ? (
        <p class="muted">Not every index could be listed; the list may be incomplete.</p>
      ) : null}
      {chosen === '' ? (
        <p class="muted">{loading ? 'Loading indexes…' : 'No registered index to show.'}</p>
      ) : (
        <ProgressPanel binding={chosen} />
      )}
    </Panel>
  );
}

export function Overview(): JSX.Element {
  const [health, runHealth] = useCall();
  const [indexes, runIndexes] = useCall();
  const [workers, runWorkers] = useCall();
  const [after, setAfter] = useState('');
  const [limit, setLimit] = useState(MAX_INDEX_LIST_LIMIT);
  const [projects, setProjects] = useState('');
  useEffect(() => {
    void runHealth(OPS.health, body.health());
    void runIndexes(OPS.indexesList, body.indexesList(null, MAX_INDEX_LIST_LIMIT));
  }, []);
  const projectList = list(projects);
  const projectsValid = projectList.every(isDigest);
  return (
    <>
      <Panel title="Service health">
        <button type="button" onClick={() => void runHealth(OPS.health, body.health())}>
          Refresh
        </button>
        <Outcome state={health} />
      </Panel>
      <OverviewProgress />
      <Panel title="Indexes">
        <div class="row">
          <Field
            label="After binding (optional)"
            value={after}
            invalid={after !== '' && !isDigest(after)}
            onInput={setAfter}
          />
          <NumberField label="Limit" value={limit} min={1} max={MAX_INDEX_LIST_LIMIT} onInput={setLimit} />
          <button
            type="button"
            disabled={after !== '' && !isDigest(after)}
            onClick={() => {
              // A continuation must name the revision of the page it continues.
              const page = (resultOf(indexes) as { page?: { revision?: number } } | undefined)?.page;
              void runIndexes(
                OPS.indexesList,
                body.indexesList(after === '' ? null : after, limit, after === '' ? null : page?.revision ?? null),
              );
            }}
          >
            Load
          </button>
        </div>
        <Outcome state={indexes} />
      </Panel>
      <Panel title="Workers">
        <div class="row">
          <Field
            label="Project bindings"
            wide
            value={projects}
            invalid={!projectsValid}
            onInput={setProjects}
          />
          <button
            type="button"
            class="secondary"
            disabled={resultOf(indexes) === undefined}
            onClick={() => setProjects(bindingsIn(resultOf(indexes)).join(' '))}
          >
            Use listed indexes
          </button>
          <button
            type="button"
            disabled={!projectsValid}
            onClick={() => void runWorkers(OPS.workers, body.workers(projectList))}
          >
            Load
          </button>
        </div>
        <Outcome state={workers} />
      </Panel>
    </>
  );
}
