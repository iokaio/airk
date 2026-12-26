// SPDX-License-Identifier: Apache-2.0
// Generated files on a page: what AIRK leaves out, what the person keeps, and
// the actions that change it. Every change goes through a review.
import type { ComponentChildren, JSX } from 'preact';
import type { FolderPlace } from '../operations';
import { Icon } from '../icons';
import { foundText, inWords, placeWords, samePlace, WHAT, type FoundFiles, type FoundPlace, type GeneratedFiles, type Place } from './generatedFiles';
import { Button, Notice } from './parts';
import { PathForm, type Chosen, type Root } from './paths';
import { sized } from './sizeCheck';

type SourceName = (source: string) => string | null;
const Words = ({ own, folders = null, of }: { own: Place; folders?: number | null; of?: SourceName }): JSX.Element => {
  const { name, where } = placeWords(own, folders, of);
  return <span class="grow"><span class="mono">{name}</span>{where}</span>;
};

/** The folders with these files, one line for all that a person can keep in one step. */
export function Found({ found, of, action }: { found: FoundFiles; of?: SourceName; action?(own: FoundPlace, at: number): ComponentChildren }): JSX.Element {
  return <>
    <ul class="lines">{found.places.map((own, at) => <li key={own.root + inWords(placeWords(own))}><Icon name="folder" /><Words own={own} folders={own.folders} of={of} />
      <span class="muted">{own.packages && 'Installed Python packages, '}{sized(own)}</span>{action?.(own, at)}</li>)}</ul>
    {found.cut && <p class="muted">More folders are not listed here. The total counts them all.</p>}
  </>;
}
function Kept({ kept, of, action, busy, onChange }: { kept: readonly Place[]; of?: SourceName; action: string; busy: boolean; onChange(own: Place, opener: string): void }): JSX.Element {
  return <ul class="lines">{kept.map((own, at) => { const id = `kept-${at}`; return <li key={own.root + inWords(placeWords(own))}><Icon name="folder" /><Words own={own} of={of} />
    <Button id={id} look="link" disabled={busy} label={`${action}: ${inWords(placeWords(own, null, of))}`} onClick={() => onChange(own, id)}>{action}</Button></li>; })}</ul>;
}
const KEEP = 'Keep in the index', AGAIN = 'Leave out again';
const keepButton = (busy: boolean, of: SourceName | undefined, onKeep: (own: Place, opener: string) => void) => (own: FoundPlace, at: number): JSX.Element =>
  <Button id={`keep-${at}`} look="link" disabled={busy} label={`${KEEP}: ${inWords(placeWords(own, own.folders, of))}`} onClick={() => onKeep(own, `keep-${at}`)}>{KEEP}</Button>;

/** The choice for a new folder, which has one source folder here. */
export type SetupChoice = { on: boolean; kept: readonly FolderPlace[] };
/** In the review of a new folder. `generated` is null if AIRK did not finish looking. Every choice is reviewed again. */
export function SetupGenerated({ choice, generated, disabled, onChoose }: { choice: SetupChoice; generated: GeneratedFiles | null; disabled: boolean; onChoose(next: SetupChoice): void }): JSX.Element {
  const { on, kept } = choice, found = generated?.leftOut ?? null, places = kept.map((place): Place => ({ root: '', alias: null, place }));
  return <section class="part" aria-label="Generated files">
    <div class="section-head"><h4>Generated files</h4><Button look="link" disabled={disabled} onClick={() => onChoose({ on: !on, kept })}>{on ? 'Index them all' : 'Leave them out'}</Button></div>
    <p>{!on ? `AIRK indexes ${WHAT}, together with all other files.`
      : found ? `AIRK leaves out ${foundText(found)}. These are ${WHAT}.`
      : generated ? `AIRK leaves out ${WHAT}. It found none${kept.length ? ' apart from those that you keep' : ''}.`
      : `AIRK leaves out ${WHAT}. It is not known yet how many there are.`}</p>
    {on && found && <Found found={found} action={keepButton(disabled, undefined, own => onChoose({ on, kept: [...kept, own.place] }))} />}
    {on && kept.length > 0 && <><p>You keep these in the index:</p><Kept kept={places} busy={disabled} action={AGAIN} onChange={own => onChoose({ on, kept: kept.filter(other => !samePlace(other, own.place)) })} /></>}
  </section>;
}

