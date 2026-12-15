// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useLayoutEffect, useRef, useState } from 'preact/hooks';
import type manifestData from '../../ui/generated/help-manifest.json';
import { presentError } from '../../ui/src/errorCatalog';
import { presentationComponents } from '../../ui/src/presentation';
import { counted } from '../../ui/src/searchCounts';
import { blocks, helpSections } from '../../ui/src/helpMarkdown';
import { helpHits, helpObject, nativeHelpContent } from '../../ui/src/nativeHelp';
import { helpExcerpt, installedHelpScorer } from '../../ui/src/helpSearch';
import {
  formatHelpLocation, GUIDE_ACTIONS, GUIDE_RELATIONS, HELP_PROBLEMS, HELP_STARTING_TASKS,
  HELP_TOPICS, WORKBENCH_ROLE_GUIDES, isHelpGuide, parseHelpLocation, type HelpAction, type HelpLocation,
} from '../../ui/src/helpRoute';
import { Markdown } from './helpMarkdownView';
import { Text } from './helpText';

export type HelpRequest = { question: string } | { topic: string; start_line?: number };
export type HelpObservation = { output?: unknown; unavailable?: boolean; diagnostic?: unknown };
export type HelpReader = (request: HelpRequest) => Promise<HelpObservation>;
export type HelpDestination = { href: string } | { open(): void } | { instruction: string; label: string };
export type HelpNavigationProps = {
  params?: URLSearchParams;
  seq?: number;
  onNavigate?(params: URLSearchParams, replace: boolean): void;
  destinations?: Partial<Record<HelpAction, HelpDestination>>;
  workbenchRoles?: boolean;
  reportPanel?: JSX.Element;
};
type Props = HelpNavigationProps & { read?: HelpReader; manifest?: typeof manifestData | null };
type Hit = ReturnType<typeof helpHits>[number];
type Search = { version: string; hits: Hit[]; truncated: boolean };
type Guide = { id: string; title: string; text: string; version: string; total: number; next?: number };
type Pending = 'search' | 'article' | 'next';
type Problem = { kind: Pending | 'edition' | 'question'; retry?: string };

const ui = presentationComponents<JSX.Element>((tag, attributes, ...children) => h(tag, attributes, ...children));
const AREAS = new Map<string, string>([...HELP_TOPICS,
  ['index-rebuild', 'Common problems'], ['service-check', 'Common problems'], ['scope-which-index', 'Common problems']]);
const PROBLEMS = {
  search: 'We couldn’t search the release guides.',
  article: 'We couldn’t open this guide.',
  edition: 'This guide has changed. Search again or reopen it from the current release.',
  next: 'We couldn’t read the next section. The text you opened is still available.',
  question: 'Use a shorter question or try a few keywords.',
};

function guidePage(body: Record<string, unknown>, request: Extract<HelpRequest, { topic: string }>): Guide | undefined {
  const { title, content, version, topic, start_line, end_line, total_lines, next_line, truncated } = body;
  if (typeof title !== 'string' || typeof content !== 'string' || typeof version !== 'string'
    || topic !== request.topic || start_line !== (request.start_line ?? 1)
    || typeof end_line !== 'number' || typeof total_lines !== 'number'
    || !Number.isSafeInteger(end_line) || !Number.isSafeInteger(total_lines)
    || end_line < start_line || end_line > total_lines
    || (truncated === true ? next_line !== end_line + 1 || end_line >= total_lines : end_line !== total_lines)) return;
  return { id: topic, title, text: content, version, total: total_lines, next: truncated === true ? end_line + 1 : undefined };
}

function HelpLink({ label, destination }: { label: string; destination?: HelpDestination }): JSX.Element | null {
  const [expanded, setExpanded] = useState(false);
  if (!destination) return null;
  if ('href' in destination) return <a href={destination.href}>{label}</a>;
  if ('open' in destination) return <button type="button" onClick={destination.open}>{label}</button>;
  return <><button type="button" aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>{destination.label}</button>
    {expanded ? <p>{destination.instruction}</p> : null}</>;
}

