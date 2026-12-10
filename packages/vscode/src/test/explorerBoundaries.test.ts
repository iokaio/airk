// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import * as ts from 'typescript';
import {build as bundle} from 'esbuild';

// Verify the editor host, bundle, and native process boundaries from source.
const source = path.resolve(__dirname, '..', '..', 'src');
const compiled = path.resolve(__dirname, '..');
const HOST_MARKERS = ['class ServiceClient', 'class NativeControlTransport', 'class NativeSession', 'class IntentJournal', 'class PrivateIntentStore', 'function probeMcp', 'class ServiceConsoleController', 'class RuntimeHost'];

function sources(directory: string): string[] {
    if (!fs.existsSync(directory)) { return []; }
    return fs.readdirSync(directory, { withFileTypes: true }).flatMap(entry => {
        const file = path.join(directory, entry.name);
        return entry.isDirectory() ? sources(file) : /\.tsx?$/.test(entry.name) ? [file] : [];
    });
}
function imports(file: string): string[] {
    return ts.preProcessFile(fs.readFileSync(file, 'utf8'), true, true).importedFiles.map(entry => entry.fileName);
}
/** Source-relative target of a relative import, without extension, using forward slashes. */
function target(from: string, specifier: string): string {
    return path.relative(source, path.resolve(path.dirname(from), specifier)).replaceAll('\\', '/').replace(/\.(tsx?|js)$/, '');
}
const relative = (specifier: string) => specifier.startsWith('./') || specifier.startsWith('../');
const within = (from: string, specifier: string, directory: string) => relative(specifier) && target(from, specifier).startsWith(directory + '/');
function typeOnly(from: string, specifier: string): boolean {
    const tree = ts.createSourceFile(from, fs.readFileSync(from, 'utf8'), ts.ScriptTarget.Latest, true);
    return tree.statements.some(statement => ts.isImportDeclaration(statement) && ts.isStringLiteral(statement.moduleSpecifier)
        && statement.moduleSpecifier.text === specifier && statement.importClause?.isTypeOnly === true);
}

test('the standalone uninstall hook bundles only itself and Node built-ins (plan §8.5)',async()=>{
    const result=await bundle({absWorkingDir:path.dirname(source),entryPoints:['src/uninstallHook.ts'],bundle:true,write:false,metafile:true,
        platform:'node',format:'cjs',target:'node20',mainFields:['module','main'],logLevel:'silent'});
    const inputs=Object.keys(result.metafile!.inputs).map(name=>name.replaceAll('\\','/'));
    assert.deepEqual(inputs,['src/uninstallHook.ts'],'the hook removes editor-owned storage only; no native runner, agent or service module');
});

test('all editor bundle inputs and inline assets refuse host dependencies', () => {
    const build = require(path.join(path.dirname(source),'scripts','build-explorer.cjs'));
    for (const allowed of Object.values(build.EDITOR_INPUTS)) {
        for (const input of ['src/workbench/panel.ts','src/airkctl/session.ts','src/serviceExtension.ts']) {
            assert.throws(()=>build.checkInputs('editor',{inputs:{[input]:{}}},allowed), /outside the allowlist/);
        }
    }
    for (const text of ['</ScRiPt>', '</style ', 'require ("vscode")', ...HOST_MARKERS]) {
        assert.throws(()=>build.checkedEditorAsset(text,false), /closing tag, host code or runtime import/);
    }
    assert.throws(()=>build.checkedEditorAsset('document.title;',true),/Preact license/);
});

test('the shared Indexing contract adds no host/browser dependencies to the uninstall worker',()=>{
    const file=path.join(source,'indexingCatalog.ts');
    assert.deepEqual(imports(file),[],'inert validators must not acquire Node, editor, controller or browser imports');
    const tree=ts.createSourceFile(file,fs.readFileSync(file,'utf8'),ts.ScriptTarget.Latest,true);
    for(const statement of tree.statements){
        assert.ok(ts.isInterfaceDeclaration(statement)||ts.isTypeAliasDeclaration(statement)||ts.isFunctionDeclaration(statement)||ts.isVariableStatement(statement),
            'shared contract contains only declarations, constants and inert function bodies');
        if(ts.isVariableStatement(statement))for(const declaration of statement.declarationList.declarations){
            const initializer=declaration.initializer;
            assert.ok(!initializer||ts.isNumericLiteral(initializer)||ts.isStringLiteral(initializer)||ts.isBinaryExpression(initializer)||ts.isAsExpression(initializer),
                'contract constants cannot perform startup work');
        }
    }
});

