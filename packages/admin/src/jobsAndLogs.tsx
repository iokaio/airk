// SPDX-License-Identifier: Apache-2.0
import type { ComponentChildren, JSX } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { Activity, type LogTarget } from './activity';
import { Logs } from './logs';

const tabs = [
  ['jobs', 'Jobs'], ['events', 'Events'], ['requests', 'Requests'], ['logs', 'Logs'], ['usage', 'Usage'],
] as const;
export type JobTab = (typeof tabs)[number][0];

export function JobsAndLogs(props: {
  tab?: JobTab;
  target?: LogTarget;
  initialJob?: string;
  onTab?(tab: JobTab, target?: LogTarget): void;
  usage?: ComponentChildren;
}): JSX.Element {
  const [active, setActive] = useState(props.tab ?? 'jobs');
  const [target, setTarget] = useState(props.target);
  useEffect(() => { if (props.tab) setActive(props.tab); }, [props.tab]);
  useEffect(() => { setTarget(props.target); }, [props.target?.job, props.target?.project]);
  function select(tab: JobTab, nextTarget = target) {
    setActive(tab);
    setTarget(nextTarget);
    props.onTab?.(tab, nextTarget);
  }
  return <>
    <div class="airk-toolbar actions" role="group" aria-label="Jobs and logs views">
      {tabs.filter(([id]) => id !== 'usage' || props.usage !== undefined).map(([id, label]) =>
        <button key={id} type="button" class={active === id ? 'wk-primary' : 'secondary'} aria-pressed={active === id} onClick={() => select(id)}>{label}</button>)}
    </div>
    <div hidden={active === 'logs' || active === 'usage'}>
      <Activity tab={active === 'logs' || active === 'usage' ? 'jobs' : active} initialJob={props.initialJob} onLogs={next => select('logs', next)} />
    </div>
    {active === 'logs' && <Logs target={target} onTargetChange={next => select('logs', next)} />}
    {active === 'usage' && props.usage}
  </>;
}
