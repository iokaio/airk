// SPDX-License-Identifier: Apache-2.0
// Evaluate only in a private I4 page, after its native operations have finished.
export function projectFixtureLabels(roots) {
  function display(value) {
    let text = value;
    for (const { directory, label } of roots) {
      const normal = directory.replace(/^\\\\\?\\/, '');
      for (const spelling of ['\\\\?\\' + normal, normal, normal.replaceAll('\\', '/')]) {
        const escaped = spelling.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
        text = text.replace(new RegExp(escaped + '(?=[\\\\/]|$|[\\s"<>])', 'gi'), label);
      }
    }
    return text;
  }
  const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walk.nextNode(); node; node = walk.nextNode()) {
    if (node.parentElement?.closest('script,style')) continue;
    const next = display(node.data);
    if (next !== node.data) node.data = next;
  }
  return document.body.innerText;
}