/** What the card of an existing index asks for. The page adds the review. */
export type GeneratedStep = { kind: 'on' | 'off' | 'dismiss' } | { kind: 'keep' | 'leave out'; own: Place; found?: FoundPlace };
/** On the Exclusions page. `field` is the id of its path field. */
export function GeneratedCard({ folder, files, roots, of, field, draft, busy, onStep, onEdit }: {
  folder: string; files: GeneratedFiles; roots: readonly Root[]; of: SourceName; field: string; /** The name under which the typed path is kept. */ draft: string; busy: boolean;
  onStep(step: GeneratedStep, opener: string): void; onEdit(): void;
}): JSX.Element | null {
  const { state, pending, kept, leftOut, suggested } = files, turn = (kind: 'on' | 'off' | 'dismiss', text: string) => <Button id={`generated-${kind}`} disabled={busy} onClick={() => onStep({ kind }, `generated-${kind}`)}>{text}</Button>;
  if (state === 'suggested') return suggested && <section class="card" aria-label="Generated files">
    <h3>Generated files</h3>
    <p>AIRK found {foundText(suggested)} in {folder}. These are {WHAT}. They are in the index now, and AIRK can leave them out.</p>
    <Found found={suggested} of={of} />
    <div class="actions">{turn('on', 'Leave them out')}<Button id="generated-dismiss" look="link" disabled={busy} onClick={() => onStep({ kind: 'dismiss' }, 'generated-dismiss')}>Do not suggest this again</Button></div>
  </section>;
  return <section class="card" aria-label="Generated files">
    <h3>Generated files</h3>
    {state === 'off' ? <p>AIRK indexes {WHAT}, together with all other files. You chose this.</p>
      : leftOut ? <p>AIRK leaves out {foundText(leftOut)}. These are {WHAT}. Searches do not find what is in them.</p>
      : pending ? <p>AIRK leaves out {WHAT}. It says how many there are after the next complete check of this folder.</p>
      : <p>AIRK leaves out {WHAT}. The last check found none{kept.length ? ' apart from those that you keep' : ''}.</p>}
    {leftOut && <Found found={leftOut} of={of} action={keepButton(busy, of, (own, opener) => onStep({ kind: 'keep', own, found: own as FoundPlace }, opener))} />}
    {kept.length > 0 && <><h4>{state === 'off' ? 'Kept when you leave them out again' : 'Kept in the index'}</h4><Kept kept={kept} of={of} busy={busy} action={AGAIN} onChange={(own, opener) => onStep({ kind: 'leave out', own }, opener)} /></>}
    {state === 'on' && <PathForm field={field} draft={draft} label="Folder to keep in the index" action="Keep" disabled={busy} files={false} roots={roots} onEdit={onEdit} onAdd={(own: Chosen) => onStep({ kind: 'keep', own: { root: own.root, alias: null, place: { path: own.path } } }, field)} />}
    <div class="actions">{state === 'on' ? turn('off', 'Index them all') : turn('on', 'Leave them out')}</div>
  </section>;
}

/** On the folder itself, as long as the person has not decided. */
export const Suggestion = ({ found, onOpen }: { found: FoundFiles; onOpen(): void }): JSX.Element =>
  <Notice action={<Button look="link" onClick={onOpen}>Decide what to do</Button>}>AIRK found {foundText(found)} that a program wrote by itself, such as logs. It can leave them out of the index.</Notice>;
