// SPDX-License-Identifier: Apache-2.0
// What AIRK leaves out of the index of one folder: what the person excluded,
// and what AIRK left out by itself because the folder is over a size limit.
import type { ComponentChildren, JSX } from 'preact';
import { useState } from 'preact/hooks';
import { topicPath } from '../address';
import { readableFolderPath } from '../folderPicker';
import { visibleText } from '../helpText';
import { Icon } from '../icons';
import { useDraft } from '../kept';
import { Link } from '../navigation';
import { body, CALLS, type SourceMutationSelection } from '../operations';
import { LIST, type PageProps } from './AdminPage';
import { readSources, type Folder } from './catalog';
import { CANNOT_TRACK, reviewSource, type Reviewed } from './change';
import { Found, GeneratedCard, type GeneratedStep } from './Generated';
import { choiceOf, inWords, placeWords, same, sent, WHAT, withChoice, type Place as Files } from './generatedFiles';
import { AutoList, autoRule, chosenText, Replace, withChosen, type AutoRule, type Replacement } from './LeftOut';
import { MissingExclusionsNote, RenamedExclusionsNote, useExclusionNotes } from './MissingExclusions';
import { ask, rec, recs, str } from './native';
import { PathForm, type Chosen } from './paths';
import { Button, focusSoon, listOf, Notice, plural, Review, Trouble, useAction, useRead } from './parts';
import { Kinds, SizeReview } from './SizeReview';
import { holds, measureChange, type Place } from './sizeCheck';

/** The id of the path field, which is always on the page. */
const FIELD = 'exclude-path', REPLACE_FIELD = 'replace-path', KEEP_FIELD = 'keep-path';
type Rule = { id: string; source: string; path: string; file: boolean; /** The person excluded one folder, and AIRK follows it when it moves. */ follows: boolean };
/** What a rename means for one new exclusion. */
function afterRename(kind: Chosen['kind'], change: Reviewed, folder: string): JSX.Element | null {
  const text = kind === 'exact' ? 'If you rename this file, AIRK may index it again. Exclude its new path.'
    : change.tracking === 'tracked' ? `If you rename this folder or move it inside ${folder}, it stays excluded.`
    : change.tracking === 'not_there' ? 'This folder doesn’t exist yet. AIRK excludes this path and will remember the folder when it first finds it here.'
    : change.tracking === 'no_creation_time' ? CANNOT_TRACK : null;
  return text === null ? null : <li>{text}</li>;
}
/** The exclusions as they are at `revision` of the catalog, or later. A change of a later state with this revision is refused. */
const readRules = (folder: Folder, revision: number) => (signal: AbortSignal) => ask(CALLS.policyStatus, body.policyStatus(folder.id), `reading the exclusions of ${folder.name}`, result => {
  const snapshot = rec(result.snapshot), policy = rec(snapshot?.policy), application = rec(snapshot?.application), job = rec(result.job);
  const state = str(job?.state);
  const running = state === 'pending' || state === 'running';
  const failed = !running && snapshot !== null && application === null && (state === 'failed' || state === 'canceled');
  const rows = recs(policy?.denies), auto = rows.flatMap((row): AutoRule[] => { const rule = autoRule(row); return rule === null ? [] : [rule]; });
  const generated = choiceOf(policy?.generated_files);
  return {
    revision,
    running,
    failed,
    cleanupPending: application?.physical_cleanup_pending === true,
    cleanupError: application?.physical_cleanup_pending === true ? str(application?.cleanup_error) : null,
    cleanupRetrying: application?.physical_cleanup_pending === true && str(job?.retry) === 'automatic',
    auto,
    generated,
    /** There is a choice about generated files, and this page cannot read it. */
    unreadable: generated === null && (policy?.generated_files ?? null) !== null,
    rules: rows.flatMap((row): Rule[] => {
      const id = str(row.rule_id), source = str(row.source_root_id), path = str(row.path);
      return id === null || source === null || path === null || auto.some(rule => rule.id === id) ? [] : [{ id, source, path, file: row.kind === 'exact', follows: row.kind === 'subtree' && row.reason === 'trim' }];
    }),
  };
}, signal);

