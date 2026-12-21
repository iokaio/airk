// SPDX-License-Identifier: Apache-2.0
// The AIRK skills of one client: what stands in the personal folder, the
// choice, the review and the result. Nothing changes before the review.
import type { ComponentChildren, JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { topicPath } from '../address';
import { visibleText } from '../helpText';
import { Icon } from '../icons';
import { useDraft } from '../kept';
import { Link, type Go } from '../navigation';
import { GROUPS, RECOMMENDED, SKILLS, skillOf } from '../skillCatalog';
import { LIST, type View } from './AdminPage';
import { Button, Command, CopyButton, Notice, Pill, plural, ReviewOf, Trouble, useRead, type Tone } from './parts';
import { changing, CLIENTS, command, compareSkill, folderFacts, keptText, listSkills, otherCopies, previewSkills, stateSentence, stateText, skillUncertainty, titleOf, titlesOf, totals, verifiedWrite, verifiedWrites, writes,
  type Action, type Ended, type Folder, type Row, type SkillComparison, type SkillInventory, type SkillOperation, type SkillReview, type SkillsView } from './skills';

type Show = (view: View) => void;
const ALL = SKILLS.map(skill => skill.name);
const useInventory = (folder: Folder, epoch: number) => useRead(signal => listSkills(folder, signal), [folder.client, folder.shared, epoch]);
const reviewing = (folder: Folder, action: Action, selection: SkillOperation['selection'], from: 'list' | 'skills', opener: string): SkillsView => ({ name: 'skill-review', asked: { ...folder, action, selection }, from, opener, turn: Date.now() });

/** What a person must know about the folder besides its skills. */
function FolderNotices({ found }: { found: SkillInventory }): JSX.Element {
  const copies = otherCopies(found.destination.client, found.skills);
  return <>
    {found.running && <Notice>Another AIRK program is changing skills now. List them again when it has finished.</Notice>}
    <LeftBehind paths={found.left_behind} running={found.running} />
    {copies.length > 0 && <Notice>{copies.map(line => <p key={line}>{line}</p>)}</Notice>}
  </>;
}
/** While another program works, a path can be the one that it uses. */
function LeftBehind({ paths, running = false }: { paths: readonly string[]; running?: boolean }): JSX.Element | null {
  return paths.length === 0 ? null : <Notice><p>An earlier change of skills left {paths.length === 1 ? 'this folder' : 'these folders'} behind:</p>
    {paths.map(path => <p key={path} class="mono">{visibleText(path)}</p>)}
    <p>{running ? 'The other program can be using it. List the skills again when it has finished.' : 'It can hold copies of skills that AIRK moved there. Look into it before you delete it.'}</p></Notice>;
}
const GuideOnce = ({ go }: { go: Go }): JSX.Element => <Link to={topicPath('skills')} go={go} look="button link"><Icon name="book" /><span>Use a guide once</span></Link>;

const Recommended = ({ go, children }: { go: Go; children?: ComponentChildren }): JSX.Element => <div class="part"><h4 class="muted">Recommended</h4>
  <ul class="skill-names">{RECOMMENDED.map(name => <li key={name}><Link to={topicPath(name)} go={go}>{titleOf(name)}</Link></li>)}{children}</ul></div>;

/** The skills of the client that Agent setup is about. */
export function SkillsCard({ folder, show, go, epoch }: { folder: Folder; show: Show; go: Go; epoch: number }): JSX.Element {
  const read = useInventory(folder, epoch), [byHand, setByHand] = useState(false);
  const { label } = CLIENTS[folder.client], found = read.value;
  const of = (state: Row['state']) => found?.skills.filter(row => row.state === state && skillOf(row.name)).length ?? 0;
  const current = of('current'), older = of('older'), missing = found === null ? ALL.length : of('missing'), managed = found?.skills.filter(row => row.managed).length ?? 0;
  const ask = (action: Action, opener: string) => show(reviewing(folder, action, { kind: 'all' }, 'list', opener));
  return <section aria-label="AIRK skills" class="skills">
    <h2>AIRK skills <Pill tone="quiet">Optional</Pill></h2>
    <div class="card">
      <div class="section-head"><div><h3>{plural(ALL.length, 'skill')} for {label}</h3>
        <p class="muted" role="status">{found === null ? read.failure ? 'The state of your skills is not known.' : 'Looking into your personal folder…' : current === 0 ? 'Use one guide at a time or keep a collection for future tasks.' : `${current} of ${ALL.length} are in your personal folder.`}</p></div>
        <div class="actions"><Button id="skills-choose" onClick={() => show({ name: 'skills' })}>Choose skills</Button>
          {missing > 0 && <Button id="skills-install-all" look="primary" icon="arrow" onClick={() => ask('install', 'skills-install-all')}>Install all {ALL.length}</Button>}</div></div>
      <Trouble failure={read.failure} again={read.again} />
      {found && <><p class="path" data-skill-folder>{visibleText(found.destination.path)}</p>
        {older > 0 && <Notice action={<Button id="skills-update" look="link" icon="refresh" onClick={() => ask('update', 'skills-update')}>Review update</Button>}>{older === 1 ? '1 skill is' : `${older} skills are`} from an earlier AIRK.</Notice>}
        <FolderNotices found={found} /></>}
      <Recommended go={go}><li><Button look="link" icon="group" onClick={() => show({ name: 'skills' })}>View {ALL.length - RECOMMENDED.length} more</Button></li></Recommended>
      <div class="actions well"><GuideOnce go={go} /><span class="muted">No installation needed.</span><span class="grow" />
        {managed > 0 && <Button id="skills-remove" look="link" onClick={() => ask('remove', 'skills-remove')}>Review removal</Button>}
        <CopyButton text={command('install', folder, ' --all')} label="Copy CLI command" />
        <Button look="link" icon="folder" expanded={byHand} onClick={() => setByHand(!byHand)}>Manual setup</Button></div>
      {byHand && <div class="ask"><p>This command prints the folder, the files to copy, and how to check and remove them:</p><Command>{command('guide', folder)}</Command></div>}
    </div>
  </section>;
}

/** For a program that has no way for the requests, so nothing is asked and no state is claimed. */
export function SkillsElsewhere({ folder, openBrowser, go }: { folder: Folder; openBrowser: (() => void) | undefined; go: Go }): JSX.Element {
  return <section aria-label="AIRK skills" class="skills">
    <h2>AIRK skills <Pill tone="quiet">Optional</Pill></h2>
    <div class="card"><div class="section-head"><h3>{plural(ALL.length, 'skill')} for {CLIENTS[folder.client].label}</h3>{openBrowser && <Button icon="arrow" onClick={openBrowser}>Open Admin in browser</Button>}</div>
      <p>You install, update and remove them in Agent setup in the browser, or with a command. Both show the changes and ask first:</p>
      <Command>{command('install', folder, ' --all')}</Command>
      <Recommended go={go} />
      <div class="actions well"><GuideOnce go={go} /><span class="muted">No installation needed.</span></div></div>
  </section>;
}

/** A client whose folders AIRK does not know. */
export const SkillsByHand = ({ go }: { go: Go }): JSX.Element => <section aria-label="AIRK skills" class="skills">
  <h2>AIRK skills <Pill tone="quiet">Optional</Pill></h2>
  <div class="card"><h3>{plural(ALL.length, 'skill')} for another client</h3>
    <p>AIRK does not know where this client keeps personal skills, so it changes nothing there. This command prints how to copy a skill by hand:</p>
    <Command>airk skills guide other</Command>
    <div class="actions well"><GuideOnce go={go} /><span class="muted">No installation needed.</span></div></div>
</section>;

const PILLS: Readonly<Record<Row['state'], { tone: Tone; word: string } | null>> = {
  missing: null, current: { tone: 'good', word: 'Installed' }, older: { tone: 'wait', word: 'Earlier version' }, modified: { tone: 'wait', word: 'Changed' },
  conflicting: { tone: 'quiet', word: 'Not from AIRK' }, unsupported: { tone: 'quiet', word: 'Left alone' },
};
type Choice = { mode: 'recommended' | 'all' | 'custom'; /** What a custom choice holds. */ names: readonly string[] };
const DRAFT = 'skills', atFirst = (): Choice => ({ mode: 'recommended', names: RECOMMENDED });

export function ChooseSkills({ folder, choice, show, go, epoch }: { folder: Folder; choice: ComponentChildren; show: Show; go: Go; epoch: number }): JSX.Element {
  return <>
    <nav class="crumbs" aria-label="Location"><Button look="link" onClick={() => show(LIST)}>Agent setup</Button><span aria-hidden="true">/</span><span>AIRK skills</span></nav>
    <header class="page-head"><div><h2 tabIndex={-1}>Choose AIRK skills</h2><p class="muted">Each skill works on its own. Open a guide to see the steps and an example.</p></div>{choice}</header>
    <SkillChoices key={folder.client + '/' + folder.shared} folder={folder} show={show} go={go} epoch={epoch} />
  </>;
}

function SkillChoices({ folder, show, go, epoch }: { folder: Folder; show: Show; go: Go; epoch: number }): JSX.Element {
  const read = useInventory(folder, epoch), draft = useDraft<Choice>(DRAFT, atFirst), { mode, names } = draft.value;
  const chosen = new Set<string>(mode === 'all' ? ALL : mode === 'recommended' ? RECOMMENDED : names), rows = read.value?.skills ?? [];
  /** AIRK installed them earlier, and this release has no such skill. */
  const gone = rows.filter(row => !skillOf(row.name) && row.managed);
  const toggle = (name: string) => { const next = new Set(chosen); if (!next.delete(name)) next.add(name); draft.set({ mode: 'custom', names: [...next] }); };
  const counted = ALL.filter(name => chosen.has(name)), of = (test: (row: Row) => boolean) => rows.filter(row => chosen.has(row.name) && test(row)).map(row => row.name);
  const older = of(row => row.state === 'older'), managed = of(row => row.managed);
  const segment = (own: Choice['mode'], words: string) => <button type="button" aria-pressed={mode === own ? 'true' : 'false'} onClick={() => draft.set({ mode: own, names: [...chosen] })}>{words}</button>;
  const line = (name: string, title: string, summary: string, guide: boolean) => {
    const row = rows.find(item => item.name === name);
    const pill = row?.state === 'current' && !row.managed ? { tone: 'quiet' as const, word: 'Matching files' } : row ? PILLS[row.state] : null;
    return <li key={name}><input id={`skill-${name}`} type="checkbox" checked={chosen.has(name)} aria-describedby={`skill-${name}-is`} onChange={() => toggle(name)} />
      <div class="grow"><label for={`skill-${name}`}><span>{title}</span></label>{pill && <> <Pill tone={pill.tone}>{pill.word}</Pill></>}
        <p id={`skill-${name}-is`} class="muted">{summary}{row && row.state !== 'missing' && row.state !== 'current' && <><br />{stateSentence(row)}</>}</p></div>
      {guide && <Link to={topicPath(name)} go={go} look="button icon"><span class="hidden-text">Guide to {title}</span><Icon name="next" /></Link>}</li>;
  };
  const selection: SkillOperation['selection'] = mode === 'custom' ? { kind: 'names', names: counted } : { kind: mode };
  return <>

    <div class="section-head"><div class="segments" role="group" aria-label="Selection">{segment('recommended', `Recommended · ${RECOMMENDED.length}`)}{segment('all', `All ${ALL.length}`)}{segment('custom', 'Custom')}</div><GuideOnce go={go} /></div>
    <Trouble failure={read.failure} again={read.again} />
    {read.value && <FolderNotices found={read.value} />}
    <div class="starts skill-groups">{GROUPS.map((group, at) => <section key={group.name} class="card" aria-label={group.name}><h3><Icon name={group.icon} /> {group.name}</h3>
      <ul>{group.skills.map(skill => line(skill.name, skill.title, skill.summary, true))}</ul>{at === GROUPS.length - 1 && <p class="muted">Drafts stay in your client. AIRK never sends them.</p>}</section>)}
      {gone.length > 0 && <section class="card" aria-label="Not in this release"><h3><Icon name="box" /> Not in this release</h3><ul>{gone.map(row => line(row.name, titleOf(row.name), 'You can remove it.', false))}</ul></section>}</div>
    <footer class="page-foot"><div class="grow"><p role="status"><strong>{counted.length} of {ALL.length} selected</strong></p>
      <p class="path">{read.value && visibleText(read.value.destination.path)}</p></div>
      <Button look="link" onClick={() => show(LIST)}>Cancel</Button>
      {managed.length > 0 && <Button id="skills-review-removal" look="link" onClick={() => show(reviewing(folder, 'remove', { kind: 'names', names: managed }, 'skills', 'skills-review-removal'))}>Review removal of {managed.length}</Button>}
      {older.length > 0 && <Button id="skills-review-update" look="link" onClick={() => show(reviewing(folder, 'update', { kind: 'names', names: older }, 'skills', 'skills-review-update'))}>Review update of {older.length}</Button>}
      <Button id="skills-review" look="primary" icon="arrow" disabled={counted.length === 0} onClick={() => show(reviewing(folder, 'install', selection, 'skills', 'skills-review'))}>Review {plural(counted.length, 'skill')}</Button></footer>
  </>;
}

const TITLES: Readonly<Record<Action, string>> = { install: 'Review skill installation', update: 'Review skill update', remove: 'Review skill removal' };
const VERBS: Readonly<Record<Action, string>> = { install: 'Install', update: 'Update', remove: 'Remove' };
const HOME = 'skills-ended';

function ReviewHeading({ children, id }: { children: string; id?: string }): JSX.Element {
  const heading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => heading.current?.focus(), []);
  return <h2 id={id} ref={heading} tabIndex={-1}>{children}</h2>;
}

