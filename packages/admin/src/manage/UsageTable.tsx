// SPDX-License-Identifier: Apache-2.0
import { Fragment, type JSX } from 'preact';
import type { ClientFamily } from '../../../contracts-gen/i3';
import { Icon } from '../icons';
import { formatCount, toolCounts, toolLabel, type DisplayRow, type Sort, type UsageResults } from './usageData';

export type Disclosure = 'details' | 'failures';
type TableProps = {
  result: UsageResults; folder: string | null; caption: string; sort: Sort;
  setSort(column: Sort['column']): void;
  expanded(agent: ClientFamily): boolean; toggleGroup(agent: ClientFamily): void;
  details: ReadonlySet<string>; failures: ReadonlySet<string>; toggle(id: string, kind: Disclosure): void;
  filter(folder: string, opener: string): void; canFilter: boolean;
};

const rowId = (row: DisplayRow) => 'usage-row-' + row.id;
const detailId = (row: DisplayRow, kind: Disclosure) => rowId(row) + '-' + kind;
const childTarget = (agent: DisplayRow) => rowId(agent) + '-children';

export function UsageTable(props: TableProps): JSX.Element {
  const { result: { tools, groups }, folder, caption, sort, setSort } = props;
  const header = (column: Sort['column'], label: string) => <th scope="col" class={column === 'name' ? 'usage-name' : 'usage-' + column}
    aria-sort={sort.column !== column ? undefined : sort.ascending ? 'ascending' : 'descending'}>
    <button id={'usage-sort-' + column} type="button" onClick={() => setSort(column)}>{label}{sort.column === column && <span aria-hidden="true"> {sort.ascending ? '↑' : '↓'}</span>}</button>
  </th>;
  return <table class={'usage-table' + (tools.length > 6 ? ' usage-extra-tools' : '')}>
    <caption class="hidden-text">{caption}</caption>
    <thead><tr>{header('name', folder === null ? 'Agent / folder' : 'Agent')}
      {tools.map(tool => <th key={tool} scope="col" class="usage-wide usage-tool-col">{toolLabel(tool)}</th>)}
      <th scope="col" class="usage-compact usage-tools">Tools</th>{header('calls', 'Calls')}{header('failed', 'Failed')}
    </tr></thead>
    {groups.map(({ main, children }) => <tbody key={main.id}>
      <UsageRow {...props} row={main} agent={main} children={children} />
      {children.length > 0 && <tr id={childTarget(main)} hidden><td /></tr>}
      {props.expanded(main.agent) && children.map(row => <UsageRow key={row.id} {...props} row={row} agent={main} />)}
    </tbody>)}
  </table>;
}

function UsageRow({ row, agent, children = [], result: { tools }, folder, expanded, toggleGroup, details, failures, toggle, filter, canFilter }: TableProps & {
  row: DisplayRow; agent: DisplayRow; children?: DisplayRow[];
}): JSX.Element {
  const key = rowId(row), child = row.folder !== null, name = child ? agent.label + ', ' + row.label : row.label;
  const compactOpen = details.has(row.id), wideOpen = failures.has(row.id), groupOpen = expanded(row.agent);
  const escape = (event: JSX.TargetedKeyboardEvent<HTMLTableRowElement>, kind: Disclosure) => {
    if (event.key !== 'Escape') return;
    event.stopPropagation(); toggle(row.id, kind); document.getElementById(detailId(row, kind) + '-button')?.focus();
  };
  const failureLabel = ' failures by tool for ' + name;
  return <>
    <tr id={key} class={(child ? 'usage-folder-row' : folder === null ? 'usage-agent-row' : 'usage-agent-flat') + (row.folder?.status === 'removed' ? ' usage-removed' : '')}>
      <th scope="row" class="usage-name" id={key + '-name'}>
        <div class="usage-row-name">
          {child ? <>
            <span class="hidden-text">{agent.label}, </span>
            {row.folder?.status === 'live' && canFilter ?
              <button class="usage-filter-link" id={key + '-filter'} type="button" aria-label={'Filter to ' + row.label} onClick={() => filter(row.folder!.id, key + '-filter')}><Icon name="folder" /><span>{row.label}</span></button>
              : <><Icon name="folder" /><span>{row.label}</span></>}
          </> : <>
            {children.length > 0 && <button id={key + '-group'} type="button" class="usage-disclose" aria-label={(groupOpen ? 'Hide' : 'Show') + ' folders for ' + name}
              aria-expanded={groupOpen} aria-controls={groupOpen ? children.map(rowId).join(' ') : childTarget(row)} onClick={() => toggleGroup(row.agent)}><Icon name={groupOpen ? 'chevron' : 'next'} /></button>}
            <span>{row.label}</span>
          </>}
        </div>
      </th>
      {tools.map(tool => { const count = toolCounts(row, tool).calls; return <td key={tool} class={'usage-wide' + (count === 0n ? ' muted' : '')}>{formatCount(count)}</td>; })}
      <td class="usage-compact usage-tools"><button id={detailId(row, 'details') + '-button'} type="button" class="usage-disclose"
        aria-label={(compactOpen ? 'Hide' : 'Show') + ' tools for ' + name} aria-controls={compactOpen ? tools.map((_, at) => detailId(row, 'details') + '-' + at).join(' ') : detailId(row, 'details')} aria-expanded={compactOpen}
        onKeyDown={event => { if (event.key === 'Escape' && compactOpen) toggle(row.id, 'details'); }} onClick={() => toggle(row.id, 'details')}><Icon name={compactOpen ? 'chevron' : 'next'} /></button></td>
      <td class="usage-calls">{formatCount(row.calls)}</td>
      <td class={'usage-failed' + (row.failed === 0n ? ' muted' : '')}>{row.failed === 0n ? '0' : <>
        <button id={detailId(row, 'failures') + '-button'} type="button" class="usage-wide usage-failure-link"
          aria-label={(wideOpen ? 'Hide ' : 'Show ') + formatCount(row.failed) + failureLabel}
          aria-controls={detailId(row, 'failures')} aria-expanded={wideOpen}
          onKeyDown={event => { if (event.key === 'Escape' && wideOpen) toggle(row.id, 'failures'); }} onClick={() => toggle(row.id, 'failures')}>{formatCount(row.failed)}</button>
        <span class="usage-compact usage-positive-failures">{formatCount(row.failed)}</span>
      </>}</td>
    </tr>
    <tr id={detailId(row, 'failures')} class="usage-wide usage-details" hidden={!wideOpen} onKeyDown={event => escape(event, 'failures')} tabIndex={wideOpen ? 0 : undefined}>
      <th scope="row" class="usage-name"><span class="hidden-text">{name}, </span>Failed by tool</th>
      {tools.map(tool => <td key={tool}>{formatCount(toolCounts(row, tool).failed)}</td>)}
      <td class="usage-calls" /><td />
    </tr>
    <Fragment>
      {compactOpen ? tools.map((tool, at) => {
        const { calls, failed } = toolCounts(row, tool), label = toolLabel(tool);
        return <tr key={tool} id={detailId(row, 'details') + '-' + at} class="usage-compact usage-details" tabIndex={0} onKeyDown={event => escape(event, 'details')}>
          <th scope="row" colSpan={2} class="usage-name"><span class="hidden-text">{name}, </span>{label}</th>
          <td class={'usage-calls' + (calls === 0n ? ' muted' : '')}>{formatCount(calls)}</td><td class={failed === 0n ? 'muted' : 'usage-positive-failures'}>{formatCount(failed)}</td>
        </tr>;
      }) : <tr id={detailId(row, 'details')} hidden><td /></tr>}
    </Fragment>
  </>;
}
