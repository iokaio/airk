// SPDX-License-Identifier: Apache-2.0
import { useRef, useState } from 'preact/hooks';
import type { AgentCli, AgentSkillInventory, PermissionChange, PermissionLevel, PermissionReview, SkillAction, SkillFailure, SkillMutationResult, SkillRow } from '../../contracts-gen/i3';
import { callProject } from './api';
import { browserResult, listProjects, type KnownProject } from './projectSpace';
import { browserPath, PICKER } from './browserRoutes';

const agents: readonly AgentCli[] = ['claude','codex','copilot','grok','agy','gemini'];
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

export function AgentProfiles({project}: {project?: string}) {
  const [agent,setAgent] = useState<AgentCli>('claude');
  const [permission,setPermission] = useState<PermissionReview>();
  const [level,setLevel] = useState<PermissionLevel>('full_access');
  const [inventory,setInventory] = useState<AgentSkillInventory>();
  const [error,setError] = useState('');
  const [busy,setBusy] = useState(false);
  const [offline,setOffline] = useState(!project);
  const [failure,setFailure] = useState<SkillFailure>();
  const sequence = useRef(0);
  function choose(id: AgentCli) {
    sequence.current++;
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
    void operate(async (project,ticket) => {
      const next = browserResult(await callProject(project,'workbench.permission.update',{agent,change,action_token:permission.action_token,expected_revision:permission.policy.settings_revision})) as PermissionReview;
      if (next?.policy?.agent !== agent) throw Error('The helper could not confirm this agent.');
      if (ticket === sequence.current) {setPermission(next); setLevel(next.requested.level);}
    });
  }
  function changeSkill(row: SkillRow, action: SkillAction) {
    if (action === 'restore' || !row.actions.includes(action)) return;
    void operate(async (project,ticket) => {
      const next = readSkillResult(browserResult(await callProject(project,'workbench.skills.change',{agent,skill:row.skill,action,expected_revision:row.revision})));
      if (next?.agent !== agent || !Array.isArray(next.skills)) throw Error('The helper did not confirm the skill change. Refresh its status.');
      if (ticket === sequence.current) setInventory(next);
    });
  }
  return <section class="panel" aria-label="Agent profiles"><h2>Agent profiles</h2>
    <label>Agent<select value={agent} onChange={e => choose(e.currentTarget.value as AgentCli)}>
      {agents.map(id => <option key={id} value={id}>{id}</option>)}</select></label>
    {project && <button type="button" disabled={busy} onClick={review}>Review profile</button>}
    {error && <p role="alert">{error}</p>}
    {failure && <div role="alert"><p>{failure.code} · {failure.detail}</p>{failure.uncertain && <p>Publication is unconfirmed. Review the retained files before trying again.</p>}
      {failure.recovery_locations.map(path => <p key={path}><code>{path}</code></p>)}</div>}
    {offline && <><p>Open the project with its user-started Workbench helper to manage profiles here, or inspect this agent with the local commands below.</p>
      {!project && <a href={PICKER}>Open a project space</a>}
      <pre>{'airk agents skills list --agent ' + agent + '\nairk settings permission ' + agent + ' show'}</pre></>}
    {offline && permission && <pre>{[
      'airk settings permission ' + agent + ' ' + level.replaceAll('_','-') + ' --expected-revision ' + permission.policy.settings_revision,
      ...(permission.policy.saved_level ? ['airk settings permission ' + agent + ' clear --expected-revision ' + permission.policy.settings_revision] : []),
      'airk settings permission ' + agent + (permission.policy.full_access_acknowledged ? ' revoke-full-access' : ' acknowledge-full-access --accept-risk') + ' --expected-revision ' + permission.policy.settings_revision,
    ].join('\n')}</pre>}
    {permission && <fieldset disabled={busy || offline}><legend>Saved permission</legend>
      <p>Source: {permission.requested.source}. Effective: {permission.effective ? labels[permission.effective] : 'Unavailable'}.</p>
      <select aria-label="Saved permission level" value={level} onChange={e => setLevel(e.currentTarget.value as PermissionLevel)}>
        {Object.entries(labels).map(([value,label]) => <option key={value} value={value}>{label}</option>)}</select>
      <button type="button" onClick={() => changePermission({action:'save',level})}>Save level</button>
      {permission.policy.saved_level && <button type="button" onClick={() => changePermission({action:'clear'})}>Clear saved level</button>}
      {permission.policy.full_access_acknowledged ? <button type="button" onClick={() => changePermission({action:'revoke_full_access'})}>Revoke acknowledgement</button>
        : <><p>{permission.warning}</p><button type="button" onClick={() => changePermission({action:'acknowledge_full_access'})}>I acknowledge the Full access risk</button></>}
    </fieldset>}
    {inventory && <><h3>Activity skills</h3><p>{inventory.executable || 'CLI not detected'}</p><p><code>{inventory.home}</code> · Read by {inventory.readers.join(', ')}</p>
      <table><thead><tr><th>Activity</th><th>Installed</th><th>Release</th><th>Actions</th></tr></thead>
        <tbody>{inventory.skills.map(row => <tr key={row.skill}><td>{row.activity}</td><td>{row.status.replaceAll('_',' ')} {row.installed_release}</td>
          <td>{row.release}</td><td>{row.detail && <p>{row.detail}</p>}{row.actions.map(action => offline || action === 'restore'
            ? <code key={action}>{'airk agents skills ' + action + ' --agent ' + agent + ' --skill ' + row.skill + ' --expected-revision ' + row.revision}</code>
            : <button type="button" key={action} disabled={busy} onClick={() => changeSkill(row,action)}>{action}</button>)}</td></tr>)}</tbody></table></>}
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
      setError(known.length ? '' : 'No project spaces are configured.');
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
