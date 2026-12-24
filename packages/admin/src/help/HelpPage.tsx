// SPDX-License-Identifier: Apache-2.0
// The installed manual. It needs no sign-in, no index and no network, and a
// search reads the manual only.
import type { ComponentChildren, JSX } from 'preact';
import { useMemo, useState } from 'preact/hooks';
import manifest from '../../../ui/generated/help-manifest.json';
import { blocks, type Block } from '../../../ui/src/helpMarkdown';
import { paramsOf } from '../../../ui/src/helpSchema';
import { commandId, namedArticle, openManual, SECTIONS, terminalCommand, type Article, type Manual, type ManualSource, type SectionId } from '../../../ui/src/manual';
import { quote } from '../../../ui/src/evidence/command';
import { pathOf, topicPath } from '../address';
import { Icon, type IconName } from '../icons';
import { Command, Notice, Pill, plural } from '../manage/parts';
import { Link, type Go } from '../navigation';
import { visible } from '../helpText';
import { thisShell } from '../pageHost';
import { skillOf } from '../skillCatalog';
import { SkillGuide, SkillGuides } from './SkillGuide';

const INSTALLED = manifest.native as unknown as ManualSource;
const ICONS: Record<SectionId, IconName> = { 'getting-started': 'folder', indexing: 'refresh', searching: 'search', architecture: 'branch', requirements: 'sheet', scripting: 'code', mcp: 'service', agents: 'person', skills: 'box', troubleshooting: 'warning' };
const START: readonly { topic: string; icon: IconName; title: string; text: string }[] = [
  { topic: 'indexing', icon: 'folder', title: 'Index a folder', text: 'Review its location, exclusions and private storage.' },
  { topic: 'requirements', icon: 'search', title: 'Find a requirement', text: 'Go from a phrase to the exact heading, slide or cell.' },
  { topic: 'map-change', icon: 'branch', title: 'Map a change', text: 'Follow a symbol to consumers, tests and contracts.' },
];
const QUESTIONS: readonly [string, string][] = [['search-hide-files', 'How do I hide Markdown files?'], ['ts-stale', 'Why does a citation look stale?'], ['agents', 'How do I connect my coding agent?'], ['scripting', 'Can I use AIRK in a script?']];
const titleOf = (section: SectionId): string => SECTIONS.find(item => item.id === section)!.title;

export function HelpPage({ topic, go, source = INSTALLED }: { /** '' is Help home. */ topic: string; go: Go; source?: ManualSource }): JSX.Element {
  const manual = useMemo(() => openManual(source), [source]);
  const [text, setText] = useState(''), [asked, setAsked] = useState('');
  const article = topic === '' ? null : manual.find(topic), skill = article ? undefined : skillOf(topic), section = article?.section ?? (skill ? 'skills' : null), home = topic === '' && asked === '';
  const search = (words: string) => { setText(words); setAsked(words.trim()); if (topic !== '') go(pathOf('help')); };
  return <div class="page help">
    <div class="help-head"><h1 tabIndex={-1}>AIRK Help <Pill tone="quiet">{manual.version}</Pill></h1>
      <form role="search" onSubmit={event => { event.preventDefault(); search(text); }}>
        <div class="search-box"><Icon name="search" /><input type="text" aria-label="Search Help" aria-describedby="help-search-note" placeholder="Search guides, commands and examples" value={text} autocomplete="off" onInput={event => setText(event.currentTarget.value)} />
          {text !== '' && <button type="button" class="button icon" aria-label="Clear search" onClick={() => search('')}><Icon name="close" /></button>}</div>
        <button type="submit" class="button primary">Search Help</button>
        <p id="help-search-note" class="muted">Searches the installed manual only. Project files stay private.</p></form></div>
    <div class="help-body">
      <nav class="card help-nav" aria-label="Help sections">
        <Link to={pathOf('help')} go={() => { setText(''); setAsked(''); go(pathOf('help')); }} current={home}><Icon name="book" /><span>Help home</span></Link>
        {SECTIONS.map(item => <Link key={item.id} to={topicPath(item.id)} go={go} current={section === item.id}><Icon name={ICONS[item.id]} /><span>{item.title}</span></Link>)}
      </nav>
      <div class="help-main">{topic !== '' ? article ? <Reader manual={manual} article={article} go={go} asked={asked} /> : skill ? <SkillGuide skill={skill} go={go}><Text manual={manual} go={go} values={blocks(skill.guide).slice(1)} lead /></SkillGuide> : <Missing topic={topic} go={go} search={search} />
        : asked !== '' ? <Results manual={manual} asked={asked} go={go} clear={() => search('')} /> : <Home manual={manual} go={go} />}</div>
    </div>
    <footer class="page-foot"><strong>Available offline</strong><span class="grow" /><span class="muted">Terminal help · <code>airk help</code></span></footer>
  </div>;
}

