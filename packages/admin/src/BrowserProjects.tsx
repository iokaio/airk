// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { browserPath } from './browserRoutes';
import { listProjects, type KnownProject } from './projectSpace';

export function BrowserProjects({ feedback = false }: { feedback?: boolean } = {}): JSX.Element {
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

  return <section class="panel" aria-labelledby={feedback ? 'feedback-projects' : 'browser-projects'}>
    <h2 id={feedback ? 'feedback-projects' : 'browser-projects'}>{feedback ? 'Choose a project for feedback' : 'Project spaces'}</h2>
    {problem ? <p role="alert">{problem} <button type="button" class="secondary" onClick={() => setReload(n => n + 1)}>Reload projects</button></p>
      : projects === undefined ? <p role="status">Loading projects…</p>
      : projects.length ? <ul>{projects.map(project => <li key={project.id}>
        {feedback ? <a href={browserPath({ space: project.id, area: 'manage', view: 'help' })}>Report feedback for {project.name}</a> : <>
        <a href={browserPath({ space: project.id, area: 'workbench', view: 'search' })}>{project.name}</a>{' '}
        <a href={browserPath({ space: project.id, area: 'manage', view: 'overview' })}>Manage {project.name}</a></>}
      </li>)}</ul> : <p>No project spaces yet. Use Index Library to set up an index set.</p>}
  </section>;
}
