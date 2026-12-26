// SPDX-License-Identifier: Apache-2.0
// The project overview: four summary cards, places to start, relationships and
// every section of the reply with its own totals.
import { icon, type IconName } from './icons';
import { isRoot, sameFile, writtenCitationText } from './locator';
import { coverageNotice } from './resultsView';
import { checkOf, sourceIcon } from './rows';
import { button, message, problemMessage, type Child, type Context } from './view';
import type { Claim, ClaimBasis, EvidenceCitation, ProfileFocus, ProfileReply, Property, ReadStatus, ResultTotal, Subject } from './wire';
import { BASES, checkText, CLAIM_GAPS, claimText, folderName, isCut, isLead, listOf, propertyText, relationText, SECTIONS, subjectText, targetText, totalText } from './words';

/** Each claim under the section that its rule names, in the order of the reply. */
export function claimsBySection(reply: ProfileReply): Map<ProfileFocus, Claim[]> {
  const found = new Map<ProfileFocus, Claim[]>(reply.sections.map(({ section }) => [section, []]));
  for (const claim of reply.claims) found.set(claim.section, [...found.get(claim.section) ?? [], claim]);
  return found;
}
const value = (claim: Claim): string => claim.basis === 'unknown' ? 'Unknown'
  : claim.statement.kind === 'property' ? claim.statement.value : targetText(claim.statement.target);
const distinct = (values: readonly string[]): string[] => [...new Set(values)];
const isProperty = (claim: Claim, ...properties: Property[]): boolean => claim.statement.kind === 'property' && properties.includes(claim.statement.property);
const sectionTotal = (reply: ProfileReply, section: ProfileFocus): ResultTotal | null => reply.sections.find(entry => entry.section === section)?.total ?? null;

/** True when the reply holds every fact of this section, so that "none" is a finding and not a gap. */
const settled = (reply: ProfileReply, section: ProfileFocus, cut: boolean): boolean => {
  const entry = reply.sections.find(item => item.section === section);
  return !cut && entry?.total.kind === 'exact' && entry.total.count === entry.shown;
};
/** What a section without a listed fact says. */
function absent(reply: ProfileReply, section: ProfileFocus, cut: boolean): string {
  const total = sectionTotal(reply, section);
  if (total === null) return 'Not read';
  if (settled(reply, section, cut)) return 'None found';
  return total.kind !== 'unknown' && total.count > 0 ? totalText(total, 'fact') : 'Not settled';
}

type Card = { focus: ProfileFocus; label: string; tone: string; icon: IconName; title: string; text: string };
export function summaryCards(reply: ProfileReply, cut: boolean): Card[] {
  const sections = claimsBySection(reply), of = (section: ProfileFocus) => sections.get(section) ?? [];
  const languages = distinct(of('stack').filter(claim => isProperty(claim, 'language')).map(value));
  const stack = distinct(of('stack').filter(claim => isProperty(claim, 'framework', 'sdk')).map(value));
  const total = (section: ProfileFocus, one: string, many: string): string => { const known = sectionTotal(reply, section); return known ? totalText(known, one, many) : 'Not read'; };
  const first = (section: ProfileFocus): string => { const [claim] = of(section); return claim ? value(claim) : absent(reply, section, cut); };
  const tests = sectionTotal(reply, 'tests'), testClaims = of('tests');
  const onlyTestFiles = tests !== null && tests.kind === 'exact' && tests.count === testClaims.length
    && testClaims.length > 0 && testClaims.every(claim => isProperty(claim, 'test_file'));
  const stated = of('requirements').find(claim => !isLead(claim)), leads = of('requirements').length;
  return [
    { focus: 'stack', label: 'Languages', tone: 'code', icon: 'code', title: languages.length ? listOf(languages.slice(0, 3)) : absent(reply, 'stack', cut), text: stack.length ? listOf(stack.slice(0, 2)) : total('stack', 'stack fact', 'stack facts') },
    { focus: 'interfaces', label: 'Interfaces', tone: 'document', icon: 'branch', title: first('interfaces'), text: total('interfaces', 'interface fact', 'interface facts') },
    { focus: 'requirements', label: 'Requirements', tone: 'code', icon: 'sheet', title: stated ? value(stated) : leads ? totalText({ kind: 'at_least', count: leads }, 'document to look in', 'documents to look in') : first('requirements'), text: total('requirements', 'requirement fact', 'requirement facts') },
    { focus: 'tests', label: 'Tests', tone: 'test', icon: 'test', title: tests && tests.kind !== 'unknown' && tests.count > 0 ? (onlyTestFiles ? totalText(tests, 'test file', 'test files') : totalText(tests, 'test fact')) : first('tests'), text: 'No tests ran' },
  ];
}
const basisPill = <N>({ h }: Context<N>, basis: ClaimBasis): N => h('span', { class: `ev-pill ev-basis-${basis}` }, BASES[basis] ?? 'Unknown');
const cites = <N>(context: Context<N>, citations: readonly EvidenceCitation[], most: number): Child<N>[] => citations.slice(0, most).flatMap(citation => {
  const verification = context.s.panes.overview.reply?.verification;
  const check = checkText(checkOf(verification, citation.at));
  const shown = writtenCitationText(citation, context.s.scopes.list);
  return [button(context, shown, () => context.c.openSource(citation, citations.filter(other => other !== citation)), { kind: 'link', icon: sourceIcon(citation), class: 'ev-cite', label: `Open ${shown}`, focus: `cite:${shown}` }),
    check && context.h('span', { class: 'ev-warn' }, check)];
});