export function ServiceHelp({ read, manifest, params, seq, onNavigate, destinations, reportPanel, workbenchRoles }: Props): JSX.Element {
  const initial = parseHelpLocation(params);
  const [query, setQuery] = useState(initial.query);
  const [installed, setInstalled] = useState(initial.installed || !read);
  const [search, setSearch] = useState<Search>();
  const [guide, setGuide] = useState<Guide>();
  const [pending, setPending] = useState<Pending>();
  const [problem, setProblem] = useState<Problem>();
  const [browsing, setBrowsing] = useState(false);
  const latest = useRef(0);
  const currentLocation = useRef<string>();
  const selectedResult = useRef<string>();
  const titleFocus = useRef(false);
  const searchInput = useRef<HTMLInputElement>(null);
  const article = useRef<HTMLElement>(null);
  const results = useRef<HTMLDivElement>(null);

  const topics = manifest?.native.topics ?? [];
  const library = topics.filter(topic => isHelpGuide(topic.id));
  const searchRules = manifest?.native.presentation?.search;
  const score = searchRules ? installedHelpScorer(searchRules, query) : () => 0;
  const localHits = installed && manifest && query.trim() ? library
    .map(topic => ({ topic, score: score(topic) }))
    .filter(row => row.score > 0).sort((a, b) => b.score - a.score || a.topic.title.localeCompare(b.topic.title))
    .map(({ topic }) => ({ id: topic.id, title: topic.title, text: topic.text })) : undefined;
  const hits = installed ? localHits : search?.hits;
  const showResults = hits !== undefined && !browsing;

  function navigate(location: HelpLocation, replace = false): void {
    const next = formatHelpLocation(location);
    currentLocation.current = next.toString();
    onNavigate?.(next, replace);
  }

  function reset(): void {
    latest.current++;
    setPending(undefined);
    setProblem(undefined);
    setGuide(undefined);
  }

  async function observe(request: HelpRequest, operation: Pending, apply: (body: Record<string, unknown>) => void): Promise<void> {
    const ticket = ++latest.current;
    setProblem(undefined);
    setPending(operation);
    let reply: HelpObservation | undefined;
    try { reply = await read?.(request); } catch { /* The host could not complete the request. */ }
    if (latest.current !== ticket) return;
    setPending(undefined);
    const output = reply?.output;
    const body = nativeHelpContent(output);
    if (reply?.unavailable || !body || body.error || helpObject(output)?.isError === true) {
      const diagnostic = helpObject(reply?.diagnostic) ?? helpObject(body?.error);
      const retryDelay = presentError({
        code: typeof diagnostic?.code === 'string' ? diagnostic.code : undefined,
        retryable: diagnostic?.retryable === true,
        retry_after_ms: typeof diagnostic?.retry_after_ms === 'number' ? diagnostic.retry_after_ms : undefined,
      }, { dispatch: 'read' }).retryAfterSeconds;
      setProblem({ kind: operation, retry: retryDelay ? `Try again in ${retryDelay} seconds.` : undefined });
      return;
    }
    apply(body);
  }

  function runSearch(value: string, updateLocation = true): void {
    const question = value.trim();
    if (!question) return;
    reset();
    setSearch(undefined);
    selectedResult.current = undefined;
    setInstalled(false);
    setBrowsing(false);
    if (new TextEncoder().encode(question).length > 500) { setProblem({ kind: 'question' }); return; }
    if (updateLocation) navigate({ query: question, guide: null });
    void observe({ question }, 'search', body => {
      if (typeof body.version !== 'string' || !Array.isArray(body.documents) || !Array.isArray(body.more)) {
        setProblem({ kind: 'search' }); return;
      }
      setSearch({ version: body.version, truncated: body.truncated === true,
        hits: [...helpHits(body, 'documents'), ...helpHits(body, 'more')].filter(hit => isHelpGuide(hit.id)) });
    });
  }

  function open(id: string, options: { local?: boolean; hit?: Hit; version?: string; fromResults?: boolean; bookmark?: boolean } = {}): void {
    if (!isHelpGuide(id)) return;
    const local = options.local ?? installed;
    const received = (opened: Guide): void => {
      titleFocus.current = true;
      setGuide(opened);
      if (!options.bookmark) navigate({ guide: id, query, installed: local });
    };
    if (options.fromResults) selectedResult.current = id;
    if (local) {
      reset();
      const topic = library.find(entry => entry.id === id);
      if (topic && manifest) received({ id, title: topic.title, text: topic.text,
        version: manifest.productVersion, total: topic.text.split('\n').length });
      else setProblem({ kind: 'article' });
      return;
    }
    const request = { topic: id };
    void observe(request, 'article', body => {
      const page = guidePage(body, request);
      if (!page) { setProblem({ kind: 'article' }); return; }
      const cited = options.hit?.text;
      if (options.version !== undefined && page.version !== options.version
        || cited !== undefined && (page.next ? !cited.startsWith(page.text + '\n') : page.text !== cited.replace(/\r?\n$/, ''))) {
        setProblem({ kind: 'edition' });
        return;
      }
      received(page);
    });
  }

  function readNext(opened: Guide): void {
    const request = { topic: opened.id, start_line: opened.next };
    void observe(request, 'next', body => {
      const page = guidePage(body, request);
      if (!page || page.version !== opened.version || page.total !== opened.total || page.title !== opened.title) {
        setProblem({ kind: 'edition' }); return;
      }
      setGuide({ ...page, text: opened.text + '\n' + page.text });
    });
  }

  function home(browse = false): void {
    reset();
    setBrowsing(browse);
    setSearch(undefined);
    selectedResult.current = undefined;
    if (!browse) setQuery('');
    navigate({ query: browse ? query : '', guide: null, installed });
  }

  function switchLibrary(local: boolean): void {
    reset();
    setSearch(undefined);
    setInstalled(local);
    setBrowsing(local && !query.trim());
    if (!local && query.trim()) runSearch(query);
    else navigate({ query, guide: null, installed: local });
  }

  useLayoutEffect(() => () => { latest.current++; }, []);
  useLayoutEffect(() => {
    const location = parseHelpLocation(params);
    const encoded = formatHelpLocation(location).toString();
    if (currentLocation.current === encoded) return;
    const local = location.installed || !read;
    if (local && location.guide && manifest === undefined) return;
    currentLocation.current = encoded;
    reset();
    setInstalled(local);
    setBrowsing(false);
    setSearch(undefined);
    setQuery(location.query);
    if (location.guide) open(location.guide, { local, bookmark: true });
    else if (!local && location.query.trim()) runSearch(location.query, false);
  }, [seq, manifest, read]);

  useLayoutEffect(() => {
    if (guide && titleFocus.current) { titleFocus.current = false; article.current?.focus(); }
    if (guide || !showResults || !selectedResult.current) return;
    const match = Array.from(results.current?.querySelectorAll<HTMLButtonElement>('button[data-guide]') ?? [])
      .find(button => button.dataset.guide === selectedResult.current);
    if (match) { match.focus(); selectedResult.current = undefined; }
  }, [guide, showResults]);

  function back(): void {
    if (!showResults) { home(); return; }
    reset();
    navigate({ query, guide: null, installed });
  }

  function guideLinks(rows: readonly (readonly [string, string])[]): JSX.Element {
    return <ul class="help-links">{rows.map(([id, label]) => <li key={id}>
      <button type="button" onClick={() => open(id)}><Text value={label} /></button>
    </li>)}</ul>;
  }

  const related = guide ? (GUIDE_RELATIONS[guide.id] ?? []).flatMap(id => {
    const topic = library.find(row => row.id === id);
    return topic ? [[id, topic.title] as const] : [];
  }) : [];
  const sections = guide ? [...helpSections(blocks(guide.text))].filter(([heading]) => heading.level > 1) : [];
  const action = guide && GUIDE_ACTIONS[guide.id];
  const version = guide?.version ?? (installed ? manifest?.productVersion : search?.version ?? manifest?.productVersion);
  const opening = installed && manifest === undefined;
  const searchPage = showResults || pending === 'search' || problem?.kind === 'search' || problem?.kind === 'question';
  const page = guide?.title ?? (showResults ? hits.length || search?.truncated ? 'Search results' : 'No matching guides'
    : searchPage ? 'Search guides' : 'Help home');

  return <section class="help-screen" aria-label="Help">
    <nav class="help-rail" aria-label="Help navigation">
      <h2>Help</h2>
      <button type="button" aria-current={!guide && !searchPage ? 'page' : undefined} onClick={() => home()}>Help home</button>
      <button type="button" aria-current={guide ? 'page' : undefined} onClick={() => open(HELP_STARTING_TASKS[0][0])}>Getting started</button>
      <button type="button" aria-current={!guide && searchPage ? 'page' : undefined} onClick={() => {
        if (guide) back();
        searchInput.current?.focus();
      }}>Search guides</button>
      <h2>Topics</h2>
      {HELP_TOPICS.slice(0, 3).map(([id, label]) => <button type="button" key={id} onClick={() => open(id)}>{label}</button>)}
      {destinations?.workbench || destinations?.management ? <><h2>Open</h2>
        <HelpLink label="Workbench" destination={destinations.workbench} />
        <HelpLink label="Management" destination={destinations.management} /></> : null}
    </nav>
    <div class="help-body">
      <div class="help-breadcrumb"><button type="button" onClick={() => home()}>Help</button><span aria-hidden="true">/</span><strong><Text value={page} /></strong></div>
      {!guide ? <h1 class="help-page-title">{opening ? 'Help' : installed ? 'Search installed guides' : 'Search Help'}</h1> : null}
      {installed && !opening ? <p class="help-library">Installed guides{manifest ? ` from AIRK ${manifest.productVersion}` : ''}.
        {read ? <> <button type="button" onClick={() => switchLibrary(false)}>Search release guides</button></> : null}</p> : null}
      {!installed || manifest ? <form class="help-search" onSubmit={event => {
        event.preventDefault();
        if (!installed) runSearch(String(new FormData(event.currentTarget).get('question') ?? ''));
      }}>
        <input ref={searchInput} name="question" type="search" maxLength={500} value={query}
          aria-label={installed ? 'Search installed guides' : 'Ask a question or search Help'}
          placeholder={installed ? undefined : guide ? 'Search Help' : 'Ask a question or search Help'}
          onInput={event => {
            const value = event.currentTarget.value; setQuery(value);
            if (installed) { reset(); setBrowsing(false); navigate({ query: value, guide: null, installed: true }, true); }
          }} />
        {!installed ? <button type="submit" class="help-primary" disabled={!query.trim()}>Search</button> : null}
      </form> : null}
      {pending ? <div class="help-notice">{ui.LoadingState({ message: pending === 'search' ? 'Searching guides…' : 'Reading the guide…' })}</div> : null}
      {problem ? <div role="alert" class="help-notice">
        <strong>{PROBLEMS[problem.kind]}</strong>{problem.retry ? <span>{problem.retry}</span> : null}
        {(problem.kind === 'search' || problem.kind === 'edition') && query.trim() && read ?
          <button type="button" onClick={() => runSearch(query)}>Search again</button> : null}
        {problem.kind === 'edition' && guide ? <button type="button" onClick={() => open(guide.id)}>Reopen guide</button> : null}
        {!installed && problem.kind !== 'question' && problem.kind !== 'next' ?
          <button type="button" onClick={() => switchLibrary(true)}>Browse installed guides</button> : null}
      </div> : null}
      {opening ? ui.LoadingState({ message: 'Opening Help…' }) : null}
      {installed && manifest === null ? <div role="alert" class="help-notice"><strong>The installed guides couldn’t be opened.</strong>
        <a href="https://airk.ioka.io/index.html" target="_blank" rel="noopener noreferrer">Installation instructions</a></div> : null}
      {guide ? <div class="help-article-layout">
        <article ref={article} tabIndex={-1} class="help-box help-article">
          <button type="button" class="help-back" onClick={back}>← {showResults ? 'Back to search results' : workbenchRoles && WORKBENCH_ROLE_GUIDES.some(([id]) => id === guide.id)
            ? 'Back to Workbench Help' : 'Help home'}</button>
          <h1 class="help-page-title"><Text value={guide.title} /></h1>
          <Markdown source={guide.text} />
          {guide.next ? <div class="help-notice">Read through line {guide.next - 1} of {guide.total}.
            <button type="button" disabled={!!pending} onClick={() => readNext(guide)}>Read next section</button></div> : null}
          {action ? <div class="help-actions" key={guide.id}>
            {workbenchRoles && WORKBENCH_ROLE_GUIDES.some(([id]) => id === guide.id) &&
              <HelpLink label="Open Search" destination={destinations?.search} />}
            <HelpLink label={action[1]} destination={destinations?.[action[0]]}/>
          </div> : null}
        </article>
        <div class="help-article-nav">
          {related.length ? <aside class="help-box"><h2>Related topics</h2>{guideLinks(related)}</aside> : null}
          {sections.length ? <details key={guide.id} class="help-box" open><summary>In this guide</summary>
            <nav aria-label="Guide sections"><ul class="help-links">{sections.map(([heading, anchor]) =>
              <li key={anchor}><button type="button" onClick={() =>
                article.current?.querySelector<HTMLElement>(`[data-help-section="${anchor}"]`)?.focus()}><Text value={heading.text} /></button></li>)}</ul></nav>
          </details> : null}
        </div>
      </div> : showResults ? <div ref={results}>
        {hits.length ? <><section class="help-box help-results" aria-label="Search results">
          <h2>{counted(hits.length, 'matching guide')}{search?.truncated ? ' shown' : ''}</h2>
          <ol>{hits.map(hit => {
            const excerpt = manifest ? helpExcerpt(manifest.native,
              installed ? manifest.native.version : search?.version ?? '', hit.id, hit.text) : undefined;
            return <li key={hit.id}>
              <button type="button" data-guide={hit.id} onClick={() => open(hit.id, { hit, version: search?.version, fromResults: true })}><Text value={hit.title} /></button>
              {AREAS.has(hit.id) ? <small>{AREAS.get(hit.id)}</small> : null}
              {excerpt ? <p><Text value={excerpt} /></p> : null}
            </li>;
          })}</ol>
          {search?.truncated ? <p class="help-notice">More guides are available. Try a narrower phrase.</p> : null}
        </section><button type="button" class="help-back" onClick={() => home(true)}>Browse all topics →</button></>
          : <div class="help-notice help-empty">{ui.EmptyState({
            title: installed ? 'No installed guides match this question'
              : search?.truncated ? 'More guides are available' : 'No guides match this question',
            description: 'Try a shorter phrase such as “index a folder”, or browse the topics.',
            action: { label: 'Browse topics →', run: () => home(true) },
          })}</div>}
      </div> : !installed || manifest ? <>
        <section class="help-start"><h2>Getting started</h2>
          <div class="help-start-grid">{HELP_STARTING_TASKS.map(([id, label, description]) => <button type="button" key={id} onClick={() => open(id)}>
            <strong>{label}</strong><span>{description}</span>
          </button>)}</div></section>
        <div class="help-home-grid">
          {workbenchRoles && <section class="help-box" aria-label="Workbench roles"><h2>Workbench roles</h2>
            {WORKBENCH_ROLE_GUIDES.map(([id, role]) => <button key={id} type="button" onClick={() => open(id, { local: true })}>{role}</button>)}
          </section>}
          <section class="help-box"><h2>Browse by topic</h2>{guideLinks(HELP_TOPICS)}
            {library.length ? <details open={browsing || undefined}><summary>All guides</summary>
              {guideLinks(library.map(topic => [topic.id, topic.title]))}</details> : null}</section>
          <section class="help-box"><h2>Common problems</h2>{guideLinks(HELP_PROBLEMS)}</section>
        </div>
      </> : null}
      <footer class="help-footer">{version ? <span>AIRK {version}</span> : opening ? null : <span>Version unavailable</span>}
        <HelpLink label="Report a problem" destination={destinations?.report} /></footer>
      {reportPanel}
    </div>
  </section>;
}
