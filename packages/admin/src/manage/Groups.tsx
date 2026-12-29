// SPDX-License-Identifier: Apache-2.0
// Saved groups: named sets of locations in approved folders.
import type { JSX } from 'preact';
import { useState } from 'preact/hooks';
import { quote } from '../../../ui/src/evidence/command';
import type { Shell } from '../../../ui/src/evidence/host';
import type { GroupRule } from '../catalogRequests';
import { Icon } from '../icons';
import { hasDraft, useDraft } from '../kept';
import { newProjectId } from '../operations';
import { pageHost, thisShell } from '../pageHost';
import { LIST, type PageProps } from './AdminPage';
import { readSources, sameLocation, type Folder, type Group } from './catalog';
import { oneStep, review, type Applied, type Reviewed } from './change';
import { Defaults } from './Defaults';
import { MissingExclusionsNote, useExclusionNotes, type ExclusionNote } from './MissingExclusions';
import { PathForm } from './paths';
import { Button, CopyButton, Field, Notice, Pill, plural, Review, Trouble, useAction, useRead, useSent } from './parts';

type Rule = Pick<GroupRule, 'at' | 'mode'> & { review?: string | null };
const MODES: Record<GroupRule['mode'], string> = { repository: 'This repository', subtree: 'Include subtree', exclude: 'Exclude subtree' };

/** One command line for this computer's usual shell. */
export const searchCommand = (group: string, shell: Shell): string => `airk search "words to find" --in ${quote('group:' + group, shell)}`;
export function summary(rules: readonly Pick<GroupRule, 'mode'>[]): string {
  const of = (mode: GroupRule['mode']) => rules.filter(rule => rule.mode === mode).length;
  const parts = [of('repository') && plural(of('repository'), 'repository', 'repositories'), of('subtree') && plural(of('subtree'), 'folder')].filter(Boolean).join(' + ');
  return parts + (of('exclude') ? ` · ${plural(of('exclude'), 'exclusion')}` : '');
}

export function Groups(props: PageProps): JSX.Element {
  const { catalog, view, show } = props;
  if (view.name === 'group') {
    const group = catalog.groups.find(item => item.id === view.group) ?? null;
    if (view.group !== null && group === null) return <Notice action={<Button look="link" onClick={() => show(LIST)}>All groups</Button>}>This group no longer exists.</Notice>;
    return <Editor key={view.group ?? 'new'} {...props} group={group} />;
  }
  return <GroupList {...props} />;
}

function GroupList(props: PageProps): JSX.Element {
  const { catalog, show } = props;
  const notes = useExclusionNotes(catalog, 'groups');
  return <>
    <header class="page-head"><div><h2 tabIndex={-1}>Saved groups</h2><p class="muted">Use a group for a search or a client default. Group edits never enable folders for MCP.</p></div>
      <Button icon="plus" disabled={catalog.folders.length === 0} onClick={() => show({ name: 'group', group: null })}>New group</Button></header>
    {catalog.groups.length === 0 ? <section class="card first"><span class="tile large"><Icon name="group" size={36} /></span><h2>No groups yet</h2>
      <p>{catalog.folders.length === 0 ? 'Add a folder first. A group then names the parts of it that belong together.' : 'A group names folders and repositories that you search together.'}</p></section>
      : <ul class="cards">{catalog.groups.map(group => <Card key={group.id} {...props} group={group} missing={notes.get(group.id)} />)}</ul>}
  </>;
}

