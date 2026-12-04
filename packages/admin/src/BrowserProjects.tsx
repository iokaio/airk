// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { browserPath, LOCAL_SCORING_ANCHOR } from './browserRoutes';
import { listProjects, type KnownProject } from './projectSpace';

const pickerTitles = {
  workspace: 'Project spaces',
  feedback: 'Choose a project for feedback',
  records: 'Choose a project to review its records',
  scoring: 'Choose a project to review scoring options',
} as const;
type PickerPurpose = keyof typeof pickerTitles;

function ProjectLinks({ project, purpose }: { project: KnownProject; purpose: PickerPurpose }): JSX.Element {
  const space = project.id;
  const search = browserPath({ space, area: 'workbench', view: 'search' });
  switch (purpose) {
    case 'records':
      return <a href={browserPath({ space, area: 'workbench', view: 'records' })}>{project.name} records</a>;
    case 'scoring':
      return <a href={search + LOCAL_SCORING_ANCHOR}>{project.name} scoring options</a>;
    case 'feedback':
      return <a href={browserPath({ space, area: 'manage', view: 'help' })}>Report feedback for {project.name}</a>;
    case 'workspace':
      return <><a href={search}>{project.name}</a>{' '}
        <a href={browserPath({ space, area: 'manage', view: 'overview' })}>Manage {project.name}</a></>;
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

  const heading = purpose === 'workspace' ? 'browser-projects' : purpose + '-projects';
  return <section class="panel" aria-labelledby={heading}>
    <h2 id={heading}>{pickerTitles[purpose]}</h2>
    {problem ? <p role="alert">{problem} <button type="button" class="secondary" onClick={() => setReload(n => n + 1)}>Reload projects</button></p>
      : projects === undefined ? <p role="status">Loading projects…</p>
      : projects.length ? <ul>{projects.map(project => <li key={project.id}>
        <ProjectLinks project={project} purpose={purpose} />
      </li>)}</ul> : <p>No project spaces yet. Use Index Library to set up an index set.</p>}
  </section>;
}
