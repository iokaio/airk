// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import { blocks, helpSections } from '../../ui/src/helpMarkdown';
import { helpHits, helpObject, nativeHelpContent } from '../../ui/src/nativeHelp';
import { Markdown } from './helpMarkdownView';
import { Text } from './helpText';

type Selector = 'question' | 'topic' | 'command' | 'tool';
type HelpRequest = Record<string, unknown>;
export type HelpObservation = { output?: unknown; observation?: unknown; unavailable?: string };
export type HelpReader = (arguments_: HelpRequest) => Promise<HelpObservation>;
type Guide = { request: HelpRequest; reply: Record<string, unknown>; text: string };
type Search = { body: Record<string, unknown> };
const SELECTORS: readonly [Selector, string, number][] = [
  ['question', 'Search guides', 500], ['topic', 'Exact topic ID', 80],
  ['command', 'Exact CLI command', 160], ['tool', 'Exact tool name', 128],
];

export function ServiceHelp({ read }: { read: HelpReader }): JSX.Element {
  const [selector, setSelector] = useState<Selector>('question');
  const [value, setValue] = useState('');
  const [search, setSearch] = useState<Search>();
  const [guide, setGuide] = useState<Guide>();
  const [pending, setPending] = useState(false);
  const [problem, setProblem] = useState('');
  const [received, setReceived] = useState<readonly unknown[]>([]);
  const latest = useRef(0), article = useRef<HTMLElement>(null);
  useEffect(() => () => { latest.current++; }, []);

  async function run(request: HelpRequest, previous?: Guide, citedVersion?: unknown, citedText?: string): Promise<void> {
    const ticket = ++latest.current;
    setProblem(''); setPending(true);
    let observed: HelpObservation;
    try { observed = await read(request); }
    catch (error) { observed = { unavailable: error instanceof Error ? error.message : String(error) }; }
    if (latest.current !== ticket) return;
    setPending(false);
    const entry = { request, response: observed.observation ?? observed.output ?? observed.unavailable };
    setReceived(rows => previous || citedVersion !== undefined ? [...rows, entry] : [entry]);
    const body = nativeHelpContent(observed.output);
    if (!body || helpObject(observed.output)?.isError === true || body.error) {
      const error = helpObject(body?.error);
      const code = typeof error?.code === 'string' ? error.code : '';
      const message = typeof error?.message === 'string' ? error.message : '';
      setProblem(observed.unavailable || [code, message].filter(Boolean).join(' · ') || 'The Help response was unreadable.');
      return;
    }
    if ('question' in request) {
      if (typeof body.version !== 'string') { setProblem('The Help search response did not identify its release.'); return; }
      setSearch({ body }); return;
    }
    if (typeof body.content !== 'string' || typeof body.version !== 'string') {
      setProblem('The Help response did not include the requested text and release version.'); return;
    }
    if (citedVersion !== undefined && body.version !== citedVersion
      || citedText !== undefined && body.content !== citedText) {
      setProblem('The cited Help release is unavailable. Run the search again against the current service.'); return;
    }
    if (previous && (body.version !== previous.reply.version || body.topic !== previous.reply.topic
      || body.command !== previous.reply.command || body.tool !== previous.reply.tool
      || body.start_line !== previous.reply.next_line || body.total_lines !== previous.reply.total_lines)) {
      setProblem('The continuation does not match the Help document already open.'); return;
    }
    setGuide({ request: previous?.request ?? request, reply: body, text: previous ? previous.text + '\n' + body.content : body.content });
  }

  const open = (id: string, citedText?: string): void => { setGuide(undefined); void run({ topic: id }, undefined, search?.body.version, citedText); };
  const size = SELECTORS.find(([id]) => id === selector)![2];
  const hits = helpHits(search?.body, 'documents'), more = helpHits(search?.body, 'more');
  return <section class="panel service-help" aria-label="Service Help">
    <h2>Service Help</h2>
    <form class="row" onSubmit={event => {
      event.preventDefault();
      const query = String(new FormData(event.currentTarget).get('lookup') ?? '').trim();
      if (!query && selector !== 'topic') return;
      setSearch(undefined); setGuide(undefined);
      void run({ [selector]: query || 'topics' });
    }}>
      <label class="field">Look up<select value={selector} onChange={event => {
        setSelector(event.currentTarget.value as Selector); setValue('');
      }}>{SELECTORS.map(([id, label]) => <option key={id} value={id}>{label}</option>)}</select></label>
      <label class="field wide">{selector === 'question' ? 'Help question' : 'Exact name'}<input name="lookup" type="search" maxLength={size}
        value={value} onInput={event => setValue(event.currentTarget.value)} /></label>
      <button type="submit" disabled={!value.trim() && selector !== 'topic'}>{selector === 'question' ? 'Search Help' : 'Read Help'}</button>
    </form>
    {pending ? <p role="status">Loading Help…</p> : null}
    {problem ? <p role="alert"><Text value={problem} /></p> : null}
    {search ? <div aria-label="Ranked guides">
      <p>AIRK {String(search.body.version ?? '')} · Release guides</p>
      {typeof search.body.note === 'string' ? <p role="status"><Text value={search.body.note} /></p> : null}
      <ol>{hits.map(hit => <li key={hit.id}><button type="button" onClick={() => open(hit.id, hit.text)}><Text value={hit.title} /></button></li>)}</ol>
      {search.body.truncated === true ? <p role="status">The response reached its byte limit.</p> : null}
      {more.length ? <details><summary>Additional guide titles</summary><ul>{more.map(hit =>
        <li key={hit.id}><button type="button" onClick={() => open(hit.id)}><Text value={hit.title} /></button></li>)}</ul></details> : null}
    </div> : null}
    {guide ? <article ref={article} aria-label="Cited guide">
      <h3><Text value={String(guide.reply.title ?? guide.reply.topic)} /></h3>
      <p>AIRK {String(guide.reply.version)} · <code><Text value={String(guide.reply.command ?? guide.reply.tool ?? guide.reply.topic)} /></code></p>
      {!(guide.request.command || guide.request.tool) ? <>
        <nav aria-label="Cited sections">{[...helpSections(blocks(guide.text))].filter(([heading]) => heading.level > 1)
          .map(([heading, anchor]) => <button type="button" key={anchor} onClick={() =>
            article.current?.querySelector<HTMLElement>(`[data-help-section="${anchor}"]`)?.focus()}>{heading.text}</button>)}</nav>
        <Markdown source={guide.text} />
        {helpHits(guide.reply, 'topics').map(hit => <button type="button" key={hit.id} onClick={() => {
          const publication = guide.reply.version;
          setGuide(undefined); void run({ topic: hit.id }, undefined, publication);
        }}><Text value={hit.title} /></button>)}
        {(Array.isArray(guide.reply.documents) ? guide.reply.documents : []).filter((id): id is string => typeof id === 'string')
          .map(id => <button type="button" key={id} onClick={() => {
            const publication = guide.reply.version;
            setGuide(undefined); void run({ topic: id }, undefined, publication);
          }}><Text value={id} /></button>)}
      </> : <pre><Text value={guide.text} /></pre>}
      {guide.reply.truncated === true && typeof guide.reply.next_line === 'number'
        ? <p role="status">Through line {String(guide.reply.end_line)} of {String(guide.reply.total_lines)}.{' '}
          <button type="button" disabled={pending} onClick={() =>
            void run({ ...guide.request, start_line: guide.reply.next_line }, guide)}>Load next section</button></p> : null}
    </article> : null}
    {received.length ? <details><summary>Complete Help requests and responses</summary><pre><Text value={JSON.stringify(received, null, 2)} /></pre></details> : null}
  </section>;
}
