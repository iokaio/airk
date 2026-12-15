// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { createNameResolver } from '../../ui/src/nameResolver';
import { TERMS } from '../../ui/src/terms';
import { useEffect, useState } from 'preact/hooks';
import { browserPath, managementBookmark, WORKBENCH_REVIEW_ANCHOR } from './browserRoutes';
import { isBrowserEvidenceRoute, type BrowserEvidenceRoute } from './browserEvidenceRoutes';
import { browserReviewAction, isBrowserReviewRoute } from './ReviewScreen';
import { guidedEvidenceAction } from './EvidenceToolsScreen';
import { currentSession } from './session';
import { listProjects, rememberedProject, type KnownProject } from './projectSpace';
import { workbenchReadProblem } from './WorkbenchPresentation';

const pickerTitles = {
  search: 'Choose a project to search its folders',
  review: 'Choose a project to review changed files',
  feedback: 'Choose a project for feedback',
  records: 'Open a project’s records in Workbench',
} as const;
type PickerPurpose = keyof typeof pickerTitles;

function ProjectLinks({ project, purpose, task }: { project: KnownProject; purpose: PickerPurpose; task?: BrowserEvidenceRoute }): JSX.Element {
  const space = project.id;
  const search = browserPath({ space, area: 'workbench', view: 'search' });
  switch (purpose) {
    case 'search':
      return <a class="admin-action" aria-label={'Search ' + project.name} href={task
        ? browserPath({ space, area: 'workbench', view: 'evidence' }) + '#' + task : search}>
        {task && !isBrowserReviewRoute(task) ? guidedEvidenceAction(task) : 'Open Search'}</a>;
    case 'review':
      return <a class="admin-action" aria-label={'Review project ' + project.name} href={task && task !== 'review/changes'
        ? browserPath({ space, area: 'workbench', view: 'activity' }) + '#' + task : search + WORKBENCH_REVIEW_ANCHOR}>{task && isBrowserReviewRoute(task) ? browserReviewAction(task) : 'Open Review'}</a>;
    case 'records':
      return <a class="admin-action secondary" aria-label={project.name + ' records'} href={browserPath({ space, area: 'workbench', view: 'records' })}>View records</a>;
    case 'feedback':
      return <a class="admin-action" aria-label={'Continue with this project, ' + project.name} href={managementBookmark(browserPath({ space, area: 'manage', view: 'help' }), { report: '1' })}>Continue with this project</a>;
  }
}

export function ProjectScoringLink({ project }: { project: string }): JSX.Element {
  return <a class="admin-action secondary" href={managementBookmark(browserPath({ space: 'service', area: 'manage', view: 'scoring' }), { from: project })}>Scoring options</a>;
}

export function BrowserProjects({ purpose, tool }: { purpose: PickerPurpose; tool?: string | null }): JSX.Element {
  const task = isBrowserEvidenceRoute(tool) ? tool : undefined;
  const [projects, setProjects] = useState<KnownProject[]>();
  const [problem, setProblem] = useState('');
  const [reload, setReload] = useState(0);
  useEffect(() => {
    let live = true;
    const session = currentSession();
    const current = () => live && session === currentSession();
    setProjects(undefined);
    setProblem('');
    const check = () => { if (!current()) throw Error('The project picker was closed.'); };
    void listProjects(check).then(items => {
      if (current()) setProjects(items);
    }, error => {
      if (current()) setProblem(workbenchReadProblem(error, 'opening Projects'));
    });
    return () => { live = false; };
  }, [reload]);

  const names = createNameResolver((projects ?? []).map(project => ({ kind: 'project', id: project.id, name: project.name })));
  const preferred = projects?.find(project => project.id === rememberedProject()) ?? (projects?.length === 1 ? projects[0] : undefined);
  const selected = purpose !== 'feedback' ? preferred : undefined;
  const heading = purpose + '-projects';
  return <section class="panel" aria-labelledby={heading}>
    <h2 id={heading}>{pickerTitles[purpose]}</h2>
    {problem ? <p role="alert">{problem} <button type="button" class="secondary" onClick={() => setReload(n => n + 1)}>Reload projects</button></p>
      : projects === undefined ? <p role="status">Loading projects…</p>
      : selected ? <ul class="admin-projects"><li>
        <strong>{names.resolve('project', selected.id).label}</strong>
        <div class="admin-project-actions">
          <ProjectLinks project={{ ...selected, name: names.resolve('project', selected.id).label }} purpose={purpose} task={task}/>
          {projects.length > 1 && <details>
            <summary>Choose another project</summary>
            <ul>{projects.filter(project => project.id !== selected.id).map(project => <li key={project.id}>
              <strong>{names.resolve('project', project.id).label}</strong>
              <ProjectLinks project={{ ...project, name: names.resolve('project', project.id).label }} purpose={purpose} task={task}/>
            </li>)}</ul>
          </details>}
        </div>
      </li></ul>
      : projects.length ? <ul class="admin-projects">{projects.map(project => <li key={project.id}>
        <strong>{names.resolve('project', project.id).label}</strong>
        <div class="admin-project-actions"><ProjectLinks project={{ ...project, name: names.resolve('project', project.id).label }} purpose={purpose} task={task} /></div>
      </li>)}</ul> : <p>{TERMS.noProjects}</p>}
  </section>;
}
