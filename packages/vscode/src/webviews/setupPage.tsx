// SPDX-License-Identifier: Apache-2.0
// Local setup from the installer in this extension: one review, one choice. The
// installer decides what it would do, and the user approves exactly that.
import type { JSX } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { pathOf } from '../../../admin/src/address';
import { Icon } from '../../../admin/src/icons';
import { Button, Field, Notice, Pill } from '../../../admin/src/manage/parts';
import type { Go } from '../../../admin/src/navigation';
import { DOWNLOADS, shortcutName, type SetupAction, type ShortcutChoice } from '../setup/view';
import { useWindow } from './parts';
import { act } from './port';
import { APPROVE, receiptFor, reviews, wordsFor } from './setupWords';

const Crumbs = (): JSX.Element => <p class="crumbs muted">VS Code extension <span aria-hidden="true">/</span> Local setup</p>;

export function SetupPage({ go, asked }: { go: Go; /** The user chose setup in this window. */ asked: boolean }): JSX.Element {
  const { setup: view } = useWindow(), { step, offer } = view, words = wordsFor(view), review = step.kind === 'reviewed' ? step.review : null, id = step.kind === 'reviewed' ? step.id : '';
  const [shortcut, setShortcut] = useState(false), [details, setDetails] = useState(false), [accepted, setAccepted] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null), started = useRef(false);
  useEffect(() => act({ kind: 'setup-open' }), []);
  // One review, which changes nothing, as soon as this window knows what is installed.
  useEffect(() => {
    if (!asked || started.current || step.kind !== 'idle' || view.unavailable || view.bundle !== 'present' || !reviews(offer)) return;
    started.current = true;
    act({ kind: 'setup-review' });
  }, [asked, offer, step.kind, view.unavailable, view.bundle]);
  useLayoutEffect(() => { setShortcut(false); setAccepted(false); }, [id]);
  useLayoutEffect(() => { heading.current?.focus({ preventScroll: true }); }, [words.title, shortcut]);

  const approve = (action: SetupAction, choice?: ShortcutChoice) => act({ kind: 'setup-approve', review: id, action, acknowledged: accepted, ...(choice ? { shortcut: choice } : {}) });
  if (shortcut && review?.action === 'install') return <Shortcut program={review.locations.program} signed={view.bundled?.signed === true} heading={heading} cancel={() => setShortcut(false)} install={choice => approve('install', choice)} />;

  const done = step.kind === 'done' ? step.result : null, next = step.kind === 'failed' ? step.next : undefined, blocked = review !== null && review.blockers.length > 0;
  // What is installed now. A finished setup keeps its own version and folder in its receipt below.
  const installed = view.installed?.version ?? (offer === 'install' ? 'Not installed' : review?.installed?.version ?? 'Unknown');
  const program = view.installed?.program ?? review?.locations.program, unusable = view.unavailable !== undefined, looking = !unusable && view.bundle === 'unknown';
  const openAdmin = <Button look="primary" icon="arrow" onClick={() => go(pathOf('folders'))}>Open Admin</Button>;
  const again = <Button look="primary" icon="refresh" onClick={() => act({ kind: next !== 'check' && !done && reviews(offer) && !unusable || blocked ? 'setup-review' : 'check' })}>Check again</Button>;
  const updateExtension = <Button look="primary" onClick={() => act({ kind: 'update-extension' })}>Update extension</Button>;
  function primary(): JSX.Element | null {
    if (step.kind === 'reviewing') return <Button look="primary" busy>Reading</Button>;
    if (step.kind === 'working') return <Button look="primary" busy>{step.action === 'start' ? 'Starting' : 'Setting up'}</Button>;
    if (next === 'update-extension') return updateExtension;
    if (step.kind === 'failed' || blocked) return again;
    if (review?.action === 'reuse') return offer === 'connected' ? openAdmin : again;
    if (review) return review.action === 'install' ? <Button look="primary" icon="arrow" disabled={review.needsAcknowledgement && !accepted} onClick={() => setShortcut(true)}>Choose shortcut</Button>
      : <Button look="primary" disabled={review.needsAcknowledgement && !accepted} onClick={() => approve(review.action)}>{APPROVE[review.action]}</Button>;
    if (offer === 'standalone') return again;
    if (offer === 'connected') return openAdmin;
    if (offer === 'start') return <Button look="primary" onClick={() => act({ kind: 'start' })}>Start service</Button>;
    if (offer === 'update_extension') return updateExtension;
    if (reviews(offer) && looking) return null;
    if (reviews(offer) && !unusable) return <Button look="primary" onClick={() => act({ kind: 'setup-review' })}>{offer === 'install' ? 'Review setup' : offer === 'repair' ? 'Review repair' : 'Review upgrade'}</Button>;
    return offer === 'wait' ? null : again;
  }
  return <div class="page setup"><div class="narrow-page">
    <Crumbs />
    <header><h1 ref={heading} tabIndex={-1}>{words.title}</h1><p class="muted">{words.lead}</p></header>
    <section class="card" aria-label={`AIRK for ${view.platform}`}>
      <div class="section-head"><h2><Icon name="box" size={24} /> AIRK for {view.platform}</h2><Pill tone={words.tone}>{words.pill}</Pill></div>
      <table><thead><tr><th scope="col">Component</th><th scope="col">Installed</th><th scope="col">Bundled</th></tr></thead>
        <tbody>{[['Local service', 'airksvc'], ['Command line', 'airk']].map(([name, file]) => <tr key={file}><td>{name} · <span class="mono">{file}</span></td>
          <td class="mono">{installed}</td><td class="mono">{view.bundled?.version ?? (looking ? 'Checking' : 'Not included')}</td></tr>)}</tbody></table>
      {offer === 'standalone' && <div class="part">
        <p>Setup leaves your 1.9 indexes and settings in place. AIRK 1.10 starts with empty storage. Add your folders again to rebuild the indexes and review agent access.</p>
        <a class="button primary" href={DOWNLOADS}>Download AIRK 1.10</a>
      </div>}
      {program && <div class="part"><h3>Installation folder</h3><p class="path">{program}</p></div>}
      {review?.installed?.shortcut && <p>The command shortcut <code>{review.installed.shortcut.name}</code> stays as it is.</p>}
      {step.kind === 'reviewed' && step.changed && <Notice>The computer changed after the last review, so nothing was done. This is the current review.</Notice>}
      {review?.damage && <Notice>Setup found a problem with <span class="mono">{review.damage}</span>.</Notice>}
      {blocked && <Notice tone="bad"><ul class="plain">{review!.blockers.map(blocker => <li key={blocker}>{blocker}</li>)}</ul></Notice>}
      {review && !blocked && !review.needsAcknowledgement && review.action !== 'reuse' && <Notice tone="good">{view.bundled?.signed ? 'Publisher verified.' : 'The installer matches this extension.'} Folders and agent settings stay unchanged.</Notice>}
      {review?.needsAcknowledgement && !blocked && <div class="ask"><p class="summary-text">{review.summary.trim()}</p>
        <label class="check"><input type="checkbox" checked={accepted} onChange={event => setAccepted(event.currentTarget.checked)} /><span>I understand that this removes the earlier installation and its indexes.</span></label></div>}
      {step.kind === 'working' && step.action !== 'start' && <Notice>Setup is running. It continues when you close this window.</Notice>}
      {step.kind === 'failed' && <Notice tone="bad"><p class="summary-text">{step.message}</p>{step.folder && <p class="path">Setup kept its files in {step.folder}.</p>}</Notice>}
      {done && <Notice tone="good"><p>{receiptFor(done)}</p>
        {done.state === 'complete' && done.summary && <p class="summary-text">{done.summary}</p>}
        {done.installed && <p class="path">{done.installed.program}</p>}
        {done.installed?.shortcut && <p>The command shortcut <code>{done.installed.shortcut.name}</code> is <span class="path">{done.installed.shortcut.path}</span>.</p>}
        <p>Open a new terminal and run {done.installed?.shortcut && <><code>{done.installed.shortcut.name} version</code> or </>}<code>airk version</code>.</p></Notice>}
      {view.unavailable && <Notice>{view.unavailable}</Notice>}
      {details && <div class="part" id="setup-details"><h3>Setup details</h3>
        {review ? <dl class="summary">{([['Programs', review.locations.program], ['Indexes', review.locations.data], ['Service state', review.locations.state], ['Cache', review.locations.cache], ['Logs', review.locations.logs]] as const).flatMap(([name, value]) => [<dt key={name}>{name}</dt>, <dd key={name + '-at'} class="path">{value}</dd>])}</dl>
          : <p class="muted">The review shows each folder before anything is placed there.</p>}
        {review && !review.needsAcknowledgement && review.summary.trim() !== '' && <p class="summary-text">{review.summary.trim()}</p>}
        <div class="actions"><Button look="link" icon="book" onClick={() => act({ kind: 'setup-guide' })}>Installation guide</Button><Button look="link" onClick={() => act({ kind: 'setup-log' })}>Show AIRK log</Button></div></div>}
    </section>
    <div class="actions spread"><button type="button" class="button link" aria-expanded={details ? 'true' : 'false'} aria-controls="setup-details" onClick={() => setDetails(now => !now)}><Icon name="sheet" /><span>View setup details</span></button>
      <span class="actions">{review?.action === 'reuse' && !blocked && <Button look="link" onClick={() => approve('repair')}>{APPROVE.reuse}</Button>}
        {step.kind === 'idle' && view.update && !unusable && <Button onClick={() => act({ kind: 'setup-review' })}>Review upgrade</Button>}
        {unusable && reviews(offer) && <Button onClick={() => go(pathOf('help'))}>Help</Button>}
        {!done && next !== 'check' && (offer !== 'connected' || review !== null && review.action !== 'reuse') && step.kind !== 'working' && <Button onClick={() => act({ kind: 'setup-later' })}>Not now</Button>}{primary()}</span></div>
  </div></div>;
}