function claimView<N>(context: Context<N>, claim: Claim, status: ReadStatus): N {
  const { h, c } = context, gaps = (claim.gaps ?? []).map(gap => CLAIM_GAPS[gap] ?? 'some evidence is missing');
  return h('li', { class: 'ev-claim' },
    h('div', { class: 'ev-claim-text' }, claim.subject.kind === 'component'
      ? button(context, subjectText(claim.subject), () => c.openComponent(claim.subject), { kind: 'link', label: `Overview of ${claim.subject.name}` }) : h('strong', null, subjectText(claim.subject)),
      h('span', { class: 'ev-muted' }, ` in ${folderName(status, claim.subject.at.index_id)}`), h('div', null, claimText(claim))),
    basisPill(context, claim.basis),
    h('div', { class: 'ev-claim-cites' }, ...cites(context, claim.citations ?? [], 6),
      claim.counterevidence?.length ? h('span', { class: 'ev-warn' }, 'Disputed by ') : null, ...cites(context, claim.counterevidence ?? [], 4)),
    gaps.length ? h('p', { class: 'ev-warn' }, `Open: ${gaps.join('; ')}.`) : null);
}

function startHere<N>(context: Context<N>, reply: ProfileReply, status: ReadStatus): N {
  const { h, c } = context;
  const kinds: ProfileFocus[] = ['components', 'guidance', 'requirements', 'tests'], none = kinds.every(section => settled(reply, section, isCut(status)));
  const starts = reply.claims.filter(claim => claim.citations?.length && isProperty(claim, 'entry_point', 'guidance_status', 'requirement_id', 'test_command', 'test_file')).slice(0, 6);
  return h('section', { class: 'ev-card ev-start', 'aria-labelledby': 'ev-start-title' }, h('h2', { id: 'ev-start-title' }, 'Start here'),
    h('p', { class: 'ev-muted' }, 'Open an indexed location to inspect the original evidence.'),
    starts.length ? h('ul', null, ...starts.map(claim => {
      const [citation] = claim.citations!, shown = writtenCitationText(citation!, context.s.scopes.list);
      return h('li', null, icon(h, sourceIcon(citation!), 20), h('div', null, h('strong', null, folderName(status, citation!.at.index_id)),
        h('div', { class: 'ev-muted' }, claim.statement.kind === 'property' ? `${propertyText(claim.statement.property)} · ${value(claim)}` : claimText(claim))),
      h('span', { class: 'ev-mono' }, shown), button(context, null, () => c.openSource(citation!), { kind: 'bare', icon: 'open', label: `Open ${shown}`, focus: `start:${shown}` }));
    })) : h('p', null, none ? 'No entry point, guidance or requirement was found in these locations.' : 'No entry point, guidance or requirement is listed so far. AIRK has not settled all of them.'));
}
function relationships<N>(context: Context<N>, reply: ProfileReply, status: ReadStatus): N {
  const { h, c } = context, relations = reply.claims.flatMap(claim => claim.statement.kind === 'relation' ? [{ claim, statement: claim.statement }] : []);
  const [first, ...rest] = relations;
  if (!first) return h('section', { class: 'ev-card', 'aria-label': 'Relationships' }, h('h2', null, 'How the parts connect'), h('p', { class: 'ev-muted' }, reply.sections.every(({ section }) => settled(reply, section, isCut(status))) ? 'No relationship was found in these locations. Something outside them may still depend on this code.'
    : 'No relationship is listed so far. AIRK has not settled every section, so there may be some.'));
  // The first one is the service's own order. A more certain relationship further down does not take its place.
  const { claim, statement } = first, citations = claim.citations ?? [], against = claim.counterevidence ?? [], place = c.mapTarget(claim), gaps = (claim.gaps ?? []).map(gap => CLAIM_GAPS[gap] ?? 'some evidence is missing');
  return h('section', { class: 'ev-card ev-relations', 'aria-labelledby': 'ev-relations-title' },
    h('div', { class: 'ev-card-head' }, h('h2', { id: 'ev-relations-title' }, 'How the parts connect'), basisPill(context, claim.basis)),
    h('div', { class: 'ev-ends' }, h('div', null, h('strong', null, subjectText(claim.subject)), h('span', { class: 'ev-muted' }, folderName(status, claim.subject.at.index_id))),
      h('span', { class: 'ev-relation' }, h('span', null, relationText(statement.relation)), icon(h, 'arrow', 22)),
      h('div', null, h('strong', null, targetText(statement.target)), h('span', { class: 'ev-muted' }, statement.target.state === 'resolved' ? folderName(status, statement.target.subject.at.index_id) : 'Not resolved'))),
    statement.condition ? h('p', null, `Only when ${statement.condition}.`) : null,
    gaps.length ? h('p', { class: 'ev-warn' }, `Open: ${gaps.join('; ')}.`) : null,
    h('div', { class: 'ev-actions' }, place ? button(context, `Map ${place.target}`, () => c.mapPlace(place.target, place.folder), { kind: 'primary', label: `Map change of ${place.target} in ${folderName(status, place.folder)}`, focus: 'map-place' }) : null,
      citations.length ? button(context, citations.some(other => !sameFile(other.at, citations[0]!.at)) ? 'Inspect both ends' : 'Inspect the source', () => c.openSource(citations[0]!, [...citations.slice(1), ...against]), { kind: 'link', icon: 'branch', focus: 'ends' }) : null),
    h('div', { class: 'ev-claim-cites' }, ...cites(context, citations, 4), against.length ? h('span', { class: 'ev-warn' }, 'Disputed by ') : null, ...cites(context, against, 4)),
    rest.length ? h('ul', { class: 'ev-list-plain' }, ...rest.slice(0, 3).map(item => h('li', null, `${subjectText(item.claim.subject)} ${claimText(item.claim)}`, ' ', basisPill(context, item.claim.basis)))) : null,
    rest.length > 3 ? button(context, 'All dependencies', () => c.focusSection('dependencies'), { kind: 'link' }) : null);
}

