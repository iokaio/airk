// SPDX-License-Identifier: Apache-2.0
// The size of a folder under review, next to what AIRK can index. When it is
// too large, the person chooses which of its subfolders to leave out. Nothing
// is saved here: the choice goes back into the draft, which is reviewed again.
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { visibleText } from '../helpText';
import { Button, Notice, plural, size, Trouble } from './parts';
import type { GeneratedFiles } from './generatedFiles';
import type { Reply } from './native';
import { holds, keyOf, kindPlace, kindsOf, rest, sized, together, within, type Kind, type Measured, type Place, type Size, type SizeCheck, type SizedFolder } from './sizeCheck';

type State = { step: 'measuring' } | { step: 'stopped' } | { step: 'done'; reply: Reply<Measured> };
type Ways = {
  /** The name of a source folder, where an index has several. */
  of?(source: string): string | null;
  /** The review is about an index with other exclusions than now, and not about a new folder. */
  indexed?: boolean;
  disabled: boolean;
  /** Reviews again without these folders. Without it the sizes are only shown. */
  onLeaveOut?(folders: readonly Place[]): void;
};

/** `subject` is what is under review. Another one is measured again. `generated` stands after the size when the look has ended, and gets null if it found no answer. */
export function SizeReview({ subject, measure, generated, ...ways }: Ways & { subject: unknown; measure(signal: AbortSignal): Promise<Reply<Measured>>; generated?(found: GeneratedFiles | null): JSX.Element | null }): JSX.Element {
  const [state, setState] = useState<State>({ step: 'measuring' }), [turn, setTurn] = useState(0), running = useRef<AbortController | null>(null);
  useEffect(() => {
    const ended = running.current = new AbortController();
    setState({ step: 'measuring' });
    void measure(ended.signal).then(reply => { if (!ended.signal.aborted) setState({ step: 'done', reply }); });
    return () => ended.abort();
  }, [subject, turn]);
  const stop = () => { running.current?.abort(); setState({ step: 'stopped' }); }, again = () => setTurn(now => now + 1);
  return <><section class="part size-check" aria-label="Size of this folder">
    <h4>{ways.indexed ? 'Size after this change' : 'Size'}</h4>
    {state.step === 'measuring' ? <div class="section-head"><p role="status">Measuring this folder…</p><Button look="link" onClick={stop}>Stop measuring</Button></div>
      : state.step === 'stopped' ? <Notice action={<Button look="link" disabled={ways.disabled} onClick={again}>Measure again</Button>}>You stopped the measurement, so it is not known whether this folder fits.</Notice>
      : !state.reply.ok ? <Trouble failure={{ ...state.reply.failure, unknown: false }} again={again} />
      : <Found check={state.reply.value.size} again={again} {...ways} />}
  </section>
  {state.step !== 'measuring' && generated?.(state.step === 'done' && state.reply.ok ? state.reply.value.generated : null)}</>;
}

const most = (limits: Size): string => `AIRK indexes at most ${size(limits.bytes)} and ${plural(limits.files, 'file')} from one folder.`;
const TEXT = 'AIRK also limits the text that it reads out of the files. It checks that limit only while it indexes.';

function Found({ check, of, indexed = false, disabled, again, onLeaveOut }: Ways & { check: SizeCheck; again(): void }): JSX.Element {
  const repeat = <Button look="link" disabled={disabled} onClick={again}>Measure again</Button>;
  switch (check.state) {
    case 'fits': return <><p>At most {sized(check.measured)}. {most(check.limits)}</p><p class="muted">{TEXT}</p></>;
    case 'unavailable': return <Notice action={repeat}>AIRK could not measure this folder now, so it is not known whether it fits.</Notice>;
    case 'incomplete': return <>
      <Notice action={repeat}>AIRK did not finish measuring in time, so it is not known whether this folder fits. {check.measured ? `It holds up to ${sized(check.measured)}. ` : ''}{most(check.limits)}</Notice>
      {check.measured !== null && check.folders.length > 0 && onLeaveOut && <Choice check={{ ...check, measured: check.measured }} of={of} first={[]} bound disabled={disabled} onLeaveOut={onLeaveOut}>These are its largest subfolders. You can leave some of them out.</Choice>}
    </>;
    case 'over': return <>
      <Notice>{indexed ? 'This folder is then still too large, so the next update would fail.' : 'This folder is too large, so indexing it would fail.'} It holds {sized(check.measured)}. {most(check.limits)}</Notice>
      {check.suggested.length === 0 ? <><p>{indexed ? 'Leaving out more subfolders is not enough. Leave out more yourself, also single files.'
          : 'Leaving out subfolders is not enough here. A new folder can leave out at most 64 paths. Select Change, and then choose a smaller folder or exclude single files.'}</p>
          {check.folders.length > 0 && <Kinds folders={check.folders} of={of} />}</>
        : onLeaveOut ? <Choice check={check} of={of} first={check.suggested} disabled={disabled} onLeaveOut={onLeaveOut}>{`Choose the subfolders to leave out. AIRK has marked a choice that is enough.${indexed ? ' If you leave out nothing more, AIRK leaves them out by itself after that update.' : ' If you leave out nothing, the first indexing stops, and AIRK then tries to leave out enough subfolders by itself.'}`}</Choice>
        : <><p>After that update AIRK leaves out by itself:</p><Kinds folders={check.suggested} of={of} /></>}
    </>;
  }
}