export function ReviewSkills({ view: { asked, from, opener }, show }: { view: Extract<SkillsView, { name: 'skill-review' }>; show: Show }): JSX.Element {
  const folder: Folder = { client: asked.client, shared: asked.shared === true };
  // What was reviewed stays as it is. The service compares it again before the change.
  const read = useRead(signal => previewSkills(asked, signal), []), draft = useDraft<Choice>(DRAFT, atFirst);
  const [ended, setEnded] = useState<{ review: SkillReview; value: Ended } | null>(null);
  const review = read.busy ? null : read.value, back = () => show(from === 'skills' ? { name: 'skills' } : LIST), choose = () => show({ name: 'skills' });
  // A review that Agent setup asked for has no choice of its own yet.
  const edit = () => { if (from === 'list' && review) draft.set({ mode: asked.action === 'install' ? 'all' : 'custom', names: review.changes.map(change => change.skill.name) }); choose(); };
  return <>
    <nav class="crumbs" aria-label="Location"><Button look="link" onClick={() => show(LIST)}>Agent setup</Button><span aria-hidden="true">/</span><Button look="link" onClick={choose}>AIRK skills</Button><span aria-hidden="true">/</span><span>{CLIENTS[asked.client].label}</span></nav>
    {ended ? <SkillsEnd {...ended} folder={folder} show={show} />
      : review === null ? <><ReviewHeading key={read.busy ? 'loading' : 'refused'}>{TITLES[asked.action]}</ReviewHeading>{read.busy ? <p class="muted" role="status">Comparing your personal folder with this release…</p> : <><Trouble failure={read.failure} again={read.again} /><Button look="link" onClick={back}>Cancel</Button></>}</>
      : writes(review) === 0 ? <><ReviewHeading key="unchanged">{TITLES[review.action]}</ReviewHeading><Proposal review={review} folder={folder} edit={edit} />
        <footer class="page-foot"><strong class="grow">Nothing to change.</strong><Button look="primary" onClick={back}>Back</Button></footer></>
      : <ReviewOf<Ended> key={review.request_id} page title={TITLES[review.action]} opener={opener} home={HOME} confirm={review.confirm} action={`${VERBS[review.action]} ${writes(review)}`}
        changing={typed => changing(asked, review, typed, from === 'skills' ? draft.id : null)}
        onCancel={back} onAgain={read.again} onDone={value => setEnded({ review, value })}><Proposal review={review} folder={folder} edit={edit} /></ReviewOf>}
  </>;
}

