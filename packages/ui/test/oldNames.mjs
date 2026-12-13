// SPDX-License-Identifier: Apache-2.0
// The names "project" replaced. Users must not see them outside JSON, technical
// details and IDs (project-spaces-and-terminology-fix.md, decided 13 December 2026).
const OLD_NAMES = [
  ['index set', /\bindex\s+sets?\b/gi],
  ['project space', /\bproject\s+spaces?\b/gi],
  ['workspace switching', /\bworkspace\s+switching\b/gi],
  ['unnamed workspace', /\bunnamed\s+workspace\b/gi],
  ['switch workspace', /\bswitch\s+workspace\b/gi],
  ['select a workspace', /\bselect\s+a\s+workspace\b(?!\s+folder)/gi],
  ['search scope', /\bsearch\s+scopes?\b/gi],
  ['read scope', /\bread\s+scopes?\b/gi],
  // The screen name. VS Code's own "workspace" (singular) keeps its meaning.
  ['workspaces', /\bworkspaces\b(?!:)/gi],
];

/** Each old name in `text`, with the line it is on. */
export function oldNames(text) {
  return text.split('\n').flatMap(line => OLD_NAMES.flatMap(([name, pattern]) =>
    [...line.matchAll(pattern)].map(() => ({ name, line: line.trim() }))));
}

/** The distinct findings of `[place, text]` pairs, each with the places that show it. */
export function report(places) {
  const found = new Map();
  for (const [place, text] of places) for (const { name, line } of oldNames(text)) {
    const key = `"${name}" in "${line.length > 160 ? line.slice(0, 160) + '…' : line}"`;
    if (!found.has(key)) found.set(key, new Set());
    found.get(key).add(place);
  }
  return [...found].map(([key, shown]) => key + ' — ' + [...shown].join(', '));
}

/** Runs in the page: text and labels a user can meet, including closed sections
 * but not JSON, technical details, code or IDs. Serialized with toString(). */
export function renderedText() {
  const outside = node => node.closest('details.airk-technical-details, details.technical, pre, code, script, style, template');
  const found = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) {
    const node = walk.currentNode, value = node.nodeValue.replace(/\s+/g, ' ').trim();
    if (value && !outside(node.parentElement)) found.push(value);
  }
  for (const node of document.querySelectorAll('[aria-label], [title], [placeholder], [alt]')) {
    if (outside(node)) continue;
    for (const name of ['aria-label', 'title', 'placeholder', 'alt']) if (node.getAttribute(name)) found.push(node.getAttribute(name));
  }
  return [document.title, ...found].join('\n');
}
