// SPDX-License-Identifier: Apache-2.0
// The extension build bundles the shared Workbench instruction catalog for the native panel.
export const activityInstructions: readonly { name: string; text: string }[];
export const baseInstruction: string;
export function visibleInstruction(base: boolean, activity: { name: string; text: string } | undefined): { name: string; text: string } | null;