/** Exactly what the approval covers. */
function Proposal({ review, folder, edit }: { review: SkillReview; folder: Folder; edit(): void }): JSX.Element {
  const { destination, action, changes } = review, [files, setFiles] = useState(false);
  const of = (plan: SkillReview['changes'][number]['plan']) => changes.filter(change => change.plan === plan).map(change => change.skill);
  const kept = of('kept'), groups = GROUPS.map(group => ({ ...group, own: changes.filter(({ skill }) => group.skills.some(item => item.name === skill.name)) })).filter(group => group.own.length > 0);
  const others = changes.filter(({ skill }) => !skillOf(skill.name)).map(({ skill }) => skill.name);
  const lines: readonly [string, readonly Row[]][] = [['Install', of('install')], ['Update', of('update')], ['Remove', of('remove')], [action === 'remove' ? 'Not there' : 'Already current', of('unchanged')]];
  const copies = otherCopies(destination.client, [...of('install'), ...of('update'), ...of('remove')]);
  return <>
    <p class="muted">Only the changes listed here are made in your personal folder. <Pill tone="quiet">AIRK {review.release}</Pill></p>
    <div class="card"><div class="card-row"><Icon name="folder" size={24} /><div class="grow"><p class="mono" data-skill-folder>{visibleText(destination.path)}</p>{folderFacts(destination).map(line => <p key={line} class="muted">{line}</p>)}</div>
      <Button look="link" icon="document" expanded={files} onClick={() => setFiles(!files)}>{files ? 'Hide files' : action === 'remove' ? 'View files' : 'View package files'}</Button></div>
      {files && <SkillFiles folder={folder} rows={changes.map(change => change.skill)} />}</div>
    <div class="split skill-split"><section class="card" aria-label="Selected skills"><div class="section-head"><h3>{changes.length} selected</h3><Button look="link" onClick={edit}>Edit selection</Button></div>
      <ul class="lines">{groups.map(group => <li key={group.name}><Icon name={group.icon} /><div class="grow"><strong>{group.name}</strong><p class="muted">{group.own.map(({ skill }) => titleOf(skill.name)).join(' · ')}</p></div><span class="muted">{plural(group.own.length, 'skill')}</span></li>)}
        {others.length > 0 && <li><Icon name="box" /><div class="grow"><strong>Not in this release</strong><p class="muted">{titlesOf(others)}</p></div></li>}</ul></section>
      <section class="card" aria-label="Changes"><h3>Changes</h3>
        <ul class="lines">{lines.filter(([, rows]) => rows.length > 0).map(([word, rows]) => <li key={word}><div class="grow"><strong>{word}</strong><p class="muted">{titlesOf(rows.map(row => row.name))}</p></div><strong>{rows.length}</strong></li>)}
          {kept.length > 0 && <li><div class="grow"><strong>Left alone</strong><p class="muted">AIRK does not touch them.</p></div><strong>{kept.length}</strong></li>}</ul>
        {kept.map(row => <Kept key={row.name} folder={folder} row={row} why={keptText(action, row)} />)}</section></div>
    {copies.length > 0 && <Notice>{copies.map(line => <p key={line}>{line}</p>)}</Notice>}
    <LeftBehind paths={review.left_behind} />
    <p class="muted">{action === 'remove' ? 'AIRK removes only copies that it installed and nobody changed.' : 'The files are part of the installed AIRK. Nothing is downloaded.'} MCP access and your project files stay unchanged.</p>
  </>;
}
function Kept({ folder, row, why }: { folder: Folder; row: Row; why: string }): JSX.Element {
  const [files, setFiles] = useState(false);
  return <div class="notice wait"><Icon name="warning" /><div class="grow"><strong>{titleOf(row.name)}</strong>: {why}.</div>
    {row.files.length > 0 && <Button look="link" icon="document" label={`${files ? 'Hide' : 'Compare'} files for ${titleOf(row.name)}`} expanded={files} onClick={() => setFiles(!files)}>{files ? 'Hide files' : 'Compare files'}</Button>}
    {files && <Compared folder={folder} name={row.name} />}</div>;
}