/** What AIRK left out for size and would index again with this change, because a kept folder is in it or holds it. */
function takenBack(change: Reviewed, auto: readonly AutoRule[]): readonly AutoRule[] {
  const { catalog_apply: { request } } = change.method as { catalog_apply: { request: unknown } };
  const policy = rec(rec(rec(rec(rec(request)?.operation)?.configuration)?.configuration)?.policy), left = new Set(recs(policy?.denies).map(rule => rule.rule_id));
  return policy === null ? [] : auto.filter(rule => !left.has(rule.id));
}

/** What a reviewed replacement leaves out. The service can spell a path differently from what was typed. */
const reviewedPlaces = (change: Reviewed): Chosen[] => recs(rec(rec(change.preview.operation)?.change)?.added).flatMap((row): Chosen[] => {
  const at = rec(row.selector), root = str(at?.source_root_id), path = str(at?.path);
  return root === null || path === null ? [] : [{ root, path, kind: at?.kind === 'exact' ? 'exact' : 'subtree' }];
});

type Staged = {
  change: Reviewed; /** The id of the control that asked. */ opener: string; title: string; action: string; effects: ComponentChildren | ((change: Reviewed) => ComponentChildren); saved: string;
  /** The folder is measured also if it was never too large. */ measure?: boolean;
  /** Leaves more out in the same change. */ more?(chosen: readonly Place[]): void;
  /** The change is done. */ done?(): void;
};

