// SPDX-License-Identifier: Apache-2.0
// Projects: choose one, see what it searches, and change it. The browser gives
// this page its own address; VS Code shows it inside Indexes and sources.
import { type JSX } from 'preact';
import { useContext, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { TERMS } from '../../ui/src/terms';
import { observeBrowserIndexStatus, type CallResult } from './api';
import { describe, fromPreview, indexName, num, previewOf, ReviewedChange, type Reviewed, str, text, ui, type Rec } from './catalogChange';
import { indexedFiles, IndexFreshness, IndexState, sourceFolder, indexTarget, useIndexStatuses, useKeptPages, type IndexStatuses } from './catalogList';
import { allRules, unreadableRules, type GroupRuleDraft, type Item } from './catalogRequests';
import { ConcurrencyNote, useQueryConcurrency } from './concurrencyNote';
import { readableFolderPath } from './folderPicker';
import { indexActivity, indexStatusView } from './indexStatus';
import { newProjectId, OPS } from './operations';
import { BackLink, FolderPath, LoadFailure, MoreDetails, PageHead } from './pageParts';
import { PageVisible } from './pageVisibility';
import { Field, Panel } from './render';
import { concurrencyNote } from './scopeConcurrency';
import { currentSession } from './session';
import { WorkbenchExportControls } from './WorkbenchExportControls';

/** The browser opens one project's Workbench at its address. VS Code opens its own window. */
export type WorkbenchEntry = { href(project: string): string } | { open(project?: string): void };

export function OpenWorkbench({ entry, project }: { entry: WorkbenchEntry; project: string }): JSX.Element {
  return 'href' in entry ? <a class="admin-action" href={entry.href(project)}>Open Workbench</a>
    : <button type="button" onClick={() => entry.open(project || undefined)}>Open Workbench</button>;
}

const asProject = (project: ProjectRow): Reviewed => ({ kind: 'project', value: project.value });

type ProjectRow = { id: string; name: string; value: Rec; indexes: Rec[] };

/** Join the two catalog lists by ID. A project with no indexes stays in the list. */
export function projectRows(projects: readonly Item[], memberships: readonly Item[]): ProjectRow[] {
  return projects.filter(item => item.kind === 'project').map(item => {
    const { id, name } = describe(item);
    return { id, name, value: item.value,
      indexes: memberships.filter(row => row.kind === 'membership' && row.value.project_id === id).map(row => row.value) };
  }).sort((a, b) => a.name.localeCompare(b.name) || a.id.localeCompare(b.id));
}

const plural = (count: number) => count + (count === 1 ? ' index' : ' indexes');

/** What this project can search now, and what it cannot search yet. */
export function readinessLine(members: readonly { id: string; name: string }[], statuses: Pick<IndexStatuses, 'entries'>): string {
  if (members.length === 0) return 'No indexes yet.';
  let ready = 0;
  const waiting: string[] = [];
  for (const { id, name } of members) {
    const entry = statuses.entries.get(id);
    if (entry?.phase !== 'done') return `Checking ${plural(members.length)}…`;
    if (indexActivity(entry.result, entry.progress).searchable) ready += 1;
    else {
      const { readiness } = indexStatusView(entry.result, entry.progress);
      waiting.push(readiness === 'indexing' ? `${name} is still indexing.`
        : readiness === 'starting' ? `${name} is waiting for AIRK Service to start.`
        : readiness === 'waiting_memory' ? `${name} is waiting for memory.` : `${name} needs attention.`);
    }
  }
  return [`${ready} of ${plural(members.length)} ${members.length === 1 ? 'is' : 'are'} ready to search.`, ...waiting].join(' ');
}

/** Choose one index that the project does not have yet. Its enabled folders are read whole, with everything in them. */
function useIndexChoice(indexes: readonly Item[], members: readonly unknown[]) {
  const [indexId, choose] = useState('');
  const [reload, setReload] = useState(0);
  const choices = indexes.filter(item => item.kind === 'index' && item.value.tombstone !== true && !members.includes(item.value.id));
  const index = choices.find(item => item.value.id === indexId);
  const sources = useKeptPages({ kind: 'sources', indexId: indexId || null, reload, onRevision: () => undefined, skip: !index });
  const read = index !== undefined && sources.settled;
  const enabled = read ? sources.items.filter(item =>
    item.kind === 'source' && item.value.enabled === true && item.value.index_id === indexId) : [];
  return { indexId, choose, choices, index, sources, read, name: index ? indexName(index.value) : '',
    revision: read ? sources.header?.revision ?? null : null, again: () => setReload(value => value + 1),
    rules: enabled.map((item): GroupRuleDraft => ({ at: { index_id: indexId, source_root_id: text(item.value.id), path: '' }, mode: 'subtree' })),
    folders: enabled.map(item => readableFolderPath(str(item.value.canonical_path) ?? 'Folder unavailable')) };
}
type IndexChoice = ReturnType<typeof useIndexChoice>;

function IndexField({ choice, label }: { choice: IndexChoice; label: string }): JSX.Element {
  return <label class="field half">{label}
    <select value={choice.indexId} onChange={event => choice.choose(event.currentTarget.value)}>
      <option value="">Choose an index…</option>
      {choice.choices.map(item => <option key={text(item.value.id)} value={text(item.value.id)}>{indexName(item.value)}</option>)}
    </select>
  </label>;
}

function ChosenFolders({ choice, project }: { choice: IndexChoice; project: string }): JSX.Element {
  const { folders, index, name, read, sources } = choice;
  return <>
    {index && (sources.failed || sources.problem !== null)
      ? <LoadFailure what="folders" state={sources.state} problem={sources.problem} retry={choice.again} />
      : index && !read && <p role="status">Reading the folders in {name}…</p>}
    {folders.length === 1 && <p>{project} will be able to search this folder and its contents: <FolderPath value={folders[0]} /></p>}
    {folders.length > 1 && <><p>{project} will be able to search these folders and their contents:</p>
      <ul aria-label="Folders this project can search">{folders.map(folder => <li key={folder}><FolderPath value={folder} /></li>)}</ul></>}
    {read && folders.length === 0 && <p class="error">{name} has no folder that can be searched.</p>}
  </>;
}

function CreateProject({ indexes, onChanged, onCreated, onAddFolder, onCancel }: {
  indexes: readonly Item[]; onChanged(): void; onCreated(id: string, name: string): void; onAddFolder(): void; onCancel(): void;
}): JSX.Element {
  const [name, setName] = useState('');
  const project = useRef({ id: newProjectId(), name: '' }).current;
  const choice = useIndexChoice(indexes, []);
  if (choice.choices.length === 0) return <Panel title="Create a project">
    <p>A project searches at least one index, and there is no index yet.</p>
    <div class="actions"><button type="button" onClick={onAddFolder}>{TERMS.addFolder}</button>
      <button type="button" class="secondary" onClick={onCancel}>Cancel</button></div>
  </Panel>;
  return <Panel title="Create a project">
    <div class="form">
      <div class="row"><Field label="Project name" value={name} onInput={setName} /><IndexField choice={choice} label="First index" /></div>
      <ChosenFolders choice={choice} project={name.trim() || 'This project'} />
      <ReviewedChange key={choice.indexId} reviewLabel="Review new project" disabled={choice.revision === null || choice.rules.length === 0 || name.trim() === ''}
        why={name.trim() === '' ? 'Enter a name first.' : choice.indexId ? undefined : 'Choose an index first.'}
        draftOperation={OPS.catalogPreview} extract={fromPreview} confirm={null} applyLabel="Create project"
        about={choice.index ? [{ kind: 'index', value: choice.index.value }] : []} revision={choice.revision}
        onChanged={() => { choice.again(); onChanged(); }}
        makeDraft={(at = choice.revision) => {
          project.name = name.trim();
          return previewOf(at, { operation: 'create_group', id: project.id, name: project.name, rules: choice.rules });
        }}
        onApplied={() => onCreated(project.id, project.name)} onCancel={onCancel} />
    </div>
  </Panel>;
}

/** The rules of a project that its lists did not give completely. Saving them would lose the rest. */
const RULES_UNREAD = 'The folders of this project changed while this page read them. Choose Refresh, then try again.';

function AddIndex({ project, indexes, onChanged, onAdded, onAddFolder, onCancel }: {
  project: ProjectRow; indexes: readonly Item[]; onChanged(): void; onAdded(name: string): void; onAddFolder(): void; onCancel(): void;
}): JSX.Element {
  const concurrency = useQueryConcurrency();
  const members = project.indexes.map(row => row.index_id);
  const choice = useIndexChoice(indexes, members);
  const { indexId, index, name, rules, revision } = choice;
  const held = allRules(project.value, project.indexes);
  if (choice.choices.length === 0) return <Panel title={`Add an index to ${project.name}`}>
    <p>{indexes.length ? 'Every index is already in this project.' : 'There is no index to add yet.'}</p>
    <div class="actions"><button type="button" onClick={onAddFolder}>{TERMS.addFolder}</button>
      <button type="button" class="secondary" onClick={onCancel}>Cancel</button></div>
  </Panel>;
  return <Panel title={`Add an index to ${project.name}`}>
    <div class="form">
      <div class="row"><IndexField choice={choice} label="Index to add" /></div>
      <ChosenFolders choice={choice} project={project.name} />
      {held === null && <p class="error">{RULES_UNREAD}</p>}
      {index && concurrency !== null && <ConcurrencyNote text={concurrencyNote({ indexes: members.length + 1, atLeast: false, concurrency, subject: 'set' })} />}
      <ReviewedChange key={indexId} reviewLabel="Review adding this index" why={indexId ? undefined : 'Choose an index first.'}
        disabled={rules.length === 0 || held === null || revision === null}
        draftOperation={OPS.catalogPreview} extract={fromPreview} confirm={null} applyLabel="Add to project" target={`${name} to ${project.name}`}
        about={[asProject(project), ...index ? [{ kind: 'index' as const, value: index.value }] : []]} revision={revision}
        onChanged={() => { choice.again(); onChanged(); }}
        makeDraft={(at = revision) => held === null ? null : previewOf(at, {
          operation: 'set_group_rules', id: project.id, expected_scope_revision: num(project.value.scope_revision), rules: [...held, ...rules],
        })}
        onApplied={() => onAdded(name)} onCancel={onCancel} />
    </div>
  </Panel>;
}

function ProjectSettings({ project, members, revision, onChanged, onBack, onRenamed, onDeleted }: {
  project: ProjectRow; members: readonly string[]; revision: number | null;
  onChanged(): void; onBack(): void; onRenamed(name: string): void; onDeleted(): void;
}): JSX.Element {
  const [name, setName] = useState('');
  const [deleting, setDeleting] = useState(false);
  const definition = num(project.value.definition_revision);
  return <>
    <BackLink to={project.name} onClick={onBack} />
    <PageHead title={`Project settings · ${project.name}`} />
    <Panel title="Rename">
      <div class="form">
        <div class="row"><Field label="New name" value={name} onInput={setName} />
        <ReviewedChange reviewLabel="Review rename" disabled={name.trim() === ''} why="Enter a new name first."
          draftOperation={OPS.catalogPreview} extract={fromPreview} confirm={null} applyLabel="Rename project"
          about={[asProject(project)]} revision={revision} onChanged={onChanged}
          makeDraft={(at = revision) => previewOf(at, { operation: 'rename_project', id: project.id, expected_definition_revision: definition, name: name.trim() })}
          onApplied={() => onRenamed(name.trim())} /></div>
      </div>
    </Panel>
    {deleting ? <Panel title={`Delete ${project.name}`}>
      <p>The Workbench and your agents can no longer search through this project. Its indexes and their data stay.</p>
      <dl class="summary"><dt>Indexes that stay</dt><dd>{members.length ? members.join(', ') : 'None. This project is empty.'}</dd></dl>
      <ReviewedChange auto reviewLabel="Review deletion" draftOperation={OPS.catalogPreview} extract={fromPreview}
        confirm={project.name} applyLabel="Delete project"
        about={[asProject(project)]} revision={revision} onChanged={onChanged}
        makeDraft={(at = revision) => previewOf(at, { operation: 'delete_project', id: project.id, expected_definition_revision: definition,
          expected_scope_revision: num(project.value.scope_revision), expected_defaults_revision: num(project.value.defaults_revision) })}
        onApplied={onDeleted} onCancel={() => setDeleting(false)} />
    </Panel> : <Panel title="Delete">
      <p>Deleting a project removes it from the Workbench. Its indexes and their data stay.</p>
      <div class="actions"><button type="button" class="secondary" onClick={() => setDeleting(true)}>Review deletion</button></div>
    </Panel>}
  </>;
}

type Open = { view: 'project' | 'create' | 'add' | 'settings' } | { view: 'remove'; index: string };

export function ProjectsPage(props: {
  /** The project a link asked for. `seq` changes when a link asks again. */
  wanted?: string | null;
  seq?: number;
  /** The project opened last, shown first when no link names one. */
  preferred?: string | null;
  workbench?: WorkbenchEntry;
  onOpenIndex(id: string): void;
  onAddFolder(): void;
  /** Something changed that a neighbouring index list also shows. */
  onChanged?(): void;
  readIndexStatus?(id: string): Promise<CallResult>;
}): JSX.Element {
  const [reload, setReload] = useState(0);
  const [chosen, setChosen] = useState(props.wanted ?? null);
  const [open, setOpen] = useState<Open>({ view: 'project' });
  const [notice, setNotice] = useState('');
  /** What the open panel is about. */
  const [subject, setSubject] = useState<{ id: string; name: string; member?: string }>();
  useEffect(() => { if (props.wanted) { setChosen(props.wanted); setOpen({ view: 'project' }); } }, [props.seq, props.wanted]);
  // Another page may have changed the projects since this one was last open.
  const opened = useRef(props.seq);
  useEffect(() => {
    if (opened.current === props.seq) return;
    opened.current = props.seq;
    setReload(value => value + 1);
  }, [props.seq]);
  const read = { reload, onRevision: () => undefined };
  const projects = useKeptPages({ kind: 'projects', ...read });
  const memberships = useKeptPages({ kind: 'memberships', ...read });
  const indexes = useKeptPages({ kind: 'indexes', ...read });
  const rows = projects.rows && memberships.rows ? projectRows(projects.rows, memberships.rows) : null;
  const project = rows?.find(row => row.id === chosen) ?? rows?.find(row => row.id === props.preferred) ?? rows?.[0];
  const indexOf = (id: unknown) => indexes.rows?.find(item => item.value.id === id);
  const members = (project?.indexes ?? []).map(value => {
    const item = indexOf(value.index_id);
    return { id: text(value.index_id), name: item ? indexName(item.value) : 'Name unavailable', item };
  });
  const visible = useContext(PageVisible);
  const statuses = useIndexStatuses(visible && indexes.rows ? members.flatMap(row => row.item ? [indexTarget(row.item.value)] : []) : [],
    currentSession(), reload, props.readIndexStatus ?? observeBrowserIndexStatus);
  const refresh = (): void => setReload(value => value + 1);
  const done = (message: string): void => {
    setNotice(message);
    setOpen({ view: 'project' });
    refresh();
    props.onChanged?.();
  };
  const start = (next: Open): void => {
    setNotice('');
    setSubject(project && { id: project.id, name: project.name, member: next.view === 'remove' ? members.find(row => row.id === next.index)?.name : undefined });
    setOpen(next);
  };
  // Somebody else can remove what an open panel is about. The panel closes, and never continues with another project.
  useLayoutEffect(() => {
    if (!rows || !subject || open.view === 'project' || open.view === 'create') return;
    const row = rows.find(value => value.id === subject.id);
    if (row && (open.view !== 'remove' || row.indexes.some(member => member.index_id === open.index))) return;
    setOpen({ view: 'project' });
    setNotice(row ? `${subject.member} is no longer in ${subject.name}. Nothing was changed.` : `${subject.name} is no longer in AIRK. Nothing was changed.`);
  });
  // A panel opened below the page head takes the keyboard with it.
  const panel = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (open.view !== 'project') (panel.current?.querySelector<HTMLElement>('input, select, button:not([disabled])') ?? panel.current)?.focus();
  }, [open]);

  const failed = [projects, memberships, indexes].find(list => list.failed || list.problem !== null);
  const loading = !failed && (rows === null || indexes.rows === null);
  const revision = projects.revision;
  const head = <PageHead title={TERMS.projects}>
    <button type="button" class="secondary" disabled={loading} onClick={() => { setNotice(''); refresh(); }}>Refresh</button>
  </PageHead>;
  if (failed) return <>{head}<LoadFailure what={failed === indexes ? 'indexes' : 'projects'} state={failed.state} problem={failed.problem} retry={refresh} /></>;
  if (loading) return <>{head}<Panel title="Project">
    <div class="actions project-pick"><select disabled aria-label="Project"><option>Loading projects…</option></select>
      <button type="button" class="secondary" disabled>Create project</button><button type="button" disabled>Open Workbench</button></div>
    <p role="status">Loading projects…</p>
  </Panel></>;
  if (open.view === 'create') return <>{head}<div ref={panel} class="page-panel" tabIndex={-1}>
    <CreateProject indexes={indexes.rows ?? []} onChanged={refresh} onAddFolder={props.onAddFolder} onCancel={() => start({ view: 'project' })}
      onCreated={(id, name) => { setChosen(id); done(`${name} was created.`); }} /></div></>;
  if (!project) return <>{head}
    {notice && <p role="status">{notice}</p>}
    <section class="airk-empty-state"><h3>No projects yet</h3>
      <p>A project is created when you add a folder. The Workbench and your agents search projects.</p>
      <div class="actions"><button type="button" onClick={props.onAddFolder}>{TERMS.addFolder}</button>
        <button type="button" class="secondary" onClick={() => start({ view: 'create' })}>Create project</button></div>
    </section></>;
  if (open.view === 'settings') return <ProjectSettings key={project.id} project={project} members={members.map(row => row.name)} revision={revision} onChanged={refresh}
    onBack={() => start({ view: 'project' })} onRenamed={name => done(`The project is now named ${name}.`)}
    onDeleted={() => { setChosen(null); done(`${project.name} was deleted. Its indexes and their data stay.`); }} />;
  const removing = open.view === 'remove' ? members.find(row => row.id === open.index) : undefined;
  const held = allRules(project.value, project.indexes);
  const unreadable = unreadableRules(project.indexes);
  const left = held?.filter(rule => rule.at.index_id !== removing?.id);
  return <>{head}
    <Panel title="Project">
      <div class="actions project-pick">
        <select aria-label="Project" value={project.id} onChange={event => { setChosen(event.currentTarget.value); start({ view: 'project' }); }}>
          {rows!.map(row => <option key={row.id} value={row.id}>{row.name}{rows!.length > 1 ? ` · ${plural(row.indexes.length)}` : ''}</option>)}
        </select>
        <button type="button" class="secondary" onClick={() => start({ view: 'create' })}>Create project</button>
        {props.workbench && (members.length ? <OpenWorkbench entry={props.workbench} project={project.id} />
          : <><button type="button" disabled>Open Workbench</button><span class="why">Add an index first.</span></>)}
      </div>
      <p role="status">{notice && <>{notice} </>}{unreadable ?? readinessLine(members, statuses)}</p>
    </Panel>
    <div ref={panel} class="page-panel" tabIndex={-1}>
      {open.view === 'add' && <AddIndex project={project} indexes={indexes.rows ?? []} onChanged={refresh} onAddFolder={props.onAddFolder}
        onAdded={name => done(`${name} was added to ${project.name}.`)} onCancel={() => start({ view: 'project' })} />}
      {removing && <Panel title={`Remove ${removing.name} from ${project.name}`}>
        <p>Searches in {project.name} stop reading this index. The index and its data stay, and other projects can still use it.</p>
        {!left ? <p class="error" role="alert">{RULES_UNREAD}</p>
          : !left.some(rule => rule.mode !== 'exclude') ? <><p>A project needs at least one index. To stop using {project.name}, delete it in Project settings.</p>
            <div class="actions"><button type="button" onClick={() => start({ view: 'settings' })}>Project settings</button>
              <button type="button" class="secondary" onClick={() => start({ view: 'project' })}>Cancel</button></div></>
          : <ReviewedChange key={removing.id} auto reviewLabel="Review removal" draftOperation={OPS.catalogPreview} extract={fromPreview}
          confirm={project.name} applyLabel="Remove index" target={`${removing.name} from ${project.name}`}
          about={[asProject(project)]} revision={revision} onChanged={refresh}
          makeDraft={(at = revision) => previewOf(at, { operation: 'set_group_rules', id: project.id,
            expected_scope_revision: num(project.value.scope_revision), rules: left })}
          onApplied={() => done(`${removing.name} was removed from ${project.name}. The index and its data stay.`)} onCancel={() => start({ view: 'project' })} />}
      </Panel>}
    </div>
    <Panel title="Member indexes">
      {members.length ? ui.CompactTable({ label: 'Member indexes', rows: members, key: row => row.id, columns: [
        { label: 'Index', cell: row => row.item ? <button type="button" class="link" onClick={() => props.onOpenIndex(row.id)}>{row.name}</button> : row.name },
        { label: 'Source folder', cell: row => sourceFolder(row.item) },
        { label: 'Status', cell: row => row.item ? <><IndexState id={row.id} statuses={statuses} repair={() => props.onOpenIndex(row.id)} />{' '}<IndexFreshness id={row.id} statuses={statuses} /></> : 'Not found' },
        { label: 'Files', cell: row => indexedFiles(row.id, statuses) },
        { label: 'Action', cell: row => <button type="button" class="link" aria-label={`Remove ${row.name}…`}
          onClick={() => start({ view: 'remove', index: row.id })}>Remove…</button> },
      ] }) : <p>This project has no indexes, so there is nothing to search yet.</p>}
      <div class="actions">
        <button type="button" class={members.length ? 'secondary' : ''} onClick={() => start({ view: 'add' })}>Add index</button>
        <button type="button" class="secondary" onClick={() => start({ view: 'settings' })}>Project settings</button>
      </div>
      <MoreDetails filename="airk-projects.json" value={{ projects: projects.exportPages, memberships: memberships.exportPages }}>
        <WorkbenchExportControls kind="catalog" pages={projects.exportPages} />
      </MoreDetails>
    </Panel>
  </>;
}
