// SPDX-License-Identifier: Apache-2.0
// Written by scripts/build-views.cjs from packages/admin/src/operations.ts,
// which names every operation that an Admin page may send, and from the native
// roster, which says which of them only read.
export const CALLS: Readonly<Record<string, string>>;
export const READS: readonly string[];
