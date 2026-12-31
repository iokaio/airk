// SPDX-License-Identifier: Apache-2.0
// Agent setup: the connection of an MCP client, and the AIRK skills for the
// same client. Each part is a section of its own and needs nothing of the other.
import type { JSX } from 'preact';
import { useId, useState } from 'preact/hooks';
import { topicPath } from '../address';
import { Icon } from '../icons';
import { Link, type Go } from '../navigation';
import { pageHost } from '../pageHost';
import type { View } from './AdminPage';

import { AgentConnection } from './AgentConnection';
import { AllClients } from './AllClients';
import { focusSoon } from './parts';
import { ChooseSkills, ReviewSkills, SkillsByHand, SkillsCard } from './SkillPages';
import { CLIENT_IDS, CLIENTS, type Folder } from './skills';

/** `other` is a client whose folders AIRK does not know, and `all` every client that it knows. */
export type Chosen = Folder | 'other' | 'all';
/** The choice stays while other pages are open. */
let remembered: Chosen = { client: 'codex', shared: false };

/** The client that both parts are about. `known` offers only one client whose folder AIRK knows. */
export function ClientChoice({ chosen, choose, known }: { chosen: Chosen; choose(next: Chosen): void; known?: boolean }): JSX.Element {
  const client = useId(), folder = useId();
  const pick = (value: string) => { const next = CLIENT_IDS.find(id => id === value); choose(next ? { client: next, shared: false } : value === 'all' ? 'all' : 'other'); };
  return <div class="field-row">
    <div class="field"><label for={client}>Client</label>
      <select id={client} value={typeof chosen === 'string' ? chosen : chosen.client} onChange={event => pick(event.currentTarget.value)}>
        {!known && <option value="all">All clients</option>}
        {CLIENT_IDS.map(id => <option key={id} value={id}>{CLIENTS[id].label}</option>)}{!known && <option value="other">Another client</option>}</select></div>
    {typeof chosen !== 'string' && CLIENTS[chosen.client].shares && <div class="field"><label for={folder}>Skills folder</label>
      <select id={folder} value={chosen.shared ? 'shared' : 'own'} onChange={event => choose({ client: chosen.client, shared: event.currentTarget.value === 'shared' })}>
        <option value="own">Only for {CLIENTS[chosen.client].label}</option><option value="shared">Shared by several clients</option></select></div>}
  </div>;
}

export function AgentSetup({ view, show, go, epoch, folders }: {
  view: View; show(view: View): void; go: Go; epoch: number;
  /** The approved folders, or null while they are not read. */
  folders: readonly { id: string; path: string }[] | null;
}): JSX.Element {
  const [chosen, setChosen] = useState<Chosen>(remembered);
  const choose = (next: Chosen) => { remembered = next; setChosen(next); };
  const { agentSetup } = pageHost();
  const [details, setDetails] = useState(false);
  if (view.name === 'skill-review') return <ReviewSkills key={view.turn} view={view} show={show} />;
  const parts = typeof chosen === 'string' ? null : chosen, key = parts ? `${parts.client} ${parts.shared}` : 'other';
  if (view.name === 'skills' && parts) return <ChooseSkills folder={parts} choice={<ClientChoice chosen={chosen} choose={choose} known />} show={show} go={go} epoch={epoch} />;
  return <>
    <header class="page-head"><div><h2 tabIndex={-1}>Agent setup</h2><p class="muted">Connect a coding agent to the folders that you made available, and give it the AIRK skills.</p></div><ClientChoice chosen={chosen} choose={choose} /></header>
    {chosen === 'all' ? <AllClients calls={agentSetup} folders={folders} open={client => { choose({ client, shared: false }); focusSoon(); }} go={go} epoch={epoch} />
    : parts ? <AgentConnection key={parts.client} client={parts.client} calls={agentSetup} go={go} epoch={epoch}
      details={details} showDetails={setDetails} /> : <section class="card">
      <h3>Connect an MCP client</h3>
      <p>Any local program that reaches AIRK can read the folders you make available to agents.</p>
      <p>Add AIRK as an MCP server in the client’s own settings. Its setup guide explains where to enter the address.</p>
      <p><Link to={topicPath('agents')} go={go} look="button link"><Icon name="book" /><span>Agent setup guide</span></Link></p>
    </section>}
    {chosen !== 'all' && (!details || !parts) && <>
      {parts ? <SkillsCard key={key} folder={parts} show={show} go={go} epoch={epoch} /> : <SkillsByHand go={go} />}
      <p class="muted">Review the destination before you install. Connecting a client never adds skills, and AIRK leaves personal skills in place when you disconnect or upgrade.</p>
    </>}
  </>;
}
