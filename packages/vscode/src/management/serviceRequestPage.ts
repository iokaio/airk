// SPDX-License-Identifier: Apache-2.0
/** Pages the bounded saved-request snapshot without losing any rows from the native result. */
export function savedRequestPage<T>(requests: readonly T[], index: number) {
    const pageSize = 16;
    const pageCount = Math.max(1, Math.ceil(requests.length / pageSize));
    const current = Math.max(0, Math.min(index, pageCount - 1));
    const offset = current * pageSize;
    return { current, pageCount, offset, rows: requests.slice(offset, offset + pageSize) };
}
