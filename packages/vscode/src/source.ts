// SPDX-License-Identifier: Apache-2.0
//! Reads the question of **Map change** from an editor.
import * as path from 'node:path';
import * as vscode from 'vscode';
import type { ActiveFile, SourceSelection } from './views/protocol';

const IDENTIFIER = /^[\p{L}_$][\p{L}\p{N}_$]*(?:(?:::|\.)[\p{L}_$][\p{L}\p{N}_$]*)*$/u;
/** One symbol, as Map change takes it, or null for anything longer. */
export function symbolIn(text: string): string | null {
    const trimmed = text.trim();
    return trimmed.length <= 256 && IDENTIFIER.test(trimmed) ? trimmed : null;
}

/** The file of an editor, or null for a document that is not a file on this computer. */
export function activeFile(editor: { readonly document: Pick<vscode.TextDocument, 'uri' | 'isDirty'> } | undefined): ActiveFile | null {
    return editor?.document.uri.scheme === 'file' ? { path: editor.document.uri.fsPath, unsaved: editor.document.isDirty } : null;
}
/** The file, line and symbol of an editor. A document that is not a file on this computer has none. */
export function sourceSelection(editor: Pick<vscode.TextEditor, 'document' | 'selection'>): SourceSelection | null {
    const { document, selection } = editor;
    if (document.uri.scheme !== 'file') { return null; }
    const word = selection.isEmpty ? document.getWordRangeAtPosition(selection.active) : selection;
    return {
        path: document.uri.fsPath, name: path.basename(document.uri.fsPath), line: selection.start.line + 1,
        symbol: word && word.start.line === word.end.line ? symbolIn(document.getText(word)) : null, unsaved: document.isDirty,
    };
}
