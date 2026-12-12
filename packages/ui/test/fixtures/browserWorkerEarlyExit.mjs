// SPDX-License-Identifier: Apache-2.0
// The reporter control ends this isolated node:test worker before any result.
import { logBrowserStartup } from '../browserWorkerDiagnostics.mjs';

const profile = process.env.AIRK_DOM_STARTUP_FIXTURE_PROFILE;
if (!profile) throw Error('Missing isolated browser profile fixture');
logBrowserStartup('opening browser CDP socket', { profile, marker: profile + '.owner' });
process.exit(Number(process.env.AIRK_DOM_STARTUP_FIXTURE_EXIT));