function Rules({ rules, folders, onRemove }: { rules: readonly Rule[]; folders: readonly Folder[]; onRemove?(rule: Rule): void }): JSX.Element {
  const names = new Map(folders.map(folder => [folder.id, folder.name]));
  return <div class="scroll"><table class="rules"><thead><tr><th scope="col">Indexed folder</th><th scope="col">Relative path</th><th scope="col">Selection</th>{onRemove && <th scope="col"><span class="hidden-text">Actions</span></th>}</tr></thead>
    <tbody>{rules.map(rule => <tr key={rule.at.source_root_id + rule.at.path + rule.mode} class={rule.mode}>
      <td><Icon name="folder" /> {names.get(rule.at.index_id) ?? 'Removed folder'}</td>
      <td class="mono"><Icon name={rule.mode === 'repository' ? 'branch' : 'folder'} /> {rule.at.path || 'The whole folder'}</td>
      <td><Pill tone={rule.mode === 'exclude' ? 'wait' : 'good'}>{MODES[rule.mode]}</Pill>{rule.review && <> <Pill tone="bad">Needs review</Pill></>}</td>
      {onRemove && <td><Button look="link" label={`Remove ${rule.at.path || 'the whole folder'}`} onClick={() => onRemove(rule)}>Remove</Button></td>}</tr>)}</tbody></table></div>;
}

function Card({ catalog, group, missing, show, go, reload }: PageProps & { group: Group; missing: ExclusionNote | undefined }): JSX.Element {
  const [open, setOpen] = useState(leftOpen(group.id)), [defaults, setDefaults] = useState(false), [removing, setRemoving] = useState<Reviewed | null>(null), work = useAction(), renaming = useSent<Applied>();
  const renamed = `rename/${group.id}`, draft = useDraft(renamed, () => ({ name: null as string | null, from: null as string | null })), { name, from } = draft.value, done = reload;
  const renameConflict = name !== null && from !== null && group.name !== from && name.trim() !== group.name;
  const used = [...new Set((group.rules ?? []).map(rule => catalog.folders.find(folder => folder.id === rule.at.index_id)?.name).filter(Boolean))].join(', ');
  return <li class="card">
    <div class="card-head"><span class="tile"><Icon name="group" size={22} /></span>
      <div class="grow"><h3>{group.name} {group.needsReview && <Pill tone="wait">Needs review</Pill>}</h3>{group.rules && <p class="muted">{summary(group.rules)}</p>}</div>
      <Button look="primary" icon="panel" onClick={() => { pageHost().openWorkbench({ base: { kind: 'named', name: `group:${group.name}` } }, go); }}>Open Workbench</Button>
      <button type="button" class="button icon" aria-label={`More for ${group.name}`} aria-expanded={open ? 'true' : 'false'} onClick={() => setOpen(now => !now)}><Icon name="chevron" /></button></div>
    {open && <div class="card-row">{name === null ? <Button look="link" onClick={() => draft.set({ name: group.name, from: group.name })}>Rename</Button>
      : <form class="field-row" onSubmit={event => { event.preventDefault(); if (renameConflict) return; renaming.send(oneStep(catalog.revision, { operation: 'rename_project', id: group.id, expected_definition_revision: group.definitionRevision, name: name.trim() }, `renaming ${group.name}`, draft.id), done); }}>
        <Field label="Group name" value={name} onInput={name => { if (!renaming.failure?.unknown) renaming.clear(); draft.set({ name }); }} /><Button type="submit" busy={renaming.busy} disabled={renameConflict || name.trim() === '' || name.trim() === group.name || !!renaming.failure?.unknown}>Rename</Button><Button look="link" onClick={() => { draft.clear(); renaming.clear(); }}>Cancel</Button></form>}
      <Button id={`delete-${group.id}`} look="link" busy={work.busy} onClick={() => void work.run(() => review(catalog.revision, { operation: 'delete_project', id: group.id, expected_definition_revision: group.definitionRevision, expected_scope_revision: group.scopeRevision, expected_defaults_revision: group.defaultsRevision }, `deleting ${group.name}`), setRemoving)}>Delete group</Button></div>}
    {renameConflict && !renaming.busy && <Notice action={<><Button look="link" onClick={() => { draft.set({ from: group.name }); if (!renaming.failure?.unknown) renaming.clear(); }}>Keep my name</Button><Button look="link" onClick={() => { draft.clear(); renaming.clear(); }}>Keep {group.name}</Button></>}>
      This group was renamed to {group.name} in another window. Your draft name is {name.trim() || name}.
    </Notice>}
    <Trouble failure={work.failure} /><Trouble failure={renaming.failure} check={() => renaming.check(done)} />
    {removing && <Review change={removing} opener={`delete-${group.id}`} title={`Delete ${group.name}`} confirm={group.name} action="Delete group" onCancel={() => setRemoving(null)} onAgain={() => { setRemoving(null); reload(); }} onDone={() => { setRemoving(null); reload(); }}>
      <ul class="effects"><li>Searches and client defaults can no longer use this group.</li><li>The folders, their indexes and your files stay as they are.</li></ul></Review>}
    {group.needsReview && <Notice action={<Button look="link" onClick={() => show({ name: 'group', group: group.id })}>Review locations</Button>}>A location of this group changed on the disk, so AIRK does not search the group. Review its locations.</Notice>}
    {missing?.report && <MissingExclusionsNote group report={missing.report} label={at => {
      const folder = catalog.folders.find(item => item.id === at.index_id)?.name;
      return [folder, missing.labels.get(at.source_root_id)].filter(Boolean).join(': ');
    }}
      action={<Button look="link" disabled={group.rules === null} onClick={() => show({ name: 'group', group: group.id })}>Edit locations</Button>} />}
    {group.rules ? <Rules rules={group.rules} folders={catalog.folders} /> : <Notice tone="bad">This page cannot read all locations of this group, so it cannot change them.</Notice>}
    <div class="card-row">
      {!missing && <Button look="link" icon="folder" disabled={group.rules === null} onClick={() => show({ name: 'group', group: group.id })}>Edit locations</Button>}
      <CopyButton label="Copy CLI command" text={searchCommand(group.name, thisShell())} />
      <span class="grow" /><Button look="link" icon="group" onClick={() => setDefaults(now => !now)}>Set workspace default</Button></div>
    {defaults && <Defaults catalog={catalog} preset={group.id} onClose={() => setDefaults(false)} />}
    <p class="card-note"><Icon name="branch" /> {group.repositories > 0 ? 'Nested repositories are outside this group. ' : ''}{used ? `Editing the group leaves the index of ${used} unchanged.` : 'Editing a group never changes an index.'}</p>
  </li>;
}

