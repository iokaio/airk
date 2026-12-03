// SPDX-License-Identifier: Apache-2.0
import { call } from './api';
import { body, OPS } from './operations';
import { HELP_TOOL, helpObject } from '../../ui/src/nativeHelp';
import { ServiceHelp, type HelpReader } from './serviceHelp';

const read: HelpReader = async arguments_ => {
  const unselected = body.helpTopic('');
  const result = await call(OPS.searchCall, {
    tools_call: { ...unselected.tools_call, tool: HELP_TOOL, arguments: arguments_ },
  });
  switch (result.kind) {
    case 'ok': return { output: helpObject(result.envelope.result)?.result, observation: result };
    case 'failed': return { observation: result, unavailable: result.envelope.error.code };
    case 'transport': return { observation: result, unavailable: result.message };
    case 'no_session': return { observation: result, unavailable: 'Service Help requires an active local Admin connection.' };
  }
};

export function BrowserServiceHelp() {
  return <ServiceHelp read={read} />;
}
