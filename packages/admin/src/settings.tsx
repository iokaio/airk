// SPDX-License-Identifier: Apache-2.0
// Agent settings: the agent settings file (agent_assist/CONTRACT.md A14). The service
// sends every key with its limits, default and value in force; this page edits them locally and
// sends one apply against the revision it read. Every untrusted string is rendered as text.
import type { JSX } from 'preact';
import { useEffect, useRef, useState } from 'preact/hooks';
import type { SettingEntry, SettingsDocument } from '../../contracts-gen/i3';
import { call } from './api';
import { JsonBlock, Panel, Text, type CallState } from './render';
import {
  checkDraft,
  createSettingsWorkspace,
  draftOf,
  lockedIn,
  type Draft,
  type SettingsView,
  type SettingsWorkspace,
} from './settingsWorkspace';

/** The entries in document order, grouped by their first appearance. */
export function groupsOf(entries: readonly SettingEntry[]): { group: string; entries: SettingEntry[] }[] {
  const groups: { group: string; entries: SettingEntry[] }[] = [];
  for (const entry of entries) {
    const found = groups.find(candidate => candidate.group === entry.group);
    if (found) found.entries.push(entry);
    else groups.push({ group: entry.group, entries: [entry] });
  }
  return groups;
}

const inputId = (key: string): string => `au-setting-${key}`;

function SettingsDetails(props: { state: CallState; filename: string }): JSX.Element | null {
  if (props.state.phase !== 'done') return null;
  const { result } = props.state;
  if (result.kind !== 'ok' && result.kind !== 'failed') return null;
  const envelope = { ...result.envelope };
  delete envelope.review;
  return <JsonBlock name={props.filename} value={envelope} />;
}

function SettingInput(props: {
  entry: SettingEntry;
  draft: Draft;
  disabled: boolean;
  invalid: boolean;
  onEdit: (draft: Draft) => void;
}): JSX.Element {
  const { entry, draft, disabled, invalid } = props;
  const id = inputId(entry.key);
  const common = { id, disabled, 'aria-invalid': invalid ? true : undefined, class: invalid ? 'invalid' : '' };
  switch (entry.kind) {
    case 'boolean':
      return <input {...common} type="checkbox" checked={draft === true} onChange={event => props.onEdit(event.currentTarget.checked)} />;
    case 'integer':
    case 'number':
      return (
        <input
          {...common}
          type="number"
          min={entry.minimum ?? undefined}
          max={entry.maximum ?? undefined}
          step={entry.kind === 'integer' ? 1 : 'any'}
          value={String(draft)}
          onInput={event => props.onEdit(event.currentTarget.value)}
        />
      );
    case 'choice':
      return (
        <select {...common} value={String(draft)} onChange={event => props.onEdit(event.currentTarget.value)}>
          {(entry.choices ?? []).map(choice => <option key={choice} value={choice}>{choice}</option>)}
        </select>
      );
    case 'words':
      return (
        <input
          {...common}
          type="text"
          autocomplete="off"
          spellcheck={false}
          aria-describedby={`${id}-help`}
          value={String(draft)}
          onInput={event => props.onEdit(event.currentTarget.value)}
        />
      );
    default:
      return (
        <input
          {...common}
          type="text"
          autocomplete="off"
          spellcheck={false}
          maxLength={entry.max_length ?? undefined}
          value={String(draft)}
          onInput={event => props.onEdit(event.currentTarget.value)}
        />
      );
  }
}

const settingsNumber = new Intl.NumberFormat('en-US', { maximumFractionDigits: 20 });

function settingsUnit(entry: SettingEntry): string {
  if (entry.key.startsWith('hooks.deadlineMs.') || entry.key === 'related.maxDeadlineMs') return ' ms';
  if (entry.key.startsWith('hooks.timeoutSeconds.')) return ' seconds';
  return '';
}

function settingValue(entry: SettingEntry, value: unknown): string {
  if (typeof value === 'number') return settingsNumber.format(value) + settingsUnit(entry);
  if (typeof value === 'boolean') return value ? 'On' : 'Off';
  const display = String(draftOf(entry, value));
  return display || (entry.kind === 'words' ? 'None' : 'Empty');
}

function limitsText(entry: SettingEntry): string | null {
  switch (entry.kind) {
    case 'integer':
    case 'number': {
      const min = entry.minimum, max = entry.maximum;
      if (typeof min === 'number' && typeof max === 'number') {
        return `Enter ${settingsNumber.format(min)}–${settingsNumber.format(max)}${settingsUnit(entry)}.`;
      }
      if (typeof min === 'number') return `Enter at least ${settingValue(entry, min)}.`;
      if (typeof max === 'number') return `Enter at most ${settingValue(entry, max)}.`;
      return null;
    }
    case 'words': return `Comma-separated; at most ${entry.max_items ?? 'a limited number of'} words of at most ${entry.max_length ?? 'a limited number of'} bytes, no spaces.`;
    case 'text': return `At most ${entry.max_length ?? 'a limited number of'} bytes.`;
    default: return null;
  }
}

