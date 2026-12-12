// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import manifest from '../../ui/generated/help-manifest.json';
import { BundledHelpView, type BundledHelpProps } from './bundledHelpView';
export type { BundledHelpProps } from './bundledHelpView';

export function BundledHelp(props: BundledHelpProps): JSX.Element {
  return <BundledHelpView {...props} manifest={manifest} />;
}
