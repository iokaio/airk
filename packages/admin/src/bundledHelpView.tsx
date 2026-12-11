// SPDX-License-Identifier: Apache-2.0
import type { JSX } from 'preact';
import { ServiceHelp, type HelpNavigationProps } from './serviceHelp';
import type manifestData from '../../ui/generated/help-manifest.json';

export type BundledHelpProps = HelpNavigationProps;

export function BundledHelpView(props: BundledHelpProps & { manifest: typeof manifestData }): JSX.Element {
  return <ServiceHelp {...props} />;
}
