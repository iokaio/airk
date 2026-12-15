// SPDX-License-Identifier: Apache-2.0
// What the Workbench says when it stops, in a VS Code window and in the browser: words for a person, and no term of the program.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import * as ts from 'typescript';
import { EvidenceFailure } from '../explorerEvidenceCore';
import { CHANGED_VERSION, EXPLORER_ERRORS, explorerError, PLAIN_ERRORS, PLAIN_READS, plainFailure, type ExplorerErrorCode } from '../explorerErrors';
import { originatingResult } from '../explorerSearch';
import { SessionError } from '../airkctl/session';
import { ToolCallError } from '../airkctl/tools';
import { messageOf, readFailure } from '../workbenchSearchRows';

const PACKAGES = path.resolve(__dirname, '../../..'), FOLDER = path.join(PACKAGES, 'vscode/src/workbench');
/** What a press on Open file goes through outside that folder, in either host, and the other reads of the same files. */
const SHARED = ['vscode/src/airkctl/tools.ts', 'vscode/src/airkctl/workbenchOwner.ts', 'vscode/src/airkctl/features/windowScope.ts', 'vscode/src/nativeMetadata.ts',
    'vscode/src/workbenchImpact.ts', 'vscode/src/workbenchSearchRows.ts', 'vscode/src/editorWebview/evidenceDesk.ts', 'vscode/src/editorWebview/evidencePage.ts',
    'ui/src/workbench/search.ts', 'ui/src/workbench/composeDraft.ts', 'ui/src/workbench/contextPage.ts',
    'admin/src/BrowserWorkbench.tsx', 'admin/src/BrowserSearch.tsx', 'admin/src/BrowserProjectPage.tsx', 'admin/src/WorkbenchEvidenceScreen.tsx',
    'admin/src/WorkbenchRecipes.tsx', 'admin/src/WorkbenchPresentation.ts', 'admin/src/impact/BrowserImpact.tsx', 'admin/src/projectSpace.ts', 'admin/src/workbenchSearch.ts'];
/** The failures that carry the registry text of a code. A page shows the plain sentence of the code, and that text in Details. */
const CODED = ['explorerErrors.ts', 'explorerEvidenceCore.ts', 'explorerFacts.ts', 'explorerSearch.ts', 'explorerSource.ts'];
/** Terms of the program that no sentence for a person uses. */
const INTERNAL = /\b(native|owner|binding|bindings|packet|digest|receipt|authority|WindowScope|scope|publication|identity|identities|originating|canonical|escapes|unqualified|qualified|attachment|relay|frozen|freeze|catalog|roster|consumed|admission|dispatch|member|members|hash|vector|roster|continuation|observation|projection|receipts|index set|index sets)\b/i;
/** The review forms, which SCR-05 rebuilds. */
const LATER = ['reviewOperations.ts'];

/** Every fixed text that a file throws as an Error, with its line. */
function thrown(file: string): { line: number; text: string }[] {
    const source = ts.createSourceFile(file, readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true);
    const constants = new Map<string, string>(), found: { line: number; text: string }[] = [];
    const visit = (node: ts.Node, act: (node: ts.Node) => void): void => { act(node); node.forEachChild(child => visit(child, act)); };
    visit(source, node => {
        if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer && ts.isStringLiteralLike(node.initializer)) constants.set(node.name.text, node.initializer.text);
    });
    visit(source, node => {
        if (!(ts.isNewExpression(node) || ts.isCallExpression(node))) return;
        const name = node.expression.getText(source);
        if (!/Error$|EvidenceFailure$|^failed$/.test(name)) return;
        // The detail of a code is for Details. Only its third part, if it has one, is for the person.
        for (const argument of name === 'explorerError' ? (node.arguments ?? []).slice(2) : node.arguments ?? []) {
            if (ts.isCallExpression(argument) || ts.isObjectLiteralExpression(argument) && name !== 'EvidenceFailure') continue;
            visit(argument, part => {
                // A comparison inside the message is not part of it.
                if (ts.isBinaryExpression(part.parent) && part.parent.operatorToken.kind === ts.SyntaxKind.EqualsEqualsEqualsToken) return;
                const text = ts.isStringLiteralLike(part) || ts.isTemplateHead(part) || ts.isTemplateMiddleOrTemplateTail(part) ? part.text
                    : ts.isIdentifier(part) ? constants.get(part.text) : undefined;
                // A code such as workbench_scope_changed is for the program, and a page replaces it with its sentence.
                if (text && text.includes(' ')) found.push({ line: source.getLineAndCharacterOfPosition(part.getStart(source)).line + 1, text });
            });
        }
    });
    return found;
}