function sectionList<N>(context: Context<N>, reply: ProfileReply, status: ReadStatus): Child<N>[] {
  const { h, c } = context, sections = claimsBySection(reply);
  return reply.sections.filter(({ section }) => (sections.get(section) ?? []).length > 0).map(({ section, shown, total }) => h('details', { class: 'ev-card ev-section', key: section },
    h('summary', null, h('h3', null, SECTIONS[section] ?? 'Other'), h('span', { class: 'ev-muted' }, `${shown} shown · ${total.kind === 'unknown' ? 'total unknown' : `${total.kind === 'at_least' ? 'at least ' : ''}${total.count} in total`}`)),
    h('ul', { class: 'ev-claims' }, ...(sections.get(section) ?? []).map(claim => claimView(context, claim, status))),
    total.kind !== 'exact' || total.count > shown ? button(context, `Show more of ${(SECTIONS[section] ?? 'this section').toLowerCase()}`, () => c.focusSection(section), { kind: 'link', icon: 'plus' }) : null));
}
/** Sections without a fact. "None" needs an exact zero. Everything else stays unknown. */
export function emptySections(reply: ProfileReply, cut: boolean): string[] {
  const names = (test: (total: ResultTotal) => boolean) => reply.sections.filter(({ shown, total }) => shown === 0 && test(total)).map(({ section }) => (SECTIONS[section] ?? 'other').toLowerCase());
  const none = names(total => !cut && total.kind === 'exact' && total.count === 0), unknown = names(total => cut || total.kind !== 'exact' || total.count > 0);
  return [none.length ? `Nothing found for ${listOf(none)}.` : '', unknown.length ? `Not settled: ${listOf(unknown)}.` : ''].filter(Boolean);
}