test('the standalone uninstall bundle retains no Indexing controller, Preact or browser implementation', {skip:!fs.existsSync(path.join(compiled,'uninstallHook.js'))},()=>{
    const text=fs.readFileSync(path.join(compiled,'uninstallHook.js'),'utf8');
    assert.doesNotMatch(text,/\bclass\s+IndexingCatalogController\b|src\/explorerWebview\//);
    assert.doesNotMatch(text,/\bclass\s+WindowScopeSelection\b|src\/scopeSelection\.ts/);
    assert.doesNotMatch(text,/\bclass\s+EvidenceClient\b|src\/explorerEvidence\.ts|src\/explorerErrors\.ts|src\/nativeMetadata\.ts/);
    assert.doesNotMatch(text,/\brequire\s*\(\s*["'](?:preact(?:\/[^"']*)?|vscode)["']/);
    assert.doesNotMatch(text,/\b(?:window|document)\.(?:addEventListener|createElement|querySelector|body)\b/);
});

test('native read retry validators retain a pure shared dependency boundary',()=>{
    const file=path.join(source,'readRetry.ts');
    // Rust I2 owns caller binding/selection types; this import emits no runtime dependency.
    assert.deepEqual(imports(file),['./generated/readBudget','node:util','./generated/i2']);
    assert.equal(typeOnly(file,'./generated/i2'),true);
    assert.ok(imports(path.join(source,'explorerEvidence.ts')).includes('./readRetry'));
    const tree=ts.createSourceFile(file,fs.readFileSync(file,'utf8'),ts.ScriptTarget.Latest,true);
    for(const statement of tree.statements)assert.ok(ts.isImportDeclaration(statement)||ts.isFunctionDeclaration(statement),
        'shared retry validators perform no startup work');
});

test('the shared pilot presenter has no browser, native or Preact runtime dependency', () => {
    const presenter = path.resolve(source, '../../ui/src/pilotPresentation.ts');
    assert.deepEqual(imports(presenter), ['./pilotContract', './pilotProjection']);
    assert.equal(typeOnly(presenter, './pilotContract'), true);
    const projector = path.resolve(source, '../../ui/src/pilotProjection.ts');
    assert.deepEqual(imports(projector), ['./pilotContract']);
    assert.equal(typeOnly(projector, './pilotContract'), true);
    const forbidden = new Set(['window', 'document', 'fetch', 'require', 'dangerouslySetInnerHTML', 'innerHTML']);
    for (const file of [presenter, projector]) {
        const tree = ts.createSourceFile(file, fs.readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true);
        const visit = (node: ts.Node): void => {
            // Native payload properties such as response.document are data, not DOM globals.
            const property = node.parent !== undefined && ts.isPropertyAccessExpression(node.parent) && node.parent.name === node;
            if (ts.isIdentifier(node) && !property) assert.ok(!forbidden.has(node.text), node.text);
            ts.forEachChild(node, visit);
        };
        visit(tree);
    }
});

test('Host modules load bundles by path, never by importing bundle sources', () => {
    const host = fs.readdirSync(source).filter(name => name.endsWith('.ts')).map(name => path.join(source, name));
    for (const file of host) {
        for (const specifier of imports(file)) {
            assert.ok(!within(file, specifier, 'editorWebview'),
                `${path.relative(source, file)} imports bundle source ${specifier}`);
        }
    }
});

// Process starts (split plan §4.4 "one spawning module"): AIRK commands use
// src/airkctl/. Each production process start is listed with its purpose.
const PROCESS_STARTS: Record<string,string> = {
    'airkctl/runner.ts#spawnBounded:spawn': 'verified airk one-shots, and the platform verification tools run before the first airk execution (Windows PowerShell for Authenticode and ACLs, macOS codesign)',
    'airkctl/session.ts#launchSession:spawn': 'the one per-window `airk session --owner-watch` child',
    'uninstallHook.ts#ownedWindowsProfile:execFile': 'standalone lifecycle reads the resolved editor profile owner with Windows PowerShell',
    'workbenchSpike/view.ts#WorkbenchSpikeHost.constructor:spawn': 'Phase 0 spike, not wired into activation',
    // Not constructed by the split composition root; they leave with the Explorer
    // management and Assistance untangling (follow-up of split Phase 6).
    'serviceClient.ts#NativeControlTransport.constructor:spawn': 'unreachable at run time: legacy per-client console transport',
    'privateDirectory.ts#run:execFile': 'unreachable at run time: ACL tool of the retired window-hosted Assistance pipe',
};
const CHILD_PROCESS = new Set(['spawn', 'spawnSync', 'exec', 'execSync', 'execFile', 'execFileSync', 'fork']);
function processStarts(): string[] {
    const sites: string[] = [];
    for (const file of sources(source).filter(name => !path.relative(source, name).startsWith('test' + path.sep))) {
        const tree = ts.createSourceFile(file, fs.readFileSync(file, 'utf8'), ts.ScriptTarget.Latest, true, file.endsWith('.tsx') ? ts.ScriptKind.TSX : ts.ScriptKind.TS);
        const name = path.relative(source, file).split(path.sep).join('/');
        const named = new Map<string, string>(), namespaces = new Set<string>();
        for (const statement of tree.statements) {
            if (!ts.isImportDeclaration(statement) || !statement.importClause || !ts.isStringLiteral(statement.moduleSpecifier)) { continue; }
            const specifier = statement.moduleSpecifier.text, bindings = statement.importClause.namedBindings;
            const startsProcesses = specifier === 'node:child_process' || specifier === 'child_process';
            if (startsProcesses && bindings && ts.isNamespaceImport(bindings)) { namespaces.add(bindings.name.text); }
            if (bindings && ts.isNamedImports(bindings)) {
                for (const element of bindings.elements) {
                    const original = (element.propertyName ?? element.name).text;
                    if (startsProcesses && CHILD_PROCESS.has(original) || specifier === './native' && ['runText', 'runSystemText'].includes(original)) { named.set(element.name.text, original); }
                }
            }
        }
        if (name === 'native.ts') { named.set('runText', 'runText'); named.set('runSystemText', 'runSystemText'); }
        const owner = (node: ts.Node) => {
            const names: string[] = [];
            for (let current = node.parent; current; current = current.parent) {
                if ((ts.isFunctionDeclaration(current) || ts.isMethodDeclaration(current)) && current.name) { names.unshift(current.name.getText()); }
                else if (ts.isConstructorDeclaration(current)) { names.unshift('constructor'); }
                else if (ts.isVariableDeclaration(current) && ts.isIdentifier(current.name) && current.initializer && (ts.isArrowFunction(current.initializer) || ts.isFunctionExpression(current.initializer))) { names.unshift(current.name.text); }
                else if (ts.isClassDeclaration(current) && current.name) { names.unshift(current.name.text); }
            }
            return names.join('.') || '<module>';
        };
        const visit = (node: ts.Node): void => {
            if (ts.isCallExpression(node)) {
                const callee = node.expression;
                const started = ts.isIdentifier(callee) ? named.get(callee.text)
                    : ts.isPropertyAccessExpression(callee) && ts.isIdentifier(callee.expression) && namespaces.has(callee.expression.text) && CHILD_PROCESS.has(callee.name.text) ? callee.name.text
                        : ts.isPropertyAccessExpression(callee) && callee.name.text === 'createTerminal' ? 'createTerminal' : undefined;
                if (started) { sites.push(`${name}#${owner(node)}:${started}`); }
            }
            ts.forEachChild(node, visit);
        };
        visit(tree);
    }
    return sites.sort();
}

test('production TypeScript starts processes only at the reviewed one-process sites', () => {
    const sites = processStarts();
    assert.ok(sites.length > 0, 'zero observed sites means the scan selected nothing');
    assert.deepEqual(sites, Object.keys(PROCESS_STARTS).sort(), 'a new process start needs review: route AIRK commands through the window session');
});

test('the composition root and the airkctl facade open no network transport and read no service credential', () => {
    const files = [path.join(source, 'serviceExtension.ts'), ...sources(path.join(source, 'airkctl'))];
    assert.ok(files.length >= 10, 'zero or few selected files is a failure');
    for (const file of files) {
        const text = fs.readFileSync(file, 'utf8');
        for (const specifier of imports(file)) {
            assert.ok(!/^(?:node:)?(?:net|tls|http|https|http2)$/.test(specifier), `${path.relative(source, file)} imports ${specifier}`);
        }
        assert.doesNotMatch(text, /\\\\\.\\pipe|127\.0\.0\.1:\d|http-1[\\/]|issuer\.pem|ca\.pem|AIRK_MCP_TOKEN_[0-9A-F]/, path.relative(source, file));
    }
});