export function Exclusions({ catalog, folder, health, show, reload, reloadHealth, go }: PageProps & { folder: Folder }): JSX.Element {
  const note = useExclusionNotes(catalog, 'folders', folder.id).get(folder.id), missing = note?.report ?? null;
  const rules = useRead(readRules(folder, catalog.revision), [folder.id, catalog.revision]), sources = useRead(signal => readSources(folder.id, signal), [folder.id]);
  const [staged, setStaged] = useState<Staged | null>(null), [saved, setSaved] = useState(''), work = useAction();
  // A change replaces what it names as a whole, so it may only start from what was read at the revision that it is sent with.
  const present = rules.value?.revision === catalog.revision && !rules.busy && rules.failure === null, busy = work.busy || !present;
  const name = `replace/${folder.id}`, instead = useDraft<Replacement & { opener: string; inside: boolean }>(name, () => ({ removed: [], added: [], opener: FIELD, inside: false }));
  const auto = rules.value?.auto ?? [], taken = auto.filter(rule => instead.value.removed.includes(rule.id));
  const start = (change: SourceMutationSelection, rest: Omit<Staged, 'change'>) => {
    if (!present) return;
    setSaved('');
    void work.run(() => reviewSource(catalog.revision, folder.id, change, `changing the exclusions of ${folder.name}`), value => setStaged({ change: value, ...rest }));
  };
  const rootName = (id: string) => sources.value && sources.value.length > 1 ? sources.value.find(source => source.id === id)?.name ?? null : null;
  const noteLabel = (at: { source_root_id: string }) => note?.labels.get(at.source_root_id) ?? rootName(at.source_root_id);
  const excludeNew = sources.value && <Button look="link" onClick={() => focusSoon(FIELD)}>Exclude the new path</Button>;
  // The size check names a source folder by its path.
  const measuredIn = (path: string) => sources.value?.find(source => source.path === readableFolderPath(path)) ?? null, measuredName = (path: string) => rootName(measuredIn(path)?.id ?? '');
  const shared = folder.sharing.on && <li>AI agents can then read it too, unless an exception covers it.</li>;
  const exclude = (own: Chosen, opener: string) => {
    const at = { source: own.root, path: own.path }, over = auto.find(rule => holds(rule, at));
    if (over) { choose([over], opener, [own]); return; }
    const below = own.kind === 'subtree' ? auto.filter(rule => holds(at, rule)).length : 0;
    start({ operation: 'trim_path', source_root_id: own.root, kind: own.kind, path: own.path }, {
      opener, title: 'Review the new exclusion', action: 'Exclude and update the index', saved: `${own.path} is excluded. AIRK removes it from the index now.`,
      effects: change => <><li><span class="mono">{own.path}</span> leaves the index of {folder.name}, for you and for AI agents.</li>
        {below > 0 && <li>This takes the place of {plural(below, 'subfolder')} in it that AIRK left out because of the size.</li>}
        {afterRename(own.kind, change, folder.name)}
        <li>Your files stay where they are.</li></>,
    });
  };
  type Removed = Pick<Rule, 'id' | 'source' | 'path'> & Partial<Pick<Rule, 'file' | 'follows'>>;
  /** Whether a file and a folder are excluded at this path. The other exclusion stays when one of them is removed. */
  const shares = (rule: Removed) => [...rules.value?.rules ?? [], ...auto.map(own => ({ ...own, file: false }))].some(own => own.file !== (rule.file === true) && own.source === rule.source && own.path === rule.path);
  const removeLabel = (rule: Removed) => shares(rule) ? `Remove ${rule.file ? 'file' : 'folder'} exclusion for ${visibleText(rule.path)}` : `Remove the exclusion ${rule.path}`;
  /** One exclusion can remember several folders that moved. The report names only the path, which an exclusion of a file can share. */
  const newPlaces = (rule: Removed) => rule.follows ? (note?.renamed?.folders ?? []).filter(({ from }) => from.source_root_id === rule.source && from.path === rule.path).map(({ to }) => to) : [];
  const include = (rule: Removed, opener: string, because: boolean) => {
    const twin = shares(rule), at = () => <span class="mono">{visibleText(rule.path)}</span>;
    start({ operation: 'unblock_path', rule_id: rule.id }, {
      opener, title: 'Review the removed exclusion', action: twin ? 'Remove exclusion' : 'Include and index again',
      saved: twin ? `${rule.file ? 'File' : 'Folder'} exclusion removed.` : `${rule.path} is no longer excluded. AIRK indexes it now.`,
      effects: <>{twin && rule.file ? <li>The folder exclusion still applies at {at()}.</li> : <>
        {/* The report can lack places, and nothing here says when it does. */}
        {rule.follows ? <li>AIRK can index files at {at()} again. It can also index folders that moved or changed names while excluded. Some may not be listed here.</li> : !twin && <li>AIRK reads and indexes {at()} again.</li>}
        {newPlaces(rule).map(to => <li key={to}>AIRK can index this folder under its new name, <span class="mono">{visibleText(to)}</span>.</li>)}
        {twin && <li>A file at {at()} stays excluded. Files inside a folder there can be indexed.</li>}{shared}</>}
        {because && <li>If the folder is then over the limit again, the update fails and AIRK leaves out subfolders by itself again. To avoid that, choose something else to leave out instead.</li>}</>,
    });
  };
  const choose = (removed: readonly AutoRule[], opener: string, added: Chosen[] = []) => { setSaved(''); work.clear(); instead.set({ removed: removed.map(rule => rule.id), added, opener, inside: added.length > 0 }); };
  const replace = (added: readonly Chosen[]) => {
    const { opener } = instead.value, folders = added.filter(own => own.kind === 'subtree');
    // The service tells about the only folder, whatever files are with it.
    const only = folders.length === 1 ? folders[0] : added.length === 1 ? added[0] : undefined;
    start({ operation: 'replace_size_exclusions', removed: taken.map(rule => rule.id), added: added.map(own => ({ source_root_id: own.root, kind: own.kind, path: own.path })) }, {
      opener: REPLACE_FIELD, title: 'Review what to leave out', action: 'Replace and update the index', saved: `AIRK now leaves out ${listOf(added.map(chosenText))} and updates the index.`,
      effects: change => <><li>AIRK reads and indexes these again:<Kinds folders={taken} of={rootName} /></li>{shared}
        <li>These stay out of the index instead:<ul class="plain">{(({ length }, reviewed) => length === reviewed.length ? reviewed : added)(added, reviewedPlaces(change)).map(own => <li key={own.root + own.path}><span class="mono">{rootName(own.root) && `${rootName(own.root)}: `}{chosenText(own)}</span>
          {own.kind === 'subtree' && change.untracked?.some(at => at.source_root_id === own.root && at.path === own.path) && <div>{CANNOT_TRACK}</div>}</li>)}</ul></li>
        {only && afterRename(only.kind, change, folder.name)}
        <li>Your files stay where they are.</li>
        {taken.some(rule => rule.text) && <li>AIRK left them out because of the text in the files. Only the update shows whether the rest is within that limit.</li>}</>,
      more: chosen => { const all = withChosen(added, chosen.flatMap(own => { const source = measuredIn(own.source); return source ? [{ root: source.id, path: own.path, kind: 'subtree' as const }] : []; })); instead.set({ added: all }); setStaged(null); replace(all); },
      done: () => { instead.clear(); focusSoon(opener, FIELD); },
    });
  };
  // The exclusions say what the person chose, and the status says what the last check found with it.
  const status = health.get(folder.id)?.generated ?? null, files = rules.value?.unreadable ? null : status && rules.value ? withChoice(status, rules.value.generated) : status;
  const shownFiles = files !== null && (files.state !== 'suggested' || files.suggested !== null);
  const chooseFiles = (step: GeneratedStep, opener: string) => {
    if (files === null) return;
    const kept = step.kind === 'keep' ? [...files.kept.filter(own => !same(own, step.own)), step.own] : step.kind === 'leave out' ? files.kept.filter(own => !same(own, step.own)) : files.kept;
    const on = step.kind === 'on' || (files.state === 'on' && step.kind !== 'off'), words = 'own' in step ? placeWords(step.own, null, rootName) : null;
    const name = words && <><span class="mono">{words.name}</span>{words.where}</>;
    const excluded = ({ root, place }: Files) => 'path' in place ? (rules.value?.rules ?? []).filter(rule => rule.source === root && `${place.path}/`.startsWith(`${rule.path}/`)) : [];
    start({ operation: 'choose_generated_files', on, kept: kept.map(sent) }, {
      opener, measure: true, title: 'Review the change for generated files', action: 'Save and update the index',
      saved: { on: 'AIRK now leaves out generated files and updates the index.', off: 'AIRK now indexes generated files and updates the index.', dismiss: 'These files stay in the index. AIRK does not suggest this again.',
        keep: `AIRK keeps ${words && inWords(words)} and updates the index.`, 'leave out': `AIRK no longer keeps ${words && inWords(words)}.` }[step.kind],
      effects: change => { const back = takenBack(change, auto); return <>
        {step.kind === 'on' && <li>{WHAT[0]!.toUpperCase() + WHAT.slice(1)}, leave the index of {folder.name}, for you and for AI agents.</li>}
        {step.kind === 'off' && <><li>AIRK reads and indexes {WHAT}, together with all other files.</li>{shared}</>}
        {step.kind === 'dismiss' && <li>Generated files stay in the index of {folder.name}. AIRK does not suggest this again. You can still change it on this page.</li>}
        {step.kind === 'keep' && <><li>AIRK indexes all files in {name}{step.found && ` again: ${plural(step.found.files, 'generated file')}`}. This also covers files that come later.</li>{shared}
          {excluded(step.own).map(rule => <li key={rule.id}>You excluded <span class="mono">{rule.path}</span>, so it stays out of the index. Remove that exclusion to index it.</li>)}</>}
        {step.kind === 'leave out' && <li>{on ? <>Generated files in {name} leave the index, for you and for AI agents.</> : <>AIRK leaves out the generated files in {name} too when you leave out generated files again.</>}</li>}
        {back.length > 0 && <li>AIRK left these out because of the size of the folder. It indexes them again, because they belong to what you keep:<Kinds folders={back} of={rootName} /></li>}
        <li>Your files stay where they are.</li></>; },
    });
  };
  const measured = staged?.measure === true || auto.length > 0 || health.get(folder.id)?.overSize === true;
  return <>
    <nav class="crumbs" aria-label="Location"><Button look="link" onClick={() => show(LIST)}>Folders</Button><span aria-hidden="true">/</span><span>{folder.name}</span></nav>
    <header class="page-head"><div><h2 tabIndex={-1}>Exclusions</h2><p class="muted">Here you decide what AIRK leaves out of the index of {folder.name}. Your files stay untouched.</p></div></header>
    {staged ? <Review opener={staged.opener} home={FIELD} change={staged.change} title={staged.title} confirm={folder.name} action={staged.action}
      onCancel={() => setStaged(null)} onAgain={() => { setStaged(null); reload(); }}
      onDone={() => { setStaged(null); staged.done?.(); reload(); reloadHealth(); setSaved(staged.saved); }}>
      <ul class="effects">{typeof staged.effects === 'function' ? staged.effects(staged.change) : staged.effects}<li>AIRK updates the index right away.</li></ul>
      {measured && <SizeReview subject={staged.change} measure={signal => measureChange(staged.change, folder.name, signal)} indexed of={measuredName} disabled={work.busy} onLeaveOut={staged.more}
        generated={staged.measure ? found => found?.leftOut ? <section class="part" aria-label="Generated files left out after this change"><h4>Generated files left out after this change</h4><Found found={found.leftOut} of={rootName} /></section> : null : undefined} />}</Review>
      : taken.length > 0 && sources.value ? <><Replace draft={`${name}/path`} field={REPLACE_FIELD} rules={taken} added={instead.value.added} sources={sources.value} of={rootName} inside={instead.value.inside} busy={work.busy} disabled={!present}
          onChange={added => { work.clear(); instead.set({ added }); }} onReview={() => replace(instead.value.added)} onCancel={() => { const { opener } = instead.value; work.clear(); instead.clear(); focusSoon(opener, FIELD); }} />
        <Trouble failure={work.failure} /><Trouble failure={rules.failure} again={rules.again} /></>
      : <>
        {note?.renamed && <RenamedExclusionsNote report={note.renamed} folder={folder.name} label={noteLabel} action={excludeNew} />}
        {missing && <MissingExclusionsNote report={missing} label={noteLabel} action={excludeNew}
          remove={at => {
            const here = (rule: Pick<Rule, 'source' | 'path'>) => rule.source === at.source_root_id && rule.path === at.path;
            const automatic = auto.find(here), [saved, another] = [...(rules.value?.rules ?? []).filter(here), ...auto.filter(here)];
            // The report does not say which one it means. Each has its own control below.
            if (!saved || another) return null;
            const opener = `remove-missing-${saved.id}`;
            return <Button id={opener} look="link" disabled={busy}
              label={`Remove exclusion for ${at.path}`}
              onClick={() => include(saved, opener, automatic !== undefined)}>Remove exclusion</Button>;
          }} />}
        {auto.length > 0 && <AutoList folder={folder.name} rules={auto} of={rootName} busy={busy || sources.value === null} onChoose={choose} removeLabel={removeLabel} onRemove={(rule, opener) => include(rule, opener, true)}
          onWhole={(source, path, opener) => exclude({ root: source, path, kind: 'subtree' }, opener)} />}
        {files && shownFiles && sources.value && <GeneratedCard folder={folder.name} files={files} of={rootName} field={KEEP_FIELD} draft={`generated/${folder.id}`} busy={busy} onEdit={work.clear} onStep={chooseFiles}
          roots={sources.value.map(source => ({ key: source.id, path: source.path }))} />}
        <section class="card" aria-label={`What AIRK leaves out of ${folder.name}`}>
        {(auto.length > 0 || shownFiles) && <h3>Excluded by you</h3>}
        {sources.value && <PathForm field={FIELD} draft={`exclusions/${folder.id}`} label="Folder or file to exclude" action="Exclude" disabled={busy} files roots={sources.value.map(source => ({ key: source.id, path: source.path }))} onEdit={work.clear} onAdd={chosen => exclude(chosen, FIELD)} />}
        <Trouble failure={work.failure} /><Trouble failure={sources.failure ?? rules.failure} again={() => { sources.again(); rules.again(); }} />
        {rules.value?.running && <Notice>AIRK is still applying the last change of the exclusions.</Notice>}
        {rules.value?.failed && <Notice tone="bad">AIRK could not finish applying the exclusions of this folder. Refresh the folder to try again.{rules.value.rules.length > 0 ? ' You can also remove the exclusion below.' : ''}</Notice>}
        {!rules.value?.running && rules.value?.cleanupPending && <Notice>{rules.value.cleanupError ? (rules.value.cleanupRetrying ? 'Cleanup of excluded data did not finish yet; AIRK will retry automatically.' : 'Cleanup of excluded data did not finish yet.') : 'Cleanup of excluded data is still pending.'}</Notice>}
        {rules.value && (rules.value.rules.length === 0 ? <p class="muted">{auto.length > 0 ? 'You excluded nothing here.' : 'Nothing is excluded here.'}</p> : <ul class="lines">{rules.value.rules.map(rule => <li key={rule.id}>
          <Icon name={rule.file ? 'sheet' : 'folder'} /><span class="mono grow">{rootName(rule.source) && `${rootName(rule.source)}: `}{rule.path}</span><span class="muted">{rule.file ? 'One file' : 'Everything in it'}</span>
          <Button id={`include-${rule.id}`} look="link" disabled={busy} label={removeLabel(rule)} onClick={() => include(rule, `include-${rule.id}`, false)}>Remove</Button></li>)}</ul>)}
        {saved && <Notice tone="good">{saved}</Notice>}
        <p class="muted">AIRK also follows the ignore files in the folder. They handle patterns such as *.pdf. <Link to={topicPath('indexing')} go={go}>How ignore files work</Link></p>
      </section></>}
  </>;
}