/** What stands next to the name of folders that share one line. */
export const place = (kind: Kind<Place>): string => kind.folders.length === 1 ? '' : ` ${kindPlace(kind)}`;
export const nameOf = (kind: Kind<Place>, of: Ways['of']): string => {
  const { source, path } = kind.folders[0]!, root = of?.(source) ?? null;
  return `${root === null ? '' : `${root}: `}${visibleText(kind.folders.length === 1 ? path : kind.name)}/`;
};

/** A list of folders with their sizes. Folders of one name in the subfolders of one folder share a line. */
export function Kinds({ folders, of }: { folders: readonly SizedFolder[]; of?: Ways['of'] }): JSX.Element {
  return <ul class="lines">{kindsOf(folders).map(kind => <li key={kind.key}><span class="grow"><span class="mono">{nameOf(kind, of)}</span>{place(kind)}</span><span class="muted">{sized(together(kind.folders))}</span></li>)}</ul>;
}

/** `bound`: every size is the most that it can be. */
function Choice({ check, of, first, bound = false, disabled, onLeaveOut, children }: {
  check: Extract<SizeCheck, { folders: readonly unknown[] }> & { measured: Size }; of?: Ways['of']; first: readonly Place[]; bound?: boolean; disabled: boolean; onLeaveOut(folders: readonly Place[]): void; children: string;
}): JSX.Element {
  const [chosen, setChosen] = useState<ReadonlySet<string>>(() => new Set(first.map(keyOf)));
  const mark = (folders: readonly Place[], on: boolean) => setChosen(now => { const next = new Set(now); for (const own of folders) { if (on) next.add(keyOf(own)); else next.delete(keyOf(own)); } return next; });
  // What lies in a chosen folder goes with it and is not counted twice.
  const marked = check.folders.filter(own => chosen.has(keyOf(own))), covered = (own: Place) => marked.some(outer => holds(outer, own)), left = marked.filter(own => !covered(own));
  const stays = rest(check.measured, left), upTo = bound ? 'up to ' : '';
  return <>
    <fieldset disabled={disabled}><legend>{children}</legend>
      <ul class="lines">{kindsOf(check.folders).map((kind, at) => <Row key={kind.key} of={of} id={`leave-out-${at}`} kind={kind} chosen={chosen} covered={covered} upTo={upTo} mark={mark} />)}</ul></fieldset>
    <p role="status">{left.length === 0 ? 'No subfolder is chosen.'
      : `Without ${left.length === 1 ? 'it' : 'them'}, ${upTo}${sized(stays)} ${stays.files === 1 ? 'stays' : 'stay'}. ${within(stays, check.limits) ? 'This is within these limits.' : bound ? 'This can still be too large.' : 'This is still too large.'}`}</p>
    <div class="actions"><Button disabled={disabled || left.length === 0} onClick={() => onLeaveOut(left)}>Leave out and review again</Button></div>
  </>;
}

/** One folder, or several of one name that a person can open and choose one by one. */
function Row({ id, of, kind, chosen, covered, upTo, mark }: { id: string; of?: Ways['of']; kind: Kind<SizedFolder>; chosen: ReadonlySet<string>; covered(own: Place): boolean; upTo: string; mark(folders: readonly Place[], on: boolean): void }): JSX.Element {
  const [open, setOpen] = useState(false), several = kind.folders.length > 1;
  const inside = kind.folders.every(covered), on = kind.folders.filter(own => chosen.has(keyOf(own)) || covered(own)).length, all = on === kind.folders.length;
  return <li><input id={id} type="checkbox" checked={all} disabled={inside} ref={box => { if (box) box.indeterminate = on > 0 && !all; }} aria-describedby={`${id}-is`} onChange={() => mark(kind.folders, !all)} />
    <label class="grow" for={id}><span class="mono">{nameOf(kind, of)}</span>{place(kind)}</label>
    <span id={`${id}-is`} class="muted">{upTo}{sized(together(kind.folders))}{inside && ', in a chosen folder'}</span>
    {several && <Button look="link" expanded={open} label={`${open ? 'Hide' : 'Show'} the ${kind.folders.length} folders named ${visibleText(kind.name)}`} onClick={() => setOpen(!open)}>{open ? 'Hide folders' : 'Show folders'}</Button>}
    {several && open && <ul class="lines nested">{kind.folders.map((own, at) => <li key={keyOf(own)}><input id={`${id}-${at}`} type="checkbox" checked={chosen.has(keyOf(own)) || covered(own)} disabled={covered(own)} aria-describedby={`${id}-${at}-is`} onChange={() => mark([own], !chosen.has(keyOf(own)))} />
      <label class="mono grow" for={`${id}-${at}`}>{visibleText(own.path)}/</label><span id={`${id}-${at}-is`} class="muted">{upTo}{sized(own)}</span></li>)}</ul>}</li>;
}
