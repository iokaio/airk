// SPDX-License-Identifier: Apache-2.0
// The subfolders that AIRK left out by itself because a folder is over a size
// limit, and the choice of something else to leave out instead of them.
import type { JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import { joinPath } from '../folderPicker';
import { visibleText } from '../helpText';
import { Icon } from '../icons';
import type { Source } from './catalog';
import { count, rec, sizeOf, str, type Rec } from './native';
import { Button, listOf, Notice } from './parts';
import { PathForm, type Chosen } from './paths';
import { Kinds, nameOf, place } from './SizeReview';
import { holds, kindsOf, limitText, sized, together, type Kind, type SizedFolder } from './sizeCheck';

/** One exclusion that AIRK made for size. `source` is the ID of its source folder. */
export type AutoRule = SizedFolder & { id: string; limit: string; /** The limit is on the text that AIRK reads out of the files. */ text: boolean };
/** The exclusion in this row of a policy, or null if a person made it. */
export function autoRule(row: Rec): AutoRule | null {
  const id = str(row.rule_id), source = str(row.source_root_id), path = str(row.path), made = rec(row.size), own = sizeOf(made), allowed = count(made?.allowed);
  const limit = allowed === null ? null : limitText(made?.limit, allowed);
  return row.reason !== 'size' || id === null || source === null || path === null || own === null || limit === null ? null : { ...own, id, source, path, limit, text: made?.limit === 'extracted_bytes' };
}
type SourceName = (source: string) => string | null;

/** What AIRK left out. Every line leads to another choice. */
export function AutoList({ folder, rules, of, busy, removeLabel, onChoose, onRemove, onWhole }: {
  folder: string; rules: readonly AutoRule[]; of: SourceName; busy: boolean;
  removeLabel(rule: AutoRule): string; onChoose(rules: readonly AutoRule[], opener: string): void; onRemove(rule: AutoRule, opener: string): void; /** Leaves out the folder that holds them all. */ onWhole(source: string, path: string, opener: string): void;
}): JSX.Element {
  return <section class="card" aria-label="Left out because of the size">
    <h3>Left out because of the size</h3>
    <p>{folder} is over the {listOf([...new Set(rules.map(rule => rule.limit))])}, so AIRK left out these subfolders by itself. Searches do not find what is in them. You can leave out something else instead.</p>
    <ul class="lines">{kindsOf(rules).map(kind => <AutoKind key={kind.key} {...{ kind, of, busy, removeLabel, onChoose, onRemove, onWhole }} />)}</ul>
  </section>;
}

function AutoKind({ kind, of, busy, removeLabel, onChoose, onRemove, onWhole }: { kind: Kind<AutoRule>; of: SourceName; busy: boolean } & Pick<Parameters<typeof AutoList>[0], 'removeLabel' | 'onChoose' | 'onRemove' | 'onWhole'>): JSX.Element {
  const [open, setOpen] = useState(false), { folders, name, above } = kind, first = folders[0]!, several = folders.length > 1, id = `auto-${first.id}`, whole = `whole-${first.id}`;
  const words = `${nameOf(kind, of)}${place(kind)}`;
  return <li><Icon name="folder" /><span class="grow"><span class="mono">{nameOf(kind, of)}</span>{place(kind)}</span><span class="muted">{sized(together(folders))}</span>
    {several && <Button look="link" expanded={open} label={`${open ? 'Hide' : 'Show'} the ${folders.length} folders named ${visibleText(name)}`} onClick={() => setOpen(!open)}>{open ? 'Hide folders' : 'Show folders'}</Button>}
    <Button id={id} look="link" disabled={busy} label={`Choose something else than ${words}`} onClick={() => onChoose(folders, id)}>Choose something else</Button>
    {!several && <Button id={`include-${first.id}`} look="link" disabled={busy} label={removeLabel(first)} onClick={() => onRemove(first, `include-${first.id}`)}>Remove</Button>}
    {several && open && <ul class="lines nested">
      {folders.map(rule => <li key={rule.id}><span class="mono grow">{visibleText(rule.path)}/</span><span class="muted">{sized(rule)}</span>
        <Button id={`one-${rule.id}`} look="link" disabled={busy} label={`Choose something else than ${rule.path}`} onClick={() => onChoose([rule], `one-${rule.id}`)}>Choose something else</Button>
        <Button id={`include-${rule.id}`} look="link" disabled={busy} label={removeLabel(rule)} onClick={() => onRemove(rule, `include-${rule.id}`)}>Remove</Button></li>)}
      {above && <li><span class="grow muted">All of them are in <span class="mono">{visibleText(above)}/</span>.</span><Button id={whole} look="link" disabled={busy} onClick={() => onWhole(first.source, above, whole)}>{`Leave out all of ${visibleText(above)}`}</Button></li>}
    </ul>}</li>;
}

/** What a person chose instead. It is a draft until its review is confirmed. */
export type Replacement = { removed: readonly string[]; added: readonly Chosen[] };
/** The same choice with `more` in it. What lies in another chosen folder needs no line of its own. */
export function withChosen(added: readonly Chosen[], more: readonly Chosen[]): Chosen[] {
  const at = (own: Chosen) => ({ source: own.root, path: own.path });
  const all = [...added.filter(own => !more.some(other => other.root === own.root && other.path === own.path)), ...more];
  return all.filter(own => !all.some(outer => outer.kind === 'subtree' && holds(at(outer), at(own))));
}
export const chosenText = ({ path, kind }: Chosen): string => `${visibleText(path)}${kind === 'subtree' ? '/' : ''}`;

export function Replace({ draft, field, rules, added, sources, of, inside, busy, disabled, onChange, onReview, onCancel }: {
  /** The name under which the typed path is kept. */
  draft: string;
  field: string; rules: readonly AutoRule[]; added: readonly Chosen[]; sources: readonly Source[]; of: SourceName;
  /** The person asked to exclude a part of a folder that AIRK leaves out as a whole. */
  inside: boolean;
  busy: boolean; /** Nothing can be reviewed now. */ disabled: boolean; onChange(added: Chosen[]): void; onReview(): void; onCancel(): void;
}): JSX.Element {
  const heading = useRef<HTMLHeadingElement>(null), first = rules[0]!, home = sources.find(source => source.id === first.source);
  useLayoutEffect(() => heading.current?.focus(), []);
  return <section class="card" aria-label="Choose what to leave out instead">
    <h3 ref={heading} tabIndex={-1}>Choose what to leave out instead</h3>
    {inside && <Notice>AIRK already leaves out all of <span class="mono">{visibleText(first.path)}/</span> because of the size. Here you can leave out only a part of it.</Notice>}
    <p>AIRK indexes these again:</p>
    <Kinds folders={rules} of={of} />
    <div class="part"><h4>Leave out instead</h4>
      {added.length ? <ul class="chips">{added.map(own => <li key={own.root + own.path}><span class="mono">{of(own.root) && `${of(own.root)}: `}{chosenText(own)}</span>
        <button type="button" class="button icon" disabled={busy} aria-label={`Do not leave out ${own.path}`} onClick={() => onChange(added.filter(other => other !== own))}><Icon name="close" /></button></li>)}</ul>
        : <p class="muted">Choose files, or a folder further down.</p>}
      <PathForm draft={draft} field={field} label="Folder or file to leave out" action="Add" files start={home && first.path.split('/').reduce(joinPath, home.path)}
        roots={[...sources].sort((a, b) => Number(b === home) - Number(a === home)).map(source => ({ key: source.id, path: source.path }))} onAdd={own => onChange(withChosen(added, [own]))} /></div>
    <div class="actions"><Button look="primary" busy={busy} disabled={disabled || added.length === 0} onClick={onReview}>Review</Button><Button look="link" disabled={busy} onClick={onCancel}>Cancel</Button></div>
  </section>;
}
