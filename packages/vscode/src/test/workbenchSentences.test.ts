// SPDX-License-Identifier: Apache-2.0
// What the Workbench of a VS Code window says when it stops: words for a person, and no term of the program.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import * as ts from 'typescript';

const FOLDER = path.resolve(__dirname, '../../src/workbench');
/** Terms of the program that no sentence for a person uses. */
const INTERNAL = /\b(native|owner|binding|bindings|packet|digest|receipt|authority|WindowScope|scope|publication|identity|identities|originating|canonical|escapes|unqualified|qualified|attachment|relay|frozen|freeze|catalog|roster|consumed|admission|dispatch)\b/i;
/** The review forms, which SCR-05 rebuilds. */
const LATER = ['reviewOperations.ts'];

/** Every fixed text that a file throws as an Error, with its line. */
function thrown(file: string): { line: number; text: string }[] {
    const source = ts.createSourceFile(file, readFileSync(path.join(FOLDER, file), 'utf8'), ts.ScriptTarget.Latest, true);
    const constants = new Map<string, string>(), found: { line: number; text: string }[] = [];
    const visit = (node: ts.Node, act: (node: ts.Node) => void): void => { act(node); node.forEachChild(child => visit(child, act)); };
    visit(source, node => {
        if (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name) && node.initializer && ts.isStringLiteralLike(node.initializer)) constants.set(node.name.text, node.initializer.text);
    });
    visit(source, node => {
        if (!(ts.isNewExpression(node) || ts.isCallExpression(node)) || !/Error$/.test(node.expression.getText(source))) return;
        for (const argument of node.arguments ?? []) {
            if (ts.isObjectLiteralExpression(argument)) continue;
            visit(argument, part => {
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
    const files = readdirSync(FOLDER).filter(file => file.endsWith('.ts') && !file.endsWith('.d.ts') && !LATER.includes(file));
    const sentences = files.flatMap(file => thrown(file).map(row => ({ file, ...row })));
    assert.ok(sentences.length > 100, 'the sentences were found: ' + sentences.length);
    assert.deepEqual(sentences.filter(row => INTERNAL.test(row.text)).map(row => `${row.file}:${row.line} ${row.text}`), []);
});
