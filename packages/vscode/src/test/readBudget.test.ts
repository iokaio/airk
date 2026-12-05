// SPDX-License-Identifier: Apache-2.0
// Core emits both runtime values and semantic cases; this consumer adds no native DTO mirror.
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import * as ts from 'typescript';
import { READ_OPERATION_DEADLINE_MS, READ_TRANSPORT_OVERHEAD_MS, READ_TRANSPORT_DEADLINE_MS } from '../generated/readBudget';

test('delivery overhead does not increase the original read operation budget', () => {
    assert.equal(READ_OPERATION_DEADLINE_MS, 120000);
    assert.equal(READ_TRANSPORT_OVERHEAD_MS, 5000);
    assert.equal(READ_TRANSPORT_DEADLINE_MS, 125000);
    assert.equal(READ_TRANSPORT_DEADLINE_MS, READ_OPERATION_DEADLINE_MS + READ_TRANSPORT_OVERHEAD_MS);
});

test('the generated runtime budget module contains only the declared literal data exports', () => {
    const file = path.resolve(__dirname, '../../src/generated/readBudget.ts');
    const tree = ts.createSourceFile(file, fs.readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true);
    const names: string[] = [];
    for (const statement of tree.statements) {
        assert.ok(ts.isVariableStatement(statement), 'no imports, functions or startup statements');
        for (const declaration of statement.declarationList.declarations) {
            assert.ok(ts.isIdentifier(declaration.name)); names.push(declaration.name.text);
            let value = declaration.initializer; if (value && ts.isAsExpression(value)) value = value.expression;
            assert.ok(value && (ts.isNumericLiteral(value) || ts.isObjectLiteralExpression(value)), 'literal data only');
            if (ts.isObjectLiteralExpression(value)) for (const property of value.properties) {
                assert.ok(ts.isPropertyAssignment(property) && ts.isNumericLiteral(property.initializer));
            }
        }
    }
    assert.deepEqual(names.sort(), ['READ_OPERATION_DEADLINE_MS', 'READ_TRANSPORT_DEADLINE_MS', 'READ_TRANSPORT_OVERHEAD_MS'].sort());
});