export function overviewView<N>(context: Context<N>): N {
  const { h, c, s } = context, pane = s.panes.overview, { reply, status } = pane;
  const wrap = (...children: Child<N>[]) => h('section', { class: 'ev-overview', 'data-scroll': 'overview', 'aria-label': 'Overview', 'aria-busy': String(pane.phase === 'loading' || pane.phase === 'more'),
    onScroll: (event: Event) => c.setScroll((event.currentTarget as HTMLElement).scrollTop) }, ...children);
  if (pane.phase === 'loading' && reply === null) return wrap(message(context, 'clock', 'Reading the project…', 'Languages, components, interfaces, tests and guidance.', button(context, 'Cancel', c.cancel, { focus: 'cancel' })));
  if (reply === null || status === null) return wrap(pane.problem ? problemMessage(context, pane.problem) : message(context, 'info', 'Overview', 'Choose where to look first.', button(context, 'Choose locations', () => c.openWhere(), { kind: 'primary' })));
  const { focus, component, at } = s.overview;
  const head: Child<N>[] = [
    pane.problem ? h('div', { class: 'ev-notice', role: 'alert' }, icon(h, 'warning'), h('div', { class: 'ev-notice-text' }, `${pane.problem.title}. ${pane.problem.text}`), pane.problem.action === 'reload' ? button(context, 'Load current results', c.reload, { kind: 'link', icon: 'refresh' }) : null) : null,
    coverageNotice(context, status),
    component !== null || at !== null || focus !== null ? h('div', { class: 'ev-focus-head' }, button(context, 'Whole overview', c.wholeOverview, { kind: 'link', icon: 'back', focus: 'whole' }),
      h('h2', null, [reply.subject ? subjectText(reply.subject) : component, focus ? SECTIONS[focus] : null].filter(Boolean).join(' · '))) : null,
  ];
  const more = pane.continuation !== null ? button(context, pane.phase === 'more' ? 'Loading more…' : 'More facts', c.more, { kind: 'link', icon: 'plus', focus: 'more', disabled: pane.phase !== 'ready' }) : null;
  const next = reply.next?.input.focus ?? null, follow = next !== null && next !== focus ? button(context, `Read ${(SECTIONS[next] ?? 'the next section').toLowerCase()} next`, () => c.focusSection(next), { kind: 'link', icon: 'arrow', focus: 'next-read' }) : null;
  const open = (subject: Subject) => { const go = c.openAt(subject.at), name = `${folderName(status, subject.at.index_id)}${isRoot(subject.at) ? '' : `: ${subject.at.path}`}`; return go ? button(context, name, go, { icon: 'folder' }) : h('strong', null, name); };
  if (reply.candidates?.length) return wrap(...head, h('div', { class: 'ev-card' }, h('h2', null, 'More than one component has this name'), h('ul', { class: 'ev-list-plain' }, ...reply.candidates.map(({ subject, citation }) => h('li', null,
    open(subject), ...cites(context, [citation], 1))))));
  if (focus !== null) {
    const total = sectionTotal(reply, focus);
    return wrap(...head, h('p', { class: 'ev-muted' }, `${reply.claims.length} shown${total ? ` · ${totalText(total, 'fact').toLowerCase()}${total.kind === 'exact' ? ' in total' : ''}` : ''}`),
      reply.claims.length ? h('ul', { class: 'ev-claims ev-card' }, ...reply.claims.map(claim => claimView(context, claim, status))) : null,
      reply.claims.length ? null : h('p', { class: 'ev-muted' }, `${absent(reply, focus, isCut(status))}.`), more, follow);
  }
  return wrap(...head,
    h('div', { class: 'ev-cards' }, ...summaryCards(reply, isCut(status)).map(card => h('button', { type: 'button', class: 'ev-card ev-summary', 'data-focus': `card:${card.focus}`, onClick: () => c.focusSection(card.focus) },
      h('span', { class: `ev-row-head ev-tone-${card.tone}` }, icon(h, card.icon), h('span', { class: 'ev-role' }, card.label)), h('strong', { class: 'ev-summary-title' }, card.title), h('span', { class: 'ev-muted' }, card.text)))),
    h('div', { class: 'ev-pair' }, startHere(context, reply, status), relationships(context, reply, status)),
    h('div', { class: 'ev-sections' }, ...sectionList(context, reply, status)),
    ...emptySections(reply, isCut(status)).map(text => h('p', { class: 'ev-muted' }, text)), more, follow);
}
