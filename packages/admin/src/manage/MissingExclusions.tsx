// SPDX-License-Identifier: Apache-2.0
import type { ComponentChildren, JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { visibleText } from '../helpText';
import type { RenamedExclusions as Report } from '../../../contracts-gen/i3';
import { body, CALLS } from '../operations';
import { readSources, type Catalog, type Location } from './catalog';
import { ask, num, rec, recs, str } from './native';
import { Notice } from './parts';

export type MissingExclusions = { total: number; truncated: boolean; paths: readonly Location[] };

const locationsOf = (value: unknown): readonly Location[] => recs(value).flatMap((at): Location[] => {
  const index_id = str(at.index_id), source_root_id = str(at.source_root_id), path = str(at.path);
  return index_id && source_root_id && path ? [{ index_id, source_root_id, path }] : [];
});

export function missingExclusionsOf(value: unknown): MissingExclusions | null {
  const report = rec(value), total = num(report?.total);
  if (total === null || !Number.isSafeInteger(total) || total < 1) return null;
  const paths = locationsOf(report?.paths);
  return { total, truncated: report?.truncated === true || paths.length < total, paths };
}

/** What became of excluded folders that AIRK follows. Only the owner's folder pages get it. */
export type RenamedExclusions = {
  renamed: number; untracked: number; unplaced: number; truncated: boolean;
  folders: readonly { from: Location; to: string }[]; untrackedPaths: readonly Location[]; unplacedPaths: readonly Location[];
};

export function renamedExclusionsOf(value: unknown): RenamedExclusions | null {
  const report = rec(value) as Partial<Report> | null;
  if (report === null) return null;
  const count = (value: unknown) => { const total = num(value); return total !== null && Number.isSafeInteger(total) && total > 0 ? total : 0; };
  const renamed = count(report.renamed_total), untracked = count(report.untracked_total), unplaced = count(report.unplaced_total);
  if (renamed + untracked + unplaced === 0) return null;
  const folders = recs(report.folders).flatMap(folder => {
    const [from] = locationsOf([folder.from]), to = str(folder.to);
    return from && to ? [{ from, to }] : [];
  });
  return { renamed, untracked, unplaced, truncated: report.truncated === true || folders.length < renamed, folders,
    untrackedPaths: locationsOf(report.untracked), unplacedPaths: locationsOf(report.unplaced) };
}

export type ExclusionNote = { report: MissingExclusions | null; renamed: RenamedExclusions | null; labels: ReadonlyMap<string, string> };
type Note = ExclusionNote;

const shownIn = (report: MissingExclusions | null, renamed: RenamedExclusions | null): readonly Location[] =>
  [...report?.paths ?? [], ...renamed?.folders.map(folder => folder.from) ?? [], ...renamed?.untrackedPaths ?? [], ...renamed?.unplacedPaths ?? []];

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
          let report: MissingExclusions | null = null, renamed: RenamedExclusions | null = null;
          if ('policyDigest' in target) {
            const reply = await ask(CALLS.missingExclusions, body.missingExclusions({
              index_id: target.id, namespace, expected_catalog_revision: revision,
            }), 'checking exclusions', result => ({
              digest: str(result.policy_digest), report: missingExclusionsOf(result.missing_exclusions), renamed: renamedExclusionsOf(result.renamed),
            }), signal);
            if (reply.ok && reply.value.digest === target.policyDigest) ({ report, renamed } = reply.value);
          } else {
            const reply = await ask(CALLS.catalogPage, body.catalogPage('memberships', { projectId: target.id }, null, revision),
              'checking group exclusions', result => {
                const page = rec(result.page);
                return { revision: num(page?.revision), namespace: str(page?.namespace), report: missingExclusionsOf(page?.missing_exclusions) };
              }, signal);
            if (reply.ok && reply.value.revision === revision && reply.value.namespace === namespace) report = reply.value.report;
          }
          if (!report && !renamed || signal.aborted) return;
          const labels = new Map<string, string>();
          // At most one additional catalog read at a time for each active card.
          for (const index of new Set(shownIn(report, renamed).map(at => at.index_id))) {
            for (const [source, name] of await sourceLabels(index)) labels.set(source, name);
            if (signal.aborted) return;
          }
          notes.set(target.id, { report, renamed, labels });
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
  const text = report.truncated ? `At least ${summary} ${showing(report.paths.length)}` : summary;
  return <Notice action={action}>
    {text}
    <Paths paths={report.paths} label={label} after={remove} />
  </Notice>;
}

const showing = (shown: number) => `Showing ${shown} ${shown === 1 ? 'path' : 'paths'}.`;

type Label = (at: Location) => string | null;

function Paths({ paths, label, after }: { paths: readonly Location[]; label: Label | undefined; after?: ((at: Location) => ComponentChildren) | undefined }): JSX.Element | null {
  return paths.length === 0 ? null : <ul class="plain">{paths.map(at => <li key={at.index_id + at.source_root_id + at.path}>
    <Path at={at} among={paths} label={label} /> {after?.(at)}
  </li>)}</ul>;
}

/** The path with the name of its source folder, where it needs one. */
function Path({ at, among, label }: { at: Location; among: readonly Location[]; label: Label | undefined }): JSX.Element {
  const name = label?.(at);
  const repeated = among.some(other => other !== at && other.path === at.path && label?.(other) === name);
  return <>{name && `${visibleText(name)}: `}{repeated && `${at.source_root_id}: `}<span class="mono">{visibleText(at.path)}</span></>;
}

/** What became of the excluded folders of `folder`: renamed, not tracked, or missing in a restored source folder. */
export function RenamedExclusionsNote({ report, folder, action, label }: {
  report: RenamedExclusions; folder: string; action?: ComponentChildren; label?: Label;
}): JSX.Element {
  const from = report.folders.map(own => own.from);
  const summary = report.renamed === 1 ? '1 excluded folder was renamed or moved. It stays out of the index.'
    : `${report.renamed} excluded folders were renamed or moved. They stay out of the index.`;
  return <>
    {report.unplacedPaths.map(at => <Notice key={at.source_root_id + at.path} tone="bad" action={action}>
      AIRK can’t find the excluded folder <Path at={at} among={report.unplacedPaths} label={label} /> in the restored or replaced folder {visibleText(folder)}. Updates are paused. If the excluded folder moved, exclude its new path before removing the old exclusion.
    </Notice>)}
    {report.unplacedPaths.length > 0 && report.unplacedPaths.length < report.unplaced && <p class="muted">{showing(report.unplacedPaths.length)}</p>}
    {report.renamed > 0 && <Notice tone="good">
      {report.truncated ? `At least ${summary} ${showing(report.folders.length)}` : summary}
      {report.folders.length > 0 && <ul class="plain">{report.folders.map(own => <li key={`${own.from.source_root_id}${own.from.path}\n${own.to}`}>
        <Path at={own.from} among={from} label={label} /> is now <span class="mono">{visibleText(own.to)}</span></li>)}</ul>}
    </Notice>}
    {report.untracked > 0 && <Notice action={action}>
      {report.untracked === 1 ? 'AIRK can’t track this excluded folder if you rename or move it. Exclude its new path if you do.'
        : 'AIRK can’t track these excluded folders if you rename or move them. Exclude their new paths if you do.'}
      {report.untrackedPaths.length < report.untracked && ` ${showing(report.untrackedPaths.length)}`}
      <Paths paths={report.untrackedPaths} label={label} />
    </Notice>}
  </>;
}