function settingProblem(problem: SettingsDocument['problems'][number], entry?: SettingEntry): string {
  switch (problem.code) {
    case 'file_too_large': return 'The settings file exceeds the allowed size. AIRK uses the defaults.';
    case 'file_unreadable': return 'AIRK could not read the settings file and uses the defaults.';
    case 'file_not_utf8': return 'Save the settings file as UTF-8. AIRK uses the defaults.';
    case 'file_not_json': return 'The settings file has invalid JSON syntax. AIRK uses the defaults.';
    case 'file_not_object': return 'The settings file must contain an object. AIRK uses the defaults.';
    case 'profile_unknown': return 'This profile is missing. AIRK uses the global settings.';
    case 'section_invalid': return 'This section needs a valid profile name or repository location and a group of settings.';
    case 'unknown_key': return 'AIRK does not recognize this setting and ignored the saved value.';
    case 'global_only': return 'This setting applies to the whole service. Move it to Global.';
    case 'workbench_child_limit_caution_required': return 'Confirm the exact child limit above four before using it.';
    case 'invalid_value': {
      if (!entry) return 'The saved value is invalid and was ignored.';
      if (entry.kind === 'boolean') return 'Choose On or Off.';
      if (entry.kind === 'choice') return entry.choices?.length ? `Choose one of ${entry.choices.join(', ')}.` : 'Choose an available option.';
      const limits = limitsText(entry);
      if (entry.kind === 'integer' || entry.kind === 'number') {
        if (problem.detail.startsWith('must be from ') && limits) return 'The saved number is outside the allowed range. ' + limits;
        return [entry.kind === 'integer' ? 'Enter a whole number.' : 'Enter a number.', limits].filter(Boolean).join(' ');
      }
      if (entry.kind === 'words') return ['Use a list of separate words.', limits].filter(Boolean).join(' ');
      return ['Use text without control characters.', limits].filter(Boolean).join(' ');
    }
    default: return 'AIRK could not use this saved value. Check the setting and its allowed values.';
  }
}

function SettingsProblems({ document }: { document: SettingsDocument }): JSX.Element | null {
  if (document.problems.length === 0) return null;
  return <div class="au-problems" role="alert">
    <p>AIRK could not use {document.problems.length} saved {document.problems.length === 1 ? 'setting' : 'settings'}.</p>
    <ul aria-label="Settings that need attention">{document.problems.map((problem, index) => {
      const entry = document.entries.find(candidate => candidate.key === problem.key);
      const section = /^\[(profile|repository):(.+)\]$/.exec(problem.section);
      const label = section ? `${section[1] === 'profile' ? 'Profile' : 'Repository'} ${section[2]}`
        : problem.section ? 'Unrecognized section' : 'Global';
      return <li key={index}><strong><Text value={entry?.description ??
        (problem.key ? 'Unrecognized setting' : problem.section ? 'Section' : 'Settings file')} /></strong>
        {' · '}<Text value={label} />. {settingProblem(problem, entry)}</li>;
    })}</ul>
  </div>;
}

function Row(props: { entry: SettingEntry; view: SettingsView; owner: SettingsWorkspace }): JSX.Element {
  const { entry, view, owner } = props;
  const section = view.document?.section ?? '';
  const locked = lockedIn(entry, section);
  const busy = view.reading || view.applying;
  const edited = view.drafts[entry.key];
  const draft = edited ?? draftOf(entry);
  const problem = edited === undefined || locked ? null : checkDraft(entry, edited);
  const error = problem !== null && !problem.ok ? problem.error : null;
  const limits = limitsText(entry);
  return (
    <div class="au-setting" data-key={entry.key}>
      <p class="au-setting-head">
        <label for={inputId(entry.key)}><Text value={entry.description} /></label>{' '}
        {entry.stored ? <span class="au-badge au-warn" title="The file holds a value for this key">{section === '' ? 'Changed' : 'Set in this section'}</span> : null}{' '}
        {entry.global_only ? <span class="au-badge au-neutral">Global only</span> : null}
      </p>

      <div class="row">
        <SettingInput entry={entry} draft={draft} disabled={locked || busy} invalid={error !== null} onEdit={next => owner.edit(entry.key, next)} />
        <span class="muted">Default: <code><Text value={settingValue(entry, entry.default)} /></code></span>
        <button type="button" class="small secondary" disabled={!entry.stored || locked || busy} onClick={() => void owner.restoreDefault(entry.key)}>
          Restore Default
        </button>
      </div>
      {limits !== null ? <p class="muted" id={`${inputId(entry.key)}-help`}>{limits}</p> : null}
      {locked ? <p class="muted">{entry.key.startsWith('workbench.permissions.') ? 'Use Agent profiles to review and change this permission.' : 'This setting applies to the whole service. Select Global to change it.'}</p> : null}
      {error !== null ? <p class="error" role="alert">Invalid: <Text value={error} /></p> : null}
    </div>
  );
}

