// SPDX-License-Identifier: Apache-2.0
import type { ComponentChildren, JSX } from 'preact';
import { blocks, helpSections, type Block } from '../../ui/src/helpMarkdown';
import { visible } from './helpText';

const INLINE = /(`[^`]+`)|(\*\*[^*]+\*\*)|(https:\/\/[^\s<>()]+[^\s<>().,;:!?'"])/g;

function inline(text: string): ComponentChildren[] {
  const parts: ComponentChildren[] = [];
  let last = 0;
  for (const match of text.matchAll(INLINE)) {
    const index = match.index ?? 0;
    if (index > last) parts.push(...visible(text.slice(last, index)));
    const token = match[0];
    if (match[1] !== undefined) parts.push(<code>{visible(token.slice(1, -1))}</code>);
    else if (match[2] !== undefined) parts.push(<strong>{visible(token.slice(2, -2))}</strong>);
    else
      parts.push(
        <a href={token} target="_blank" rel="noopener noreferrer">
          {visible(token)}
        </a>,
      );
    last = index + token.length;
  }
  if (last < text.length) parts.push(...visible(text.slice(last)));
  return parts;
}


export function Markdown(props: { source: string }): JSX.Element {
  return <MarkdownBlocks values={blocks(props.source)} />;
}
function MarkdownBlocks(props: { values: readonly Block[] }): JSX.Element {
  const sections = helpSections(props.values);
  return (
    <div class="markdown">
      {props.values.map((block) => {
        switch (block.kind) {
          case 'heading': {
            // Page headings use h2; document headings start at h3.
            const level = Math.min(6, block.level + 2);
            const Tag = `h${level}` as 'h3' | 'h4' | 'h5' | 'h6';
            return <Tag data-help-section={sections.get(block)} tabIndex={-1}>{inline(block.text)}</Tag>;
          }
          case 'para':
            return <p>{inline(block.text)}</p>;
          case 'list': {
            const items = block.items.map((item) => <li>{inline(item.text)}<MarkdownBlocks values={item.children} /></li>);
            return block.ordered ? <ol start={block.start}>{items}</ol> : <ul>{items}</ul>;
          }
          case 'table':
            return <div class="help-table"><table><thead><tr>{block.headers.map(cell => <th>{inline(cell)}</th>)}</tr></thead>
              <tbody>{block.rows.map(row => <tr>{row.map(cell => <td>{inline(cell)}</td>)}</tr>)}</tbody></table></div>;
          case 'code':
            return <pre class="doc">{visible(block.text)}</pre>;
        }
      })}
    </div>
  );
}
