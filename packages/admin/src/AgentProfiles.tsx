// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { presentationComponents } from '../../ui/src/presentation';
import { agentName } from './agents';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type { AgentCli, AgentSkillInventory, PermissionChange, PermissionLevel, PermissionReview, SkillAction, SkillFailure, SkillMutationResult, SkillRow } from '../../contracts-gen/i3';
import { AGENT_CATALOG } from '../../contracts-gen/i3.agent-catalog';
import { callProject } from './api';
import { browserResult, listProjects, type KnownProject } from './projectSpace';
import { browserPath, PROJECTS } from './browserRoutes';

const ui = presentationComponents<JSX.Element>(h);
const states = {
  absent: 'Available to install', current: 'Current', outdated: 'Update available', locally_modified: 'Changed locally',
  unmanaged: 'Installed outside AIRK', removed: 'Removed', unavailable: 'Unavailable',
};
const sources = { factory: 'Default setting', saved: 'Saved setting', draft: 'This review' };

const agents = AGENT_CATALOG.windows.filter(agent => agent.launch_workbench && agent.manage_skills)
  .map(agent => agent.id as AgentCli);
const labels: Record<PermissionLevel, string> = { full_access: 'Full access', automatic: 'Auto', ask_before_editing: 'Ask before editing' };

class SkillRefused extends Error {
  constructor(readonly failure: SkillFailure) { super(failure.detail); }
}

function readSkillResult(value: unknown): AgentSkillInventory {
  if (!value || typeof value !== 'object') throw Error('The helper returned an invalid skills result.');
  const result = value as SkillMutationResult;
  if ('skill_error' in result) throw new SkillRefused(result.skill_error);
  return result;
}

export type EditorAgentProfiles = {
  ready: boolean;
  observations(agent: AgentCli): { permission?: PermissionReview; inventory?: AgentSkillInventory; receipt?: unknown; failed?: boolean };
  inspect(agent: AgentCli): void;
  changePermission(agent: AgentCli, revision: string, change: PermissionChange): void;
  changeSkill(agent: AgentCli, row: SkillRow, action: SkillAction): void;
};

type ProfileReview = { kind: 'permission'; change: PermissionChange; revision: string }
  | { kind: 'skill'; row: SkillRow; action: SkillAction };

