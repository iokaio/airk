// SPDX-License-Identifier: Apache-2.0
// The place of agent setup and Skills. Until they are here, this page says what
// works today: sharing in Folders, and the endpoint from the CLI.
import type { JSX } from 'preact';
import { pathOf, topicPath } from '../address';
import { Icon } from '../icons';
import { Link, type Go } from '../navigation';
import { Command } from './parts';

export function AgentSetup({ go }: { go: Go }): JSX.Element {
  return <>
    <header class="page-head"><div><h2>Agent setup</h2><p class="muted">Connect a coding agent to the folders that you made available.</p></div></header>
    <section class="card">
      <h3>Connect an MCP client</h3>
      <p>First choose <Link to={pathOf('folders')} go={go}>which folders AI agents may read</Link>. Then print the settings for your client in a terminal:</p>
      <Command>airk mcp config</Command>
      <p><Link to={topicPath('agents')} go={go} look="button link"><Icon name="book" /><span>Agent setup guide</span></Link></p>
    </section>
  </>;
}