function Home({ manual, go }: { manual: Manual; go: Go }): JSX.Element {
  return <>
    <h2>Start here</h2>
    <ul class="starts">{START.map(item => <li key={item.topic}><Link to={topicPath(item.topic)} go={go} look="card start"><span class="tile"><Icon name={item.icon} size={22} /></span><Icon name="next" /><h3>{item.title}</h3><p>{item.text}</p></Link></li>)}</ul>
    <div class="card-row">
      {manual.find('report-a-problem') && <Link to={topicPath('report-a-problem')} go={go}>Report a problem</Link>}
      {manual.find('join-the-community') && <Link to={topicPath('join-the-community')} go={go}>Join the community</Link>}
    </div>
    <h2>Common questions</h2>
    <ul class="card questions">{QUESTIONS.map(([id, question]) => { const found = manual.find(id); return found && <li key={id}><Link to={topicPath(id)} go={go}><strong class="grow">{question}</strong><span class="muted">{titleOf(found.section)}</span><Icon name="next" /></Link></li>; })}</ul>
  </>;
}

/** Words that start with a dash go after "--", or the CLI reads them as an option. */
export const helpCommand = (words: string, shell = thisShell()): string => `airk help ${words.startsWith('-') ? '-- ' : ''}${quote(words, shell)}`;

