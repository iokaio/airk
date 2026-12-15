// SPDX-License-Identifier: Apache-2.0
import { h, type JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import type { WorkbenchScoringStatus } from '../../contracts-gen/i3';
import type { NativeDiagnostic } from '../../ui/src/errorCatalog';
import { presentationComponents, type TechnicalDetailsOptions } from '../../ui/src/presentation';
import { presentResult, type OutcomeDescription } from '../../ui/src/resultPresenter';
import { nativeScoringStatus } from '../../vscode/src/scoringPresentation';
import { observeBrowserScoring } from './api';
import { currentSession } from './session';
import { CopyButton } from './agents';
import { OPS } from './operations';
import { resultOf, useCall } from './render';
import { Complete, ProblemLine } from './activity';

const ui = presentationComponents<JSX.Element>(h);
const settings = [
  { id: 'search', label: 'Sort passage search results', description: 'Show likely matches first.', read: (status: WorkbenchScoringStatus) => status.search_enabled },
  { id: 'screen-context', label: 'Select screen context', description: 'Choose relevant excerpts for the outgoing preview.', read: (status: WorkbenchScoringStatus) => status.screen_context_enabled },
] as const;

type Setting = (typeof settings)[number];
export type LocalScoringChange = { setting: Setting['id']; enabled: boolean; expectedRevision: string };
export type LocalScoringObservation =
  | { kind: 'ready'; status: WorkbenchScoringStatus; publicResult: unknown }
  | { kind: 'failed'; diagnostic: NativeDiagnostic; publicResult?: unknown };

const unavailable: Record<WorkbenchScoringStatus['verification'], string> = {
  unchecked: 'The built-in model files are awaiting verification.',
  verified: 'The scorer is unavailable on this computer.',
  missing: 'The built-in model files are missing.',
  integrity_failed: 'The built-in model files could not be verified.',
};

const description: OutcomeDescription<WorkbenchScoringStatus> = {
  title: 'Local scoring status',
  pending: 'Checking local scoring…',
  empty: 'Local scoring has not been checked.',
  success(status) {
    if (status.availability === 'verified') {
      return { title: 'Local scoring is ready', status: 'The built-in model is available on this computer.' };
    }
    if (status.availability === null && status.verification === 'verified') {
      return { title: 'Local scoring is idle', status: 'The built-in model is verified. AIRK has no active scoring session.' };
    }
    return {
      title: 'Local scoring is unavailable',
      status: unavailable[status.verification],
      nextStep: status.ordinary_retrieval ? 'Search is available in ordinary order.' : undefined,
    };
  },
};

type Props = {
  observation?: LocalScoringObservation;
  readOnlyInBrowser?: boolean;
  pending: boolean;
  refresh(): void;
  change?(change: LocalScoringChange): void;
  applying?: boolean;
  result?: { label: string; confirmed: boolean; diagnostic?: NativeDiagnostic; publicResult?: unknown; dispatch?: 'not-sent' | 'unknown' };
  technical?: Pick<TechnicalDetailsOptions, 'allowDownload' | 'copy' | 'export'>;
};

export function LocalScoring({ observation, readOnlyInBrowser, pending, refresh, change, applying, result, technical }: Props): JSX.Element {
  const status = observation?.kind === 'ready' ? observation.status : undefined;
  const [choice, setChoice] = useState<{ setting: Setting; enabled: boolean; revision: string }>();
  const trigger = useRef<HTMLButtonElement>();
  const confirmation = useRef<HTMLButtonElement>(null);
  const valid = choice !== undefined && choice.revision === status?.configuration_revision;
  useEffect(() => {
    if (valid) confirmation.current?.focus();
  }, [valid]);
  function close() {
    setChoice(undefined);
    trigger.current?.focus();
  }
  const observed = observation?.publicResult === undefined ? undefined : {
    ...technical, filename: 'airk-local-scoring.json', value: observation.publicResult,
  };
  const view = presentResult(status ? { phase: 'success', value: status } : pending ? { phase: 'loading' }
    : observation?.kind === 'failed' ? { phase: 'error', diagnostic: observation.diagnostic,
      context: { action: 'reading local scoring status', dispatch: 'read' } }
      : { phase: 'empty' }, description);
  const offerScreenContext = !pending && status?.screen_context_enabled === false;
  return <section aria-label="Local scoring">
    {readOnlyInBrowser && <div class="panel">
      <p>Read-only in the browser. In VS Code, open AIRK Management, then Local scoring status to change these settings.</p>
      {offerScreenContext && <>
        <p>Turn on scoring to select relevant excerpts for the outgoing preview:</p>
        <div class="row"><code>airk scoring on --screen-context</code><CopyButton text="airk scoring on --screen-context" label="Copy command" /></div>
      </>}
    </div>}
    {ui.Toolbar({ label: 'Local scoring actions', items: [
      <button type="button" class="secondary" disabled={pending || applying} onClick={refresh}>Check again</button>,
    ] })}
    {pending && status && ui.LoadingState({ message: description.pending })}
    {ui.Outcome(view, observed)}
    {status && <section class="panel">
      <h2>Where to use scoring</h2>
      {ui.CompactList({ label: 'Local scoring settings', items: settings.map(setting => ({
        key: setting.id,
        content: <div class="airk-scoring-choice">
          <div>
            {readOnlyInBrowser ? <span>{setting.label}</span> : <label>
              <input type="checkbox" checked={setting.read(status)} disabled aria-describedby={'scoring-' + setting.id} />
              {setting.label}
            </label>}
            <p><strong>{setting.read(status) ? 'On' : 'Off'}</strong></p>
            <p id={'scoring-' + setting.id}>{setting.description}</p>
          </div>
          {change && <button type="button" class="secondary" disabled={pending || applying} onClick={event => {
            trigger.current = event.currentTarget;
            setChoice({ setting, enabled: !setting.read(status), revision: status.configuration_revision });
          }}>Review setting</button>}
          {valid && choice.setting.id === setting.id && <section class="panel" aria-label={'Review ' + setting.label}>
            <h3>{choice.enabled ? 'Turn on' : 'Turn off'} {setting.label.toLowerCase()}</h3>
            <p>{choice.enabled ? setting.description : setting.id === 'search'
              ? 'Matching passages will appear in ordinary search order.'
              : 'The outgoing preview will use the ordinary excerpt selection.'}</p>
            <div class="actions">
              <button ref={confirmation} type="button" disabled={pending || applying} onClick={() => {
                change?.({ setting: setting.id, enabled: choice.enabled, expectedRevision: choice.revision });
                close();
              }}>{choice.enabled ? 'Turn on' : 'Turn off'}</button>
              <button type="button" class="secondary" onClick={close}>Cancel</button>
            </div>
          </section>}
        </div>,
      })) })}
      {choice && !valid && <p role="alert">The saved settings changed. Review the latest setting before applying a change.</p>}
      {result && ui.Outcome(presentResult(result.confirmed ? { phase: 'success', value: result.label }
        : { phase: 'error', diagnostic: result.diagnostic ?? {}, context: { action: 'saving ' + result.label.toLowerCase(), dispatch: result.dispatch ?? 'not-sent' } }, {
        title: 'Local scoring setting', pending: 'Saving the setting…',
        success: label => ({ title: 'Local scoring setting saved', status: label }),
      }), result.publicResult === undefined ? undefined : {
        ...technical, filename: 'airk-scoring-change.json', value: result.publicResult,
      })}
    </section>}
  </section>;
}

function LocalModels(): JSX.Element {
  const [catalog, run] = useCall();
  const pending = catalog.phase === 'pending';
  const result = resultOf(catalog) as { document?: { bundled_model?: { manifest?: { name?: unknown } } } } | undefined;
  const model = result?.document?.bundled_model?.manifest?.name;
  return <section class="panel" aria-label="Local models">
    <h2>Local models</h2>
    <button type="button" class="secondary" disabled={pending} onClick={() => void run(OPS.modelsCatalog, { model_catalog: {} })}>Check local models</button>
    {pending && <p role="status">Checking local models…</p>}
    {catalog.phase === 'done' && catalog.result.kind === 'ok' && <p role="status">Local model information is available.{typeof model === 'string' ? ' Bundled model: ' + model + '.' : ''}</p>}
    <ProblemLine state={catalog} /><Complete state={catalog} />
  </section>;
}

export function BrowserScoringStatus({ allowDownload = true }: { allowDownload?: boolean } = {}): JSX.Element {
  const [observation, setObservation] = useState<LocalScoringObservation>();
  const [pending, setPending] = useState(false);
  const ticket = useRef(0);
  const session = currentSession();
  async function read() {
    const attempt = ++ticket.current;
    setPending(true);
    const reply = await observeBrowserScoring();
    if (attempt !== ticket.current) return;
    const publicResult = reply.kind === 'ok' || reply.kind === 'failed' ? reply.envelope : undefined;
    const status = nativeScoringStatus(reply.kind === 'ok'
      ? (reply.envelope.result as { scoring?: unknown } | null)?.scoring : undefined);
    setObservation(status ? { kind: 'ready', status, publicResult }
      : { kind: 'failed', diagnostic: reply.kind === 'failed' ? { ...reply.envelope.error, retry_after_ms: reply.envelope.error.retry_after_ms ?? undefined } : {}, publicResult });
    setPending(false);
  }
  useEffect(() => {
    setObservation(undefined);
    void read();
    return () => { ticket.current++; };
  }, [session]);
  return <>
    <LocalScoring observation={observation} pending={pending} refresh={() => void read()} technical={{ allowDownload }} readOnlyInBrowser />
    {session && <LocalModels />}
  </>;
}