test('no refusal of the Workbench tells a person about the insides of AIRK', () => {
    const files = [...readdirSync(FOLDER).filter(file => file.endsWith('.ts') && !file.endsWith('.d.ts') && !LATER.includes(file)).map(file => path.join(FOLDER, file)),
        ...[...SHARED, ...CODED.map(file => 'vscode/src/' + file)].map(file => path.join(PACKAGES, file))];
    const sentences = files.flatMap(file => thrown(file).map(row => ({ file, ...row })));
    assert.ok(sentences.length > 100, 'the sentences were found: ' + sentences.length);
    assert.deepEqual(sentences.filter(row => INTERNAL.test(row.text)).map(row => `${path.relative(PACKAGES, row.file)}:${row.line} ${row.text}`), []);
});

test('a failure with the text of a code reads as plain words, and Details keeps that text', () => {
    for (const code of Object.keys(EXPLORER_ERRORS) as ExplorerErrorCode[]) {
        const detail = 'The originating member publication changed.', error = new EvidenceFailure(explorerError(code, detail));
        assert.equal(messageOf(error), PLAIN_ERRORS[code]);
        assert.doesNotMatch(PLAIN_ERRORS[code], INTERNAL);
        assert.deepEqual(readFailure(error, 'opening this file'), { message: PLAIN_ERRORS[code], technical: `${code}: ${EXPLORER_ERRORS[code].message} ${detail}` });
    }
    assert.doesNotMatch(CHANGED_VERSION, INTERNAL);
    for (const sentence of Object.values(PLAIN_READS)) assert.doesNotMatch(sentence, INTERNAL);
    // A sentence that was written for the person stays as it is.
    assert.equal(plainFailure(new EvidenceFailure({ code: 'EVIDENCE_MISMATCH', message: 'The search reply could not be verified. Search again.' })), undefined);
    assert.equal(plainFailure(Error('Try again.')), undefined);
});

test('Open file never shows the code or the words of a refusal, and Details keeps both', () => {
    for (const code of ['busy', 'not_found', 'revision_unavailable', 'worker_start_exhausted', 'a_code_that_nobody_knows']) {
        const { message, technical } = readFailure(new Error('publication is not retained', { cause: { code, message: 'publication is not retained' } }), 'opening this file');
        assert.doesNotMatch(message, /[a-z]_[a-z]/);
        assert.doesNotMatch(message, INTERNAL);
        assert.equal(technical, code + ': publication is not retained');
    }
    assert.deepEqual(readFailure(new ToolCallError('overloaded', 'session_queue_full'), 'opening this file'), { message: PLAIN_READS.busy, technical: 'overloaded: session_queue_full' });
    assert.deepEqual(readFailure(new SessionError('session_busy', false), 'opening this file'), { message: 'AIRK could not reach its local service.', technical: 'session_busy' });
});

test('a file whose index has a newer version says so', () => {
    const origin = { index_id: 'idx_1', project_ids: ['prj_1'], source_root_id: 'src_1', source_relative_path: 'src/csv.rs', publication: { token: 'b'.repeat(64) } };
    const reply = { schema: 'airk.combined-read/1', members: [{ index_id: 'idx_1', outcome: 'complete', result: { structuredContent: { publication: { token: 'c'.repeat(64) } } } }] };
    assert.throws(() => originatingResult(reply, origin as never), (error: unknown) => {
        const { message, technical } = readFailure(error, 'opening this file');
        assert.equal(message, 'The indexed version changed after AIRK showed this. Search again, then use the new result.');
        assert.match(technical ?? '', /^EVIDENCE_MISMATCH: .*The originating member publication changed\.$/);
        return true;
    });
});