function Results({ manual, asked, go, clear }: { manual: Manual; asked: string; go: Go; clear(): void }): JSX.Element {
  const found = useMemo(() => manual.search(asked), [manual, asked]);
  return <>
    <h2 role="status">{found.length === 0 ? `No results for “${asked}”` : `${plural(found.length, 'result')} for “${asked}”`}</h2>
    {found.length === 0 && <p>Try fewer or other words, or choose a section.</p>}
    <ul class="results">{found.map(article => <li key={article.id}><Link to={topicPath(article.id)} go={go} look="card result"><span class="grow"><span class="muted">{titleOf(article.section)}</span><h3>{article.title}</h3><p>{plain(article.summary)}</p></span><Icon name="next" /></Link></li>)}</ul>
    <div class="card-row"><code>{helpCommand(asked)}</code><span class="grow" /><button type="button" class="button link" onClick={clear}><Icon name="close" /><span>Clear search</span></button></div>
  </>;
}
const plain = (text: string): string => text.replace(/`([^`]+)`/g, '$1').replace(/\*\*([^*]+)\*\*/g, '$1');

function Missing({ topic, go, search }: { topic: string; go: Go; search(words: string): void }): JSX.Element {
  const words = topic.replace(/^(command|tool)\./, '').replace(/[._-]+/g, ' ').trim();
  return <Notice action={<button type="button" class="button link" onClick={() => search(words)}><span>Search for “{words}”</span></button>}>This version of AIRK has no Help topic with this address. <Link to={pathOf('help')} go={go}>Help home</Link></Notice>;
}

function Reader({ manual, article, go, asked }: { manual: Manual; article: Article; go: Go; asked: string }): JSX.Element {
  const list = manual.of(article.section), main = article.id === article.section;
  // A guide and a command can have one name. The guide is shown, and it leads to the command.
  const twin = article.kind === 'guide' ? manual.find(commandId(article.id)) : null;
  return <>
    <nav class="crumbs" aria-label="Location">{asked !== '' ? <Link to={pathOf('help')} go={go}>Search results</Link> : <Link to={pathOf('help')} go={go}>Help</Link>}<span aria-hidden="true">/</span>
      {main ? <span>{titleOf(article.section)}</span> : <Link to={topicPath(article.section)} go={go}>{titleOf(article.section)}</Link>}</nav>
    <article class="card">
      <h2 tabIndex={-1}>{article.title}</h2>
      {article.kind === 'guide' ? <Text manual={manual} go={go} values={blocks(article.text)} lead />
        : article.kind === 'command' ? <><p class="muted">{article.summary}</p><pre class="terminal" tabIndex={0}>{visible(article.text)}</pre></>
        : <Tool summary={article.summary} schema={article.schema} />}
      <footer class="card-row"><span class="muted">In a terminal</span><div class="grow"><Command>{terminalCommand(article)}</Command></div>
        {twin && <Link to={topicPath(twin.id)} go={go}>The command {twin.title}</Link>}
        <Link to={pathOf('workbench')} go={go} look="button primary"><Icon name="panel" /><span>Open Workbench</span></Link></footer>
    </article>
    {article.id === 'skills' && <SkillGuides go={go} />}
    {main && list.length > 1 && <List articles={list.filter(item => item !== article)} go={go} />}
  </>;
}
function List({ articles, go }: { articles: readonly Article[]; go: Go }): JSX.Element {
  const groups: [string, Article['kind']][] = [['More guides', 'guide'], ['Commands', 'command'], ['Tools', 'tool']];
  return <>{groups.map(([title, kind]) => { const own = articles.filter(article => article.kind === kind); return own.length > 0 && <section key={kind}><h2>{title}</h2>
    <ul class="card questions">{own.map(article => <li key={article.id}><Link to={topicPath(article.id)} go={go}><strong class={kind === 'guide' ? undefined : 'mono'}>{article.title}</strong><span class="muted grow">{plain(article.summary)}</span><Icon name="next" /></Link></li>)}</ul></section>; })}</>;
}
function Tool({ summary, schema }: { summary: string; schema: unknown }): JSX.Element {
  const parameters = paramsOf(schema as Record<string, unknown> | null);
  return <><p>{plain(summary)}</p>{parameters.length > 0 && <div class="scroll"><table><thead><tr><th scope="col">Input</th><th scope="col">Value</th><th scope="col">What it does</th></tr></thead>
    <tbody>{parameters.map(item => <tr key={item.name}><td><code>{item.name}</code>{item.required && <> <Pill tone="quiet">Required</Pill></>}</td><td>{item.type}</td><td>{visible([item.description, ...item.limits].filter(Boolean).join(' · '))}</td></tr>)}</tbody></table></div>}</>;
}

const INLINE = /(`[^`]+`)|(\*\*[^*]+\*\*)|(\*(?=\S)[^*\n]+(?<=\S)\*)|(https:\/\/[^\s<>()]+[^\s<>().,;:!?'"])/g;
function inline(text: string, manual: Manual, go: Go): ComponentChildren[] {
  const parts: ComponentChildren[] = [];
  let last = 0;
  for (const match of text.matchAll(INLINE)) {
    parts.push(...visible(text.slice(last, match.index)));
    const token = match[0], inner = token.slice(1, -1), named = match[1] === undefined ? null : namedArticle(manual, inner);
    parts.push(named ? <Link to={topicPath(named.id)} go={go}><code>{inner}</code></Link> : match[1] !== undefined ? <code>{visible(inner)}</code>
      : match[2] !== undefined ? <strong>{inline(token.slice(2, -2), manual, go)}</strong> : match[3] !== undefined ? <em>{visible(inner)}</em> : <a href={token} target="_blank" rel="noopener noreferrer">{token}</a>);
    last = match.index + token.length;
  }
  parts.push(...visible(text.slice(last)));
  return parts;
}
function Text({ manual, go, values, lead }: { manual: Manual; go: Go; values: readonly Block[]; lead?: boolean }): JSX.Element {
  return <>{values.map((block, at) => {
    switch (block.kind) {
      case 'heading': return block.level <= 3 ? <h3 key={at}>{inline(block.text, manual, go)}</h3> : <h4 key={at}>{inline(block.text, manual, go)}</h4>;
      case 'para': return <p key={at} class={lead && at === 0 ? 'lead' : undefined}>{inline(block.text, manual, go)}</p>;
      case 'list': { const items = block.items.map((item, row) => <li key={row}><div>{inline(item.text, manual, go)}<Text manual={manual} go={go} values={item.children} /></div></li>);
        return block.ordered ? <ol key={at} class="steps" start={block.start}>{items}</ol> : <ul key={at} class="plain">{items}</ul>; }
      case 'table': return <div key={at} class="scroll"><table><thead><tr>{block.headers.map((cell, column) => <th key={column} scope="col">{inline(cell, manual, go)}</th>)}</tr></thead>
        <tbody>{block.rows.map((row, line) => <tr key={line}>{row.map((cell, column) => <td key={column}>{inline(cell, manual, go)}</td>)}</tr>)}</tbody></table></div>;
      case 'code': return <Command key={at}>{block.text}</Command>;
    }
  })}</>;
}
