// SPDX-License-Identifier: Apache-2.0
import type { ComponentChildren, JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { visibleText } from '../helpText';
import { body, CALLS } from '../operations';
import { readSources, type Catalog, type Location } from './catalog';
import { ask, num, rec, recs, str } from './native';
import { Notice } from './parts';

export type MissingExclusions = { total: number; truncated: boolean; paths: readonly Location[] };

export function missingExclusionsOf(value: unknown): MissingExclusions | null {
  const report = rec(value), total = num(report?.total);
  if (total === null || !Number.isSafeInteger(total) || total < 1) return null;
  const paths = recs(report?.paths).flatMap((at): Location[] => {
    const index_id = str(at.index_id), source_root_id = str(at.source_root_id), path = str(at.path);
    return index_id && source_root_id && path ? [{ index_id, source_root_id, path }] : [];
  });
  return { total, truncated: report?.truncated === true || paths.length < total, paths };
}

export type ExclusionNote = { report: MissingExclusions; labels: ReadonlyMap<string, string> };
type Note = ExclusionNote;

export function useExclusionNotes(catalog: Catalog, view: 'folders' | 'groups', only?: string): ReadonlyMap<string, Note> {
  const [state, setState] = useState<{ catalog: Catalog; notes: ReadonlyMap<string, Note> } | null>(null);
  useEffect(() => {
    const ended = new AbortController(), { signal } = ended;
    const { revision, namespace } = catalog;
    const targets = view === 'folders'
      ? catalog.folders.filter(folder => folder.policyDigest !== null && (only === undefined || only === folder.id))
      : catalog.groups.filter(group => group.exclusions > 0);
    const notes = new Map<string, Note>();
    const sources = new Map<string, Promise<ReadonlyMap<string, string>>>();
    const sourceLabels = (index: string) => {
      let known = sources.get(index);
      if (known) return known;
      known = readSources(index, signal).then(reply => new Map(
        reply.ok && reply.value.length > 1
          ? reply.value.flatMap(root => root.name ? [[root.id, root.name] as const] : [])
          : [],
      ), () => new Map<string, string>());
      sources.set(index, known);
      return known;
    };
    const read = async () => {
      const batchSize = 2;
      for (let start = 0; start < targets.length && !signal.aborted; start += batchSize) {
        await Promise.all(targets.slice(start, start + batchSize).map(async target => {
          let report: MissingExclusions | null = null;
          if ('policyDigest' in target) {
            const reply = await ask(CALLS.missingExclusions, body.missingExclusions({
              index_id: target.id, namespace, expected_catalog_revision: revision,
            }), 'checking exclusions', result => ({
              digest: str(result.policy_digest), report: missingExclusionsOf(result.missing_exclusions),
            }), signal);
            if (reply.ok && reply.value.digest === target.policyDigest) report = reply.value.report;
          } else {
            const reply = await ask(CALLS.catalogPage, body.catalogPage('memberships', { projectId: target.id }, null, revision),
              'checking group exclusions', result => {
                const page = rec(result.page);
                return { revision: num(page?.revision), namespace: str(page?.namespace), report: missingExclusionsOf(page?.missing_exclusions) };
              }, signal);
            if (reply.ok && reply.value.revision === revision && reply.value.namespace === namespace) report = reply.value.report;
          }
          if (!report || signal.aborted) return;
          const labels = new Map<string, string>();
          // At most one additional catalog read at a time for each active card.
          for (const index of new Set(report.paths.map(at => at.index_id))) {
            for (const [source, name] of await sourceLabels(index)) labels.set(source, name);
            if (signal.aborted) return;
          }
          notes.set(target.id, { report, labels });
        }).map(task => task.catch(() => {})));
        if (!signal.aborted) setState({ catalog, notes: new Map(notes) });
      }
    };
    void read();
    return () => ended.abort();
  }, [catalog, view, only]);
  return state?.catalog === catalog ? state.notes : new Map();
}

export function MissingExclusionsNote({ report, action, label, remove, group = false }: {
  report: MissingExclusions; action?: ComponentChildren; group?: boolean;
  label?(at: Location): string | null; remove?(at: Location): ComponentChildren;
}): JSX.Element {
  const state = report.total === 1 ? '1 excluded path is no longer there.' : `${report.total} excluded paths are no longer there.`;
  const subject = report.total === 1 ? 'it was renamed or moved, its files' : 'they were renamed or moved, their files';
  const effect = group ? 'may now appear in searches of this group' : 'may now be indexed';
  const summary = `${state} If ${subject} ${effect}.`;
  const shown = report.paths.length, noun = shown === 1 ? 'path' : 'paths';
  const text = report.truncated ? `At least ${summary} Showing ${shown} ${noun}.` : summary;
  return <Notice action={action}>
    {text}
    {report.paths.length > 0 && <ul class="plain">{report.paths.map(at => {
      const name = label?.(at);
      const repeated = report.paths.some(other => other !== at && other.path === at.path && label?.(other) === name);
      return <li key={at.index_id + at.source_root_id + at.path}>
        {name && `${visibleText(name)}: `}
        {repeated && `${at.source_root_id}: `}
        <span class="mono">{visibleText(at.path)}</span> {remove?.(at)}
      </li>;
    })}</ul>}
  </Notice>;
}
