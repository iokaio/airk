// SPDX-License-Identifier: Apache-2.0
// Find presents native expression replies and translates UTF-8 spans into DOM selection offsets.
import type { SearchExpressionError } from '../../../contracts-gen/search_expression';
export type {
  SearchExpressionError as ExpressionError, SearchExpressionField as ExpressionField, SearchExpressionFields as ExpressionFields,
  SearchExpressionReply as ExpressionReply, SearchExpressionRequest as ExpressionRequest,
} from '../../../contracts-gen/search_expression';

export function expressionSpan(text: string, { start, end }: SearchExpressionError): [number, number] | null {
  if (start == null || end == null || !Number.isSafeInteger(start) || !Number.isSafeInteger(end) || start < 0 || start > end) return null;
  const bytes = new TextEncoder().encode(text);
  if (end > bytes.length) return null;
  const decode = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
  try {
    return [decode.decode(bytes.subarray(0, start)).length, decode.decode(bytes.subarray(0, end)).length];
  } catch {
    return null;
  }
}