/** The page over one state snapshot; the workspace owns every action. */
export function SettingsPage(props: { view: SettingsView; owner: SettingsWorkspace }): JSX.Element {
  const { view, owner } = props;
  const document = view.document;
  const busy = view.reading || view.applying;
  const section = document?.section ?? '';
  const listed = document?.sections.some(candidate => candidate.name === section) ?? false;
  const unsaved = view.plan.changes.length;
  return (
    <>
      <Panel title="Settings file">
        <p>
          Configure hooks, the session map, the local model and the find and related tools.
          Each value shows its default, and a marker when the file holds a different one. Edits are sent together with
          Apply changes, against the revision read here.
        </p>
        <div class="row">
          <button type="button" disabled={busy} onClick={() => void owner.read()}>
            {view.reading ? 'Reading settings…' : 'Refresh'}
          </button>
        </div>
        {document !== null ? (
          <dl class="summary">
            <dt>File</dt><dd><code><Text value={document.path} /></code></dd>
            <dt>File exists</dt><dd>{document.exists ? 'Yes' : 'No: every value is its default until the first change is applied'}</dd>
          </dl>
        ) : null}
        {view.readProblem !== null ? <div class="au-problem" role="alert"><p><Text value={view.readProblem} /></p></div> : null}
        {document && <SettingsProblems document={document} />}
        <SettingsDetails state={view.readState} filename="airk-agent-settings.json" />
      </Panel>
      {document !== null ? (
        <>
          <Panel title="Section">
            <p>
              The global part applies everywhere. A profile ({'[profile:NAME]'}) is chosen by a session; a repository
              section ({'[repository:PATH]'}) applies to indexes under that folder. A section holds only the values it
              changes.
            </p>
            <div class="row">
              <label class="field">
                Section
                <select
                  value={section}
                  disabled={busy}
                  onChange={event => void owner.select(event.currentTarget.value)}
                >
                  <option value="">Global</option>
                  {document.sections.map(entry => <option key={entry.name} value={entry.name}>{entry.name}</option>)}
                  {section !== '' && !listed ? <option value={section}>{section} (new: created by the first change)</option> : null}
                </select>
              </label>
            </div>
            <div class="row">
              <label class={view.profileInvalid ? 'field invalid' : 'field'}>
                New profile name
                <input
                  type="text"
                  autocomplete="off"
                  spellcheck={false}
                  placeholder="letters, digits, . _ -"
                  class={view.profileInvalid ? 'invalid' : ''}
                  value={view.profileName}
                  onInput={event => owner.profileInput(event.currentTarget.value)}
                />
              </label>
              <button type="button" class="secondary" disabled={busy || view.profileName === '' || view.profileInvalid} onClick={() => void owner.useProfile()}>
                Use profile
              </button>
            </div>
            {view.profileInvalid ? <p class="error" role="alert">A profile name is 1 to 64 letters, digits, dots, underscores or hyphens.</p> : null}
            {section !== '' && !listed ? <p class="muted">This section is not in the file yet. The first change applied to it creates it.</p> : null}
            <div class="row">
              <button type="button" class="secondary" disabled={busy || view.review !== null || (section !== '' && !listed)} onClick={() => owner.askRestoreAll()}>
                Restore All Defaults
              </button>
              {section !== '' ? (
                <button type="button" class="danger" disabled={busy || view.review !== null || !listed} onClick={() => owner.askRemoveSection()}>
                  Remove section
                </button>
              ) : null}
            </div>
            {view.review === 'restore_all' ? (
              <div class="au-notice" role="group" aria-label="Confirm restore all defaults">
                <p>Restore every value of {section === '' ? 'the global part' : <code><Text value={section} /></code>} to its default? Unsaved edits are discarded.</p>
                <button type="button" class="danger" disabled={busy} onClick={() => void owner.confirmReview()}>Confirm restore all</button>{' '}
                <button type="button" class="secondary" onClick={() => owner.cancelReview()}>Cancel</button>
              </div>
            ) : null}
            {view.review === 'remove_section' ? (
              <div class="au-notice" role="group" aria-label="Confirm remove section">
                <p>Remove the section <code><Text value={section} /></code> and every value it holds? Unsaved edits are discarded.</p>
                <button type="button" class="danger" disabled={busy} onClick={() => void owner.confirmReview()}>Confirm remove section</button>{' '}
                <button type="button" class="secondary" onClick={() => owner.cancelReview()}>Cancel</button>
              </div>
            ) : null}
          </Panel>
          <Panel title="Changes">
            <p role="status">
              {view.applying ? 'Applying…' : unsaved === 0 && view.plan.invalid.length === 0
                ? 'No unsaved changes.'
                : `${unsaved} unsaved change${unsaved === 1 ? '' : 's'}${view.plan.invalid.length > 0 ? `; ${view.plan.invalid.length} invalid` : ''}.`}
            </p>
            {unsaved > 0 && <ul aria-label="Unsaved setting changes">{view.plan.changes.map(change => {
              const entry = document.entries.find(setting => setting.key === change.key);
              if (!entry) return null;
              const preview = (value: unknown) => {
                const display = draftOf(entry, value);
                return typeof display === 'boolean' ? display ? 'On' : 'Off' : display || 'Empty';
              };
              return <li key={entry.key}>{entry.description} · {preview(entry.value)} to {preview(change.value)}</li>;
            })}</ul>}
            {view.plan.invalid.length > 0 ? (
              <ul class="au-invalid" role="alert">
                {view.plan.invalid.map(entry => <li key={entry.key}>
                  <Text value={document.entries.find(setting => setting.key === entry.key)?.description ?? 'Selected setting'} />. <Text value={entry.error} />
                </li>)}
              </ul>
            ) : null}
            <div class="row">
              <button type="button" disabled={busy || unsaved === 0 || view.plan.invalid.length > 0} onClick={() => void owner.apply()}>
                Apply changes
              </button>
              <button type="button" class="secondary" disabled={busy || Object.keys(view.drafts).length === 0} onClick={() => owner.discard()}>
                Discard edits
              </button>
            </div>
            {view.notice !== null ? (
              <p class={view.notice.tone === 'error' ? 'error' : undefined} role={view.notice.tone === 'ok' ? 'status' : 'alert'}>
                <Text value={view.notice.text} />
              </p>
            ) : null}
            <SettingsDetails state={view.applyState} filename="airk-agent-settings-change.json" />
          </Panel>
          {groupsOf(document.entries).map(group => (
            <Panel key={group.group} title={group.group}>
              {group.entries.map(entry => <Row key={entry.key} entry={entry} view={view} owner={owner} />)}
            </Panel>
          ))}
        </>
      ) : null}
    </>
  );
}