const OUTCOMES = { installed: 'installed', updated: 'updated', removed: 'removed', unchanged: 'unchanged', kept: 'left alone', failed: 'failed', pending: 'not attempted' } as const;
const DONE: Readonly<Record<Action, string>> = { install: 'installed', update: 'updated', remove: 'removed' };
/** What stands on the disk after the change, and what AIRK cannot know. */
function SkillsEnd({ review, folder, value, show }: { review: SkillReview; folder: Folder; value: Ended; show: Show }): JSX.Element {
  const [files, setFiles] = useState(false), { action, destination } = review, { label, look, mark } = CLIENTS[folder.client];
  const { result, found } = value;
  const { complete: whole, verified: checked, left, observed } = value.assessment;
  const planned = new Set(review.changes.filter(change => change.plan !== 'kept').map(change => change.skill.name));
  const current = (result ? result.results.map(row => row.skill) : found?.skills ?? [])
    .filter(row => planned.has(row.name) && row.state === 'current' && row.managed);
  const changed = result ? action === 'remove' ? result.counts.removed : verifiedWrites(result, 'installed') + verifiedWrites(result, 'updated')
    : action === 'remove' ? observed.filter(row => row.plan === 'remove' && (row.found?.state ?? 'missing') === 'missing').length : current.length;
  const success = result ? plural(changed, 'skill') + ' ' + DONE[action] : action === 'remove' ? plural(changed, 'reviewed skill') + ' absent' : plural(changed, 'managed skill') + ' found';
  const tried = skillOf(current.some(row => row.name === 'airk-review') ? 'airk-review' : current[0]?.name ?? '');
  return <>
    <div class={`banner ${whole ? 'good' : 'wait'}`}><span class="tile"><Icon name={whole ? 'check' : 'warning'} size={24} /></span>
      <div class="grow"><ReviewHeading id={HOME}>{whole ? success : 'Not every skill has the requested state'}</ReviewHeading>
        {result && !whole && <p>{totals(result)}</p>}<p class="mono" data-skill-folder>{visibleText(destination.path)}</p></div>
      {current.length > 0 && <Button look="link" icon="folder" expanded={files} onClick={() => setFiles(!files)}>{files ? 'Hide files' : 'View files'}</Button>}</div>
    {result === null && <p class="muted">The answer of AIRK was lost. These are the results of checking the folder again.</p>}
    {files && <div class="card"><SkillFiles folder={folder} rows={current} /></div>}
    {result && result.results.some(row => row.error || row.outcome === 'kept' || row.outcome === 'failed' || row.outcome === 'pending') && <section class="card" aria-label="Each skill"><h3>Each skill</h3>
      <ul class="lines">{result.results.map(row => <li key={row.skill.name}><strong class="name">{titleOf(row.skill.name)}</strong><span class="grow">{(row.outcome === 'installed' || row.outcome === 'updated') && !verifiedWrite(row) ? 'needs verification' : OUTCOMES[row.outcome]}{row.outcome === 'kept' && `: ${keptText(action, row.skill)}`}{row.error && <>. {visibleText(row.error.message)}</>}</span></li>)}</ul></section>}
    {result === null && !whole && <section class="card" aria-label="Each skill"><h3>Each skill</h3>
      <ul class="lines">{observed.map(({ plan, skill, found: row }) => <li key={skill.name}><strong class="name">{titleOf(skill.name)}</strong>
        <span class="grow">{plan === 'kept' && 'left alone: '}{row ? stateText(row) : 'not found'}</span></li>)}</ul></section>}
    {!checked && <p class="muted">{skillUncertainty(checked, [])}</p>}
    <LeftBehind paths={left} />
    {action === 'remove' ? changed > 0 && <p>A session in {label} that is already open can still use them.</p>
      : tried && <section class="card" aria-label={`Try ${tried.title} in ${label}`}><h3>Try {tried.title} in {label}</h3>
        <p class="muted">Open a new session in {label} and {look}. Then try this example:</p><Command>{`${mark}${tried.name} ${tried.example}`}</Command>
        <ul class="lines"><li><span class="grow">Package files</span><strong class={whole ? 'accent' : 'muted'}>{whole ? `${current.length} verified` : 'Look at them first'}</strong></li>
          <li><span class="grow">Client discovery</span><strong class="muted">Check in {label}</strong></li>
          <li><span class="grow">Retrieval with {tried.title}</span><strong class="muted">Not yet tested</strong></li></ul></section>}
    <footer class="page-foot">{action !== 'remove' && <><Button look="link" icon="refresh" onClick={() => show(reviewing(folder, 'update', { kind: 'all' }, 'list', 'skills-update'))}>Check for updates</Button>
      <Button look="link" onClick={() => show(reviewing(folder, 'remove', { kind: 'all' }, 'list', 'skills-remove'))}>Review removal</Button></>}
      <span class="grow" /><Button look="primary" onClick={() => show(LIST)}>Done</Button></footer>
  </>;
}

