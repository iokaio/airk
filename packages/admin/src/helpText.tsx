// SPDX-License-Identifier: Apache-2.0
import type { ComponentChildren, JSX } from 'preact';

// C0 except tab/newline, DEL, C1, ALM, LRM/RLM, LRE..RLO, LRI..PDI, BOM.
const INVISIBLE = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069\ufeff]/g;

const named = (character: string): string => `<U+${character.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}>`;
/** The same for a place that takes only text. */
export const visibleText = (text: string): string => text.replace(INVISIBLE, named);
export function visible(text: string): ComponentChildren[] {
  const parts: ComponentChildren[] = [];
  let last = 0;
  for (const match of text.matchAll(INVISIBLE)) {
    const index = match.index ?? 0;
    if (index > last) parts.push(text.slice(last, index));
    parts.push(<span class="ctl" title="invisible or direction-changing character">{named(match[0])}</span>);
    last = index + match[0].length;
  }
  if (last < text.length) parts.push(text.slice(last));
  return parts;
}

export function Text(props: { value: string }): JSX.Element {
  return <>{visible(props.value)}</>;
}
