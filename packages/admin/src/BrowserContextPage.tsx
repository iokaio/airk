// SPDX-License-Identifier: Apache-2.0
// The evidence chosen for the next message, and the comparison of what each passage supports.
import type { JSX } from 'preact';
import { useState } from 'preact/hooks';
import { evidenceText, type ContextItem } from '../../ui/src/workbench/composeDraft';
import { CLAIM_ROLES, indexedSourceLabel, type ClaimRole, type ClaimSelection } from '../../ui/src/workbench/roleReview';
import { workbench } from './graphicalWorkbench';

export function BrowserContextPage({ items, sourceName, update, search, compare }: {
  items: readonly ContextItem[];
  sourceName(item: ContextItem): string;
  update(item: ContextItem): void;
  search(): void;
  compare(): void;
}): JSX.Element {
  const [claims, assignClaims] = useState<ClaimSelection>({});
  const [role, setRole] = useState<ClaimRole>('policy');
  const [statements, setStatements] = useState<Partial<Record<ClaimRole, string>>>({});
  const [inspect, setInspect] = useState(false);
  const held = items.filter(item => !item.evidence.removed);
  const claim = held.find(item => item.key === claims[role]);
  const pin = (item: ContextItem) => <button type="button" data-help-action="pin-to-brief" onClick={() =>
    update({ ...item, evidence: { ...item.evidence, pinned: !item.evidence.pinned } })}>
    {item.evidence.pinned ? 'Unpin from brief' : 'Pin to brief'}</button>;
  return <>
    {workbench.Card('Selected evidence', held.length ? <ul class="wb-citations">{held.map(item => <li class="wb-citation" key={item.key}>
      <h3>{item.title}</h3>
      <p class="wb-locator">{sourceName(item) + ' · ' + indexedSourceLabel(item)}{item.evidence.pinned ? ' · Pinned to brief' : ''}</p>
      <pre>{evidenceText(item.evidence)}</pre>
      <div class="row-actions">{pin(item)}<button type="button" data-help-action="remove-from-context" onClick={() =>
        update({ ...item, evidence: { ...item.evidence, removed: true } })}>Remove from context</button></div>
    </li>)}</ul> : <div class="empty"><p>No evidence is selected.</p>
      <button type="button" onClick={search}>Search the project</button></div>)}
    {held.length ? <details class="wk-card"><summary>Compare sources</summary>
      {workbench.Claims({ items: [...items], roles: claims, statements, search,
        inspect: chosen => { setRole(chosen); setInspect(true); },
        origin: item => sourceName(item) + ' · ' + indexedSourceLabel(item) })}
      <div class="row-actions">
        <button type="button" onClick={() => setInspect(!inspect)}>{claim ? 'Inspect source →' : 'Choose cited source'}</button>
        {claim && pin(claim)}
        <button type="button" class="wk-review-launch" onClick={compare}>Compare remedies →</button>
      </div>
      {inspect && <section class="wk-inspector" aria-label="Cited source for a claim">
        <label>Claim role<select value={role} onChange={event => setRole(event.currentTarget.value as ClaimRole)}>
          {CLAIM_ROLES.map(entry => <option key={entry.id} value={entry.id}>{entry.label}</option>)}</select></label>
        <label>Cited source<select aria-label="Claim cited source" value={claim?.key ?? ''} onChange={event => {
          const key = event.currentTarget.value;
          assignClaims(previous => ({ ...previous, [role]: key }));
          setStatements(previous => ({ ...previous, [role]: undefined }));
        }}><option value="">Choose from context</option>
          {held.map(item => <option key={item.key} value={item.key} title={indexedSourceLabel(item)}>{item.title}</option>)}</select></label>
        {claim && <><label>Claim statement<input value={statements[role] ?? ''} maxLength={256} onInput={event => {
          const text = event.currentTarget.value;
          setStatements(previous => ({ ...previous, [role]: text }));
        }} /></label><code>{indexedSourceLabel(claim)}</code><pre>{evidenceText(claim.evidence)}</pre></>}
        <button type="button" onClick={() => setInspect(false)}>Close inspection</button>
      </section>}
    </details> : null}
  </>;
}