/** One closed section for each skill. Its files are read when it opens. */
function SkillFiles({ folder, rows }: { folder: Folder; rows: readonly Row[] }): JSX.Element {
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  return <div class="skill-files">{rows.map(row => <details key={row.name} onToggle={event => { if (event.currentTarget.open) setOpen(now => new Set(now).add(row.name)); }}>
    <summary>{titleOf(row.name)}</summary>{open.has(row.name) && <Compared folder={folder} name={row.name} />}</details>)}</div>;
}
/** The files of this release beside the files in the folder. */
function Compared({ folder, name }: { folder: Folder; name: string }): JSX.Element {
  const read = useRead(signal => compareSkill(folder, name, signal), [folder.client, folder.shared, name]), found = read.value;
  return <div class="compared"><Trouble failure={read.failure} again={read.again} />{found === null ? read.failure === null && <p class="muted" role="status">Reading the files…</p>
    : <>{found.files.length === 0 && <p>AIRK cannot compare this copy: {stateText(found.skill)}.</p>}{found.files.map(file => <ComparedFile key={file.path} file={file} found={found} />)}</>}</div>;
}
const FILES = { changed: 'Changed', missing: 'Missing here', extra: 'Only here' } as const;
function ComparedFile({ file, found }: { file: SkillComparison['files'][number]; found: SkillComparison }): JSX.Element {
  const there = found.skill.state !== 'missing', word = !there ? null : file.state ? FILES[file.state] : 'Same';
  const text = (title: string, value: string | null | undefined) => typeof value === 'string' && <figure><figcaption class="muted">{title}</figcaption><pre class="terminal" tabIndex={0} aria-label={`${title}: ${visibleText(file.path)}`}>{visibleText(value)}</pre></figure>;
  return <section><h4 class="mono">{visibleText(file.path)} {word && <Pill tone={word === 'Same' ? 'quiet' : 'wait'}>{word}</Pill>}</h4>
    {file.omitted ? <p class="muted">There is too much text to show it here.</p> : typeof file.release_text !== 'string' && typeof file.local_text !== 'string' ? <p class="muted">This file is not text.</p>
      : <div class="pair">{text(`AIRK ${found.release}`, file.release_text)}{there && word !== 'Same' && text('Your copy', file.local_text)}</div>}</section>;
}
