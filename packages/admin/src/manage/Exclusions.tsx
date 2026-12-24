// SPDX-License-Identifier: Apache-2.0
// What AIRK leaves out of the index of one folder.
import type { JSX } from 'preact';
import { useState } from 'preact/hooks';
import { topicPath } from '../address';
import { Icon } from '../icons';
import { Link } from '../navigation';
import { body, CALLS, type SourceMutationSelection } from '../operations';
import { LIST, type PageProps } from './AdminPage';
import { readSources, type Folder } from './catalog';
import { reviewSource, type Reviewed } from './change';
import { ask, rec, recs, str } from './native';
import { PathForm } from './paths';
import { Button, Notice, Review, Trouble, useAction, useRead } from './parts';

/** The id of the path field, which is always on the page. */
const FIELD = 'exclude-path';
type Rule = { id: string; source: string; path: string; file: boolean };
const readRules = (folder: Folder) => (signal: AbortSignal) => ask(CALLS.policyStatus, body.policyStatus(folder.id), `reading the exclusions of ${folder.name}`, result => {
  const policy = rec(rec(result.snapshot)?.policy);
  return { running: ['pending', 'running'].includes(String(rec(result.job)?.state)), rules: recs(policy?.denies).flatMap((row): Rule[] => {
    const id = str(row.rule_id), source = str(row.source_root_id), path = str(row.path);
    return id === null || source === null || path === null ? [] : [{ id, source, path, file: row.kind === 'exact' }];
  }) };
}, signal);

export function Exclusions({ catalog, folder, show, reload, reloadHealth, go }: PageProps & { folder: Folder }): JSX.Element {
  const rules = useRead(readRules(folder), [folder.id, catalog.revision]), sources = useRead(signal => readSources(folder.id, signal), [folder.id]);
  const [staged, setStaged] = useState<{ change: Reviewed; path: string; adding: boolean; /** The id of the control that asked. */ opener: string } | null>(null), [saved, setSaved] = useState(''), work = useAction();
  const start = (change: SourceMutationSelection, path: string, adding: boolean, opener: string) => {
    setSaved('');
    void work.run(() => reviewSource(catalog.revision, folder.id, change, `changing the exclusions of ${folder.name}`), value => setStaged({ change: value, path, adding, opener }));
  };
  const rootName = (id: string) => sources.value && sources.value.length > 1 ? sources.value.find(source => source.id === id)?.name ?? null : null;
  return <>
    <nav class="crumbs" aria-label="Location"><Button look="link" onClick={() => show(LIST)}>Folders</Button><span aria-hidden="true">/</span><span>{folder.name}</span></nav>
    <header class="page-head"><div><h2 tabIndex={-1}>Exclusions</h2><p class="muted">AIRK never indexes these parts of {folder.name}. Your files stay untouched.</p></div></header>
    {staged ? <Review opener={staged.opener} home={FIELD} change={staged.change} title={staged.adding ? 'Review the new exclusion' : 'Review the removed exclusion'} confirm={folder.name} action={staged.adding ? 'Exclude and update the index' : 'Include and index again'}
      onCancel={() => setStaged(null)} onAgain={() => { setStaged(null); reload(); }}
      onDone={() => {
        setStaged(null); reload(); reloadHealth();
        setSaved(staged.adding ? `${staged.path} is excluded. AIRK removes it from the index now.` : `${staged.path} is no longer excluded. AIRK indexes it now.`);
      }}>
      <ul class="effects">{staged.adding ? <>
        <li><span class="mono">{staged.path}</span> leaves the index of {folder.name}, for you and for AI agents.</li>
        <li>Your files stay where they are.</li></>
        : <><li>AIRK reads and indexes <span class="mono">{staged.path}</span> again.</li>
          {folder.sharing.on && <li>AI agents can then read it too, unless an exception covers it.</li>}</>}
        <li>AIRK updates the index right away.</li></ul></Review>
      : <section class="card" aria-label={`What AIRK leaves out of ${folder.name}`}>
        {sources.value && <PathForm field={FIELD} draft={`exclusions/${folder.id}`} label="Folder or file to exclude" action="Exclude" files roots={sources.value.map(source => ({ key: source.id, path: source.path }))}
          onAdd={chosen => start({ operation: 'trim_path', source_root_id: chosen.root, kind: chosen.kind, path: chosen.path }, chosen.path, true, FIELD)} />}
        <Trouble failure={work.failure ?? sources.failure ?? rules.failure} again={work.failure ? undefined : () => { sources.again(); rules.again(); }} />
        {rules.value?.running && <Notice>AIRK is still applying the last change of the exclusions.</Notice>}
        {rules.value && (rules.value.rules.length === 0 ? <p class="muted">Nothing is excluded here.</p> : <ul class="lines">{rules.value.rules.map(rule => <li key={rule.id}>
          <Icon name={rule.file ? 'sheet' : 'folder'} /><span class="mono grow">{rootName(rule.source) && `${rootName(rule.source)}: `}{rule.path}</span><span class="muted">{rule.file ? 'One file' : 'Everything in it'}</span>
          <Button id={`include-${rule.id}`} look="link" disabled={work.busy} label={`Remove the exclusion ${rule.path}`} onClick={() => start({ operation: 'unblock_path', rule_id: rule.id }, rule.path, false, `include-${rule.id}`)}>Remove</Button></li>)}</ul>)}
        {saved && <Notice tone="good">{saved}</Notice>}
        <p class="muted">AIRK also follows the ignore files in the folder. They handle patterns such as *.pdf. <Link to={topicPath('indexing')} go={go}>How ignore files work</Link></p>
      </section>}
  </>;
}