function Shortcut({ program, signed, heading, cancel, install }: { program: string; signed: boolean; heading: { current: HTMLHeadingElement | null }; cancel(): void; install(choice: ShortcutChoice): void }): JSX.Element {
  const [kind, setKind] = useState<ShortcutChoice['kind']>('automatic'), [name, setName] = useState(''), wrong = kind === 'named' && !shortcutName(name);
  const typed = kind === 'automatic' ? 'rk' : kind === 'named' && !wrong ? name : null;
  const row = (value: ShortcutChoice['kind'], label: JSX.Element) => <label class="check"><input type="radio" name="shortcut" value={value} checked={kind === value} onChange={() => setKind(value)} />{label}</label>;
  return <div class="page setup"><form class="narrow-page" onSubmit={event => { event.preventDefault(); if (!wrong) install(kind === 'named' ? { kind, name } : { kind }); }}>
    <Crumbs />
    <header><h1 ref={heading} tabIndex={-1}>Choose a command shortcut</h1><p class="muted">The local service and command line work with or without VS Code.</p></header>
    <section class="card">
      <div class="section-head"><h2><Icon name="box" size={24} /> AIRK service and CLI</h2>{signed && <Pill tone="good">Publisher verified</Pill>}</div>
      <p class="path">{program}</p>
      <dl class="summary part"><dt>Command line</dt><dd><code>airk</code> <span class="muted">Always installed</span></dd></dl>
      <fieldset class="part"><legend>Shortcut</legend>
        {row('automatic', <span><code>rk</code> <span class="muted">Used when the name is free</span></span>)}
        {row('named', <span>Custom name</span>)}
        {kind === 'named' && <Field label="Shortcut name" value={name} onInput={setName} mono note="Start with a letter. Use letters, digits, - and _." />}
        {row('none', <span>No shortcut</span>)}
      </fieldset>
      <Notice tone="good">After setup, open a new terminal and run {typed && <><code>{typed} version</code> or </>}<code>airk version</code>.</Notice>
    </section>
    <div class="actions spread"><span /><span class="actions"><Button onClick={cancel}>Cancel</Button><Button look="primary" type="submit" disabled={wrong}>Install</Button></span></div>
  </form></div>;
}
