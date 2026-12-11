// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { createNameResolver } from '../../ui/src/nameResolver';
import { useEffect, useState } from 'preact/hooks';
import { browserPath, LOCAL_SCORING_ANCHOR } from './browserRoutes';
import { listProjects, type KnownProject } from './projectSpace';

const pickerTitles = {
  workspace: 'Project spaces',
  search: 'Choose a project to search its folders',
  review: 'Choose a project to review changed files',
  feedback: 'Choose a project for feedback',
  records: 'Choose a project to review its records',
  scoring: 'Choose a project to review scoring options',
} as const;
type PickerPurpose = keyof typeof pickerTitles;

function ProjectLinks({ project, purpose }: { project: KnownProject; purpose: PickerPurpose }): JSX.Element {
  const space = project.id;
  const search = browserPath({ space, area: 'workbench', view: 'search' });
  switch (purpose) {
    case 'search':
      return <a class="admin-action" aria-label={'Search ' + project.name} href={search}>Open Workbench</a>;
    case 'review':
      return <a class="admin-action" aria-label={'Review project ' + project.name} href={search}>Open Workbench</a>;
    case 'records':
      return <a class="admin-action" aria-label={project.name + ' records'} href={browserPath({ space, area: 'workbench', view: 'records' })}>View records</a>;
    case 'scoring':
      return <a class="admin-action" aria-label={project.name + ' scoring options'} href={search + LOCAL_SCORING_ANCHOR}>Scoring options</a>;
    case 'feedback':
      return <a class="admin-action" aria-label={'Continue with this project, ' + project.name} href={browserPath({ space, area: 'manage', view: 'help' })}>Continue with this project</a>;
    case 'workspace':
      return <><a class="admin-action" aria-label={'Open Workbench for ' + project.name} href={search}>Open Workbench</a>
        <a class="admin-action secondary" aria-label={'Manage ' + project.name} href={browserPath({ space, area: 'manage', view: 'overview' })}>Manage</a></>;
  }
}

export function BrowserProjects({ purpose = 'workspace' }: { purpose?: PickerPurpose } = {}): JSX.Element {
  const [projects, setProjects] = useState<KnownProject[]>();
  const [problem, setProblem] = useState('');
  const [reload, setReload] = useState(0);
  useEffect(() => {
    let live = true;
    setProjects(undefined);
    setProblem('');
    const check = () => { if (!live) throw Error('The project picker was closed.'); };
    void listProjects(check).then(items => {
      if (live) setProjects(items);
    }, error => {
      if (live) setProblem(error instanceof Error ? error.message : 'Projects are unavailable.');
    });
    return () => { live = false; };
  }, [reload]);

  const names = createNameResolver((projects ?? []).map(project => ({ kind: 'project', id: project.id, name: project.name })));
  const heading = purpose === 'workspace' ? 'browser-projects' : purpose + '-projects';
  return <section class="panel" aria-labelledby={heading}>
    <h2 id={heading}>{pickerTitles[purpose]}</h2>
    {purpose === 'review' && <p>In Workbench, open Evidence desk, then Impact and agent facts.</p>}
    {problem ? <p role="alert">{problem} <button type="button" class="secondary" onClick={() => setReload(n => n + 1)}>Reload projects</button></p>
      : projects === undefined ? <p role="status">Loading projects…</p>
      : projects.length ? <ul class="admin-projects">{projects.map(project => <li key={project.id}>
        <strong>{names.resolve('project', project.id).label}</strong>
        <div class="admin-project-actions"><ProjectLinks project={{ ...project, name: names.resolve('project', project.id).label }} purpose={purpose} /></div>
      </li>)}</ul> : <p>No project spaces yet. Use Indexes and sources to set up an index set.</p>}
  </section>;
}