/** A new name that was typed and not saved keeps its card open. */
const leftOpen = (group: string) => () => hasDraft(`rename/${group}`);

type Draft = { name: string; rules: readonly Rule[]; folder: string; mode: GroupRule['mode']; /** The saved locations that the draft began with. */ from: number | null };
function Editor({ catalog, group, show, reload }: PageProps & { group: Group | null }): JSX.Element {
  const own = `group/${group?.id ?? 'new'}`, draft = useDraft(own, (): Draft => ({ name: '', rules: group?.rules ?? [], folder: catalog.folders[0]?.id ?? '', mode: 'subtree', from: group?.scopeRevision ?? null }));
  const { name, rules, folder, mode } = draft.value;
  const sources = useRead(folder ? async signal => { const reply = await readSources(folder, signal); return reply.ok ? { ok: true, value: { folder, list: reply.value } } : reply; } : null, [folder]);
  // The answer for the folder that was chosen before says nothing about this one.
  const places = sources.value?.folder === folder ? sources.value.list : null, work = useSent<Applied>(), [problem, setProblem] = useState('');
  const clearFailure = () => { setProblem(''); if (!work.failure?.unknown) work.clear(); };
  const add = (at: Rule['at']) => {
    if (rules.some(rule => sameLocation(rule.at, at))) { setProblem('This location is already in the group. Remove it first to change how it is used.'); return; }
    clearFailure(); draft.set({ rules: [...rules, { at, mode }] });
  };
  const included = rules.some(rule => rule.mode !== 'exclude'), ready = included && (group !== null || name.trim() !== '');
  const twin = catalog.folders.find(item => item.name.toLowerCase() === name.trim().toLowerCase());
  // Somebody saved other locations meanwhile. Saving this draft replaces them, so the page says it first.
  const overtaken = group !== null && draft.id !== null && draft.value.from !== group.scopeRevision;
  const sent = rules.map(rule => ({ at: rule.at, mode: rule.mode })), leave = () => { draft.clear(); show(LIST); }, done = () => { reload(); show(LIST); };
  const save = () => work.send(oneStep(catalog.revision, group === null ? { operation: 'create_group', id: newProjectId(), name: name.trim(), rules: sent }
    : { operation: 'set_group_rules', id: group.id, expected_scope_revision: group.scopeRevision, rules: sent }, group ? `saving ${group.name}` : `creating ${name.trim()}`, draft.id), done, () => show(LIST));
  return <div>
    <nav class="crumbs" aria-label="Location"><Button look="link" onClick={() => show(LIST)}>Groups</Button><span aria-hidden="true">/</span><span>{group?.name ?? 'New group'}</span></nav>
    <header class="page-head"><div><h2 tabIndex={-1}>{group ? `Locations of ${group.name}` : 'New group'}</h2><p class="muted">A group gives no access. It names locations in folders that you approved.</p></div></header>
    <section class="card">
      {group?.needsReview && !work.busy && <Notice>A location of this group changed on the disk, so AIRK does not search the group. Review its locations and save them when ready.</Notice>}
      {overtaken && !work.busy && <Notice action={<Button look="link" onClick={draft.clear}>Use the saved locations</Button>}>The saved locations of this group changed after you began. If you save, yours replace them.</Notice>}
      <fieldset disabled={work.busy}>
        {!group && <Field label="Name" value={name} onInput={name => { clearFailure(); draft.set({ name }); }} />}
        {!group && twin && <p class="muted" role="status">A folder is called {twin.name} too. Searches and commands then need folder:{twin.name} or group:{name.trim()}.</p>}
        <h3>Locations</h3>
        {rules.length === 0 ? <p class="muted">Add at least one folder or repository.</p> : <Rules rules={rules} folders={catalog.folders} onRemove={rule => { clearFailure(); draft.set({ rules: rules.filter(other => other !== rule) }); }} />}
        <div class="part"><h3>Add a location</h3>
          <div class="field-row"><label class="field"><span>Indexed folder</span><select value={folder} onChange={event => { clearFailure(); draft.set({ folder: event.currentTarget.value }); }}>{catalog.folders.map(item => <option key={item.id} value={item.id}>{item.name}</option>)}</select></label>
            <label class="field"><span>Selection</span><select value={mode} onChange={event => { clearFailure(); draft.set({ mode: event.currentTarget.value as GroupRule['mode'] }); }}><option value="subtree">Include this folder and everything in it</option><option value="repository">Include this repository only</option><option value="exclude">Leave this folder out</option></select></label>
            {mode === 'subtree' && places?.length === 1 && <Button icon="plus" onClick={() => add({ index_id: folder, source_root_id: places[0]!.id, path: '' })}>Add the whole folder</Button>}</div>
          <Trouble failure={sources.failure} again={sources.again} />
          {places && <PathForm key={folder} draft={`${own}/path/${folder}`} label="Path in this folder" action="Add location" files={false} roots={places.map(source => ({ key: source.id, path: source.path }))} onEdit={clearFailure} onAdd={chosen => add({ index_id: folder, source_root_id: chosen.root, path: chosen.path })} />}
          {problem && <p class="problem" role="alert">{problem}</p>}</div>
      </fieldset>
      {rules.length > 0 && !included && <p class="problem">A group needs at least one location that it includes.</p>}
      <Trouble failure={work.failure} check={() => work.check(done, () => show(LIST))} />
      <div class="actions spread"><Button look="link" onClick={leave}>Cancel</Button><Button look="primary" busy={work.busy} disabled={!ready || !!work.failure?.unknown} onClick={save}>{group ? 'Save locations' : 'Create group'}</Button></div>
    </section></div>;
}