export function AgentProfiles({ project, editor, selectedAgent }: {
  project?: string;
  editor?: EditorAgentProfiles;
  selectedAgent?: AgentCli;
}) {
  const [agent,setAgent] = useState<AgentCli>(selectedAgent ?? 'claude');
  const [browserPermission,setPermission] = useState<PermissionReview>();
  const [level,setLevel] = useState<PermissionLevel>('full_access');
  const [browserInventory,setInventory] = useState<AgentSkillInventory>();
  const [error,setError] = useState('');
  const [busy,setBusy] = useState(false);
  const [offline,setOffline] = useState(!project);
  const [failure,setFailure] = useState<SkillFailure>();
  const sequence = useRef(0);
  const [pendingReview, setReview] = useState<ProfileReview>();
  const trigger = useRef<HTMLButtonElement>();
  const confirm = useRef<HTMLButtonElement>(null);
  const observed = editor?.observations(agent);
  const permission = editor ? observed?.permission : browserPermission;
  const inventory = editor ? observed?.inventory : browserInventory;
  const blocked = editor ? !editor.ready : busy || offline;
  useLayoutEffect(() => { if (permission) setLevel(permission.requested.level); }, [permission?.policy.settings_revision, agent]);
  useLayoutEffect(() => { if (pendingReview) confirm.current?.focus(); }, [pendingReview]);
  function closeReview() { setReview(undefined); trigger.current?.focus(); }
  function stage(event: JSX.TargetedMouseEvent<HTMLButtonElement>, review: ProfileReview) {
    trigger.current = event.currentTarget;
    setReview(review);
  }
  function choose(id: AgentCli) {
    sequence.current++;
    setReview(undefined);
    setAgent(id); setFailure(undefined); setPermission(undefined); setInventory(undefined); setError(''); setBusy(false); setOffline(!project);
  }
  async function operate(work: (project: string, ticket: number) => Promise<void>) {
    if (!project || busy) return;
    const ticket = ++sequence.current;
    setBusy(true); setError(''); setFailure(undefined);
    try { await work(project,ticket); }
    catch (e) {
      if (ticket !== sequence.current) return;
      if (e instanceof SkillRefused) setFailure(e.failure);
      else { setError(e instanceof Error ? e.message : 'The helper could not confirm this operation.'); setOffline(true); }
    }
    finally { if (ticket === sequence.current) setBusy(false); }
  }
  function review() {
    if (editor) { editor.inspect(agent); return; }
    void operate(async (project,ticket) => {
      const [skills,pref] = await Promise.all([
        callProject(project,'workbench.skills.list',{agent}).then(browserResult),
        callProject(project,'workbench.permission.review',{agent}).then(browserResult),
      ]);
      const rows = readSkillResult(skills), policy = pref as PermissionReview;
      if (rows?.agent !== agent || policy?.policy?.agent !== agent || !Array.isArray(rows.skills)) throw Error('Agent inventory changed. Refresh the selected agent.');
      if (ticket !== sequence.current) return;
      setInventory(rows); setPermission(policy); setLevel(policy.requested.level); setOffline(false);
    });
  }
  function changePermission(change: PermissionChange) {
    if (!permission) return;
    if (editor) { editor.changePermission(agent, permission.policy.settings_revision, change); return; }
    void operate(async (project,ticket) => {
      const next = browserResult(await callProject(project,'workbench.permission.update',{agent,change,action_token:permission.action_token,expected_revision:permission.policy.settings_revision})) as PermissionReview;
      if (next?.policy?.agent !== agent) throw Error('The helper could not confirm this agent.');
      if (ticket === sequence.current) {setPermission(next); setLevel(next.requested.level);}
    });
  }
  function changeSkill(row: SkillRow, action: SkillAction) {
    if (!row.actions.includes(action)) return;
    if (editor) { editor.changeSkill(agent, row, action); return; }
    if (action === 'restore') return;
    void operate(async (project,ticket) => {
      const next = readSkillResult(browserResult(await callProject(project,'workbench.skills.change',{agent,skill:row.skill,action,expected_revision:row.revision})));
      if (next?.agent !== agent || !Array.isArray(next.skills)) throw Error('The helper did not confirm the skill change. Refresh its status.');
      if (ticket === sequence.current) setInventory(next);
    });
  }
  const permissionLabels = {
    save: 'Save permission', clear: 'Use the default permission', acknowledge_full_access: 'Acknowledge Full access risk',
    revoke_full_access: 'Revoke Full access acknowledgement',
  };
  const skillLabels = { install: 'Install', update: 'Update', remove: 'Remove', restore: 'Restore' };
  const reviewLabel = pendingReview?.kind === 'permission' ? permissionLabels[pendingReview.change.action]
    : pendingReview ? skillLabels[pendingReview.action] + ' ' + pendingReview.row.activity : undefined;
  const stagePermission = (event: JSX.TargetedMouseEvent<HTMLButtonElement>, change: PermissionChange) => {
    if (permission) stage(event, { kind: 'permission', change, revision: permission.policy.settings_revision });
  };
  return <section class="panel" aria-label="Agent profiles"><h2>{selectedAgent ? `${agentName(agent)} settings` : 'Agent profiles'}</h2>
    {!selectedAgent && <label>Agent<select value={agent} onChange={e => choose(e.currentTarget.value as AgentCli)}>
      {agents.map(id => <option key={id} value={id}>{agentName(id)}</option>)}</select></label>
    }
    {selectedAgent && <h3>Skills</h3>}
    {(project || editor) && <button type="button" disabled={editor ? !editor.ready : busy} onClick={review}>Check skills and permissions</button>}
    {observed?.failed && <p role="alert">AIRK could not confirm the profile action. Check the agent again before changing settings.</p>}
    {observed?.receipt !== undefined && ui.TechnicalDetails({ filename: 'airk-agent-profile.json', value: observed.receipt })}
    {error && <p role="alert">AIRK could not complete the profile action. Check the selected agent and try again.</p>}
    {(error || failure) && ui.TechnicalDetails({ filename: 'airk-agent-profile.json', value: { error, failure } })}
    {failure && <div role="alert"><p>AIRK could not finish changing this skill.</p>
      {failure.uncertain && <p>Check the current skill before trying again.</p>}</div>}
    {!editor && offline && <><p>Open the project with its Workbench helper running to review skills and permissions.</p>
      {!project && <a href={PROJECTS}>Open a project</a>}</>}
    {selectedAgent && <h3>Policy</h3>}
    {permission && <fieldset disabled={blocked}><legend>Saved permission</legend>
      <p>{sources[permission.requested.source]}. Effective permission is {permission.effective ? labels[permission.effective] : 'unavailable'}.</p>
      <select aria-label="Saved permission level" value={level} onChange={e => setLevel(e.currentTarget.value as PermissionLevel)}>
        {Object.entries(labels).map(([value,label]) => <option key={value} value={value}>{label}</option>)}</select>
      <button type="button" onClick={event => stagePermission(event, { action: 'save', level })}>Review permission</button>
      {permission.policy.saved_level && <button type="button" onClick={event => stagePermission(event, { action: 'clear' })}>Review default permission</button>}
      {permission.policy.full_access_acknowledged ? <button type="button" onClick={event => stagePermission(event, { action: 'revoke_full_access' })}>Review revoking acknowledgement</button>
        : <><button type="button" onClick={event => stagePermission(event, { action: 'acknowledge_full_access' })}>Review Full access risk</button></>}
    </fieldset>}
    {inventory && <><h3>Activity skills</h3><p>{inventory.readers.filter(id => id !== 'gemini').map(agentName).join(', ')}</p>
      <table><thead><tr><th>Activity</th><th>Installed</th><th>Release</th><th>Actions</th></tr></thead>
        <tbody>{inventory.skills.map(row => <tr key={row.skill}><td>{row.activity}</td><td>{states[row.status]} {row.installed_release}</td>
          <td>{row.release}</td><td>{row.actions.map(action => !editor && (offline || action === 'restore')
            ? <span key={action}>Review this skill in the local agent profile.</span>
            : <button type="button" key={action} disabled={blocked} onClick={event => stage(event, { kind: 'skill', row, action })}>Review {skillLabels[action].toLowerCase()}</button>)}</td></tr>)}</tbody></table></>}
    {pendingReview && <section class="panel">
      <h3>{reviewLabel} for {agentName(agent)}</h3>
      {pendingReview.kind === 'permission' && permission
        ? <p>{pendingReview.change.action === 'save'
          ? `Change the saved permission from ${labels[permission.requested.level]} to ${labels[pendingReview.change.level]}.`
          : pendingReview.change.action === 'acknowledge_full_access'
            ? 'Full access lets this agent edit files and run commands without asking.'
            : pendingReview.change.action === 'clear'
              ? 'Use the default permission for future runs with this agent.'
              : 'Full access will require acknowledgement before a future run.'}</p>
        : <p>This changes the selected activity skill in this agent profile.</p>}
      <div class="actions">
        <button ref={confirm} type="button" disabled={blocked || pendingReview.kind === 'permission' && pendingReview.revision !== permission?.policy.settings_revision}
          onClick={() => {
            if (pendingReview.kind === 'skill') changeSkill(pendingReview.row, pendingReview.action);
            else changePermission(pendingReview.change);
            closeReview();
          }}>{reviewLabel}</button>
        <button type="button" class="secondary" onClick={closeReview}>Cancel</button>
      </div>
    </section>}
    {!editor && (inventory || permission) && ui.TechnicalDetails({ filename: 'airk-agent-profile.json', value: { inventory, permission } })}
  </section>;
}

export function AdminAgentProfiles() {
  const [projects, setProjects] = useState<KnownProject[]>([]);
  const [project, setProject] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  async function loadProjects() {
    setBusy(true);
    try {
      const known = await listProjects(() => {});
      setProjects(known);
      setError(known.length ? '' : 'No projects are available.');
    } catch (e) {
      setError(e instanceof Error ? e.message : 'Project spaces are unavailable.');
    } finally { setBusy(false); }
  }
  return <><div class="row">
    <button type="button" disabled={busy} onClick={() => void loadProjects()}>Find a project helper</button>
    {projects.length > 0 && <label>Project space<select value={project} onChange={event => setProject(event.currentTarget.value)}>
      <option value="">Choose a project</option>
      {projects.map(row => <option key={row.id} value={row.id}>{row.name}</option>)}</select></label>}
    {project && <a href={browserPath({ space: project, area: 'manage', view: 'agent-settings' })}>Manage profiles in this project</a>}
    {error && <p role="status">{error}</p>}
  </div><AgentProfiles /></>;
}