function ReadOnlySettings(props: { view: SettingsView; owner: SettingsWorkspace }): JSX.Element {
  const { view, owner } = props;
  const document = view.document;
  return <>
    <Panel title="Policy settings">
      <details><summary>How to change agent settings</summary>
        <p>In the VS Code Command Palette, open AIRK Management. Choose Agents, then Agent policy settings.</p>
      </details>
      <button type="button" class="secondary" disabled={view.reading} onClick={() => void owner.read()}>Refresh policy</button>
      {view.reading ? <p role="status">Reading policy…</p> : null}
      {view.readProblem ? <p role="alert">{view.readProblem}</p> : null}
      {document ? <label class="field">Section<select value={document.section} disabled={view.reading}
        onChange={event => void owner.select(event.currentTarget.value)}>
        <option value="">Global</option>
        {document.sections.map(section => <option key={section.name} value={section.name}>{section.name}</option>)}
      </select></label> : null}
      {document ? <dl class="summary">
        <dt>File</dt><dd><code>{document.path}</code></dd>
      </dl> : null}
      {document && <SettingsProblems document={document} />}
      <SettingsDetails state={view.readState} filename="airk-agent-settings.json" />
    </Panel>
    {document ? groupsOf(document.entries).map(group => <Panel key={group.group} title={group.group}>
      <dl>{group.entries.map(entry => <div class="au-setting" key={entry.key}>
        <dt>{entry.description}</dt>
        <dd><output>{settingValue(entry, entry.value)}</output></dd>
      </div>)}</dl>
    </Panel>) : null}
  </>;
}

export function AgentSettings(props: { readOnly?: boolean } = {}): JSX.Element {
  const [, changed] = useState(0);
  const owner = useRef<SettingsWorkspace | null>(null);
  if (!owner.current) owner.current = createSettingsWorkspace({ run: call, changed: () => changed(value => value + 1) });
  const workspace = owner.current;
  useEffect(() => {
    void workspace.read('');
    return () => workspace.dispose();
  }, [workspace]);
  return props.readOnly ? <ReadOnlySettings view={workspace.view()} owner={workspace} />
    : <SettingsPage view={workspace.view()} owner={workspace} />;
}
