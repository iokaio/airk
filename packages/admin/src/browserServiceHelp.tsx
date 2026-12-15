// SPDX-License-Identifier: Apache-2.0
import manifest from '../../ui/generated/help-manifest.json';
import { call, type CallResult } from './api';
import { body, OPS } from './operations';
import { helpObject } from '../../ui/src/nativeHelp';
import { browserPath, managementBookmark, PROJECTS, WORKSPACE_SWITCHING_ANCHOR, type ManageView } from './browserRoutes';
import { ServiceHelp, type HelpNavigationProps, type HelpObservation, type HelpReader } from './serviceHelp';

export function browserHelpResponse(result: CallResult): HelpObservation {
  if (result.kind === 'ok') return { output: helpObject(result.envelope.result)?.result };
  return { unavailable: true, diagnostic: result.kind === 'failed' ? result.envelope.error : undefined };
}

const read: HelpReader = async arguments_ => {
  const { tools_call } = body.helpTopic('');
  return browserHelpResponse(await call(OPS.searchCall, { tools_call: { ...tools_call, arguments: arguments_ } }));
};

export function browserHelpDestinations(project?: string): NonNullable<HelpNavigationProps['destinations']> {
  const manage = (view: ManageView) => ({ href: browserPath({ space: 'service', area: 'manage', view }) });
  return {
    indexes: manage('index-library'), agents: manage('agents'), jobs: manage('activity'),
    service: manage('service'), workspace: { href: manage('agents').href + WORKSPACE_SWITCHING_ANCHOR },
    records: manage('records'), management: manage('overview'),
    workbench: { href: project ? browserPath({ space: project, area: 'workbench', view: 'search' }) : PROJECTS },
    trust: { href: managementBookmark(manage('help').href, { guide: 'workbench-workspace-trust', library: 'installed' }) },
  };
}

export function BrowserServiceHelp(props: HelpNavigationProps) {
  return <ServiceHelp {...props} manifest={manifest} read={read} />;
}
