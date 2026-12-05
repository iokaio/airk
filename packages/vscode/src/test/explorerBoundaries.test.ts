// SPDX-License-Identifier: Apache-2.0
import assert from 'node:assert/strict';
import * as fs from 'node:fs';
import * as path from 'node:path';
import test from 'node:test';
import * as ts from 'typescript';
import {build as bundle} from 'esbuild';

// Import boundaries for the AIRK Explorer. The repository has no linter, so this
// test reads the TypeScript sources directly (out/test → ../../src).
const source = path.resolve(__dirname, '..', '..', 'src');
const compiled = path.resolve(__dirname, '..');
const CONTRACTS = new Set(['adminUiContract', 'explorerContracts', 'uiPilotContract', 'explorerRoutes', 'explorerFeatures', 'explorerErrors', 'explorerStatus', 'explorerStrategies', 'explorerStrategyDrafts', 'explorerStrategyPlanner', 'explorerDrafts', 'indexingCatalog', 'indexingSplit', 'agentFacts', 'publications']);
const WEBVIEW_PACKAGES = new Set(['preact', 'preact/hooks', 'preact/jsx-runtime', 'airk-explorer-help']);
const ASSISTANCE_BUILTINS = new Set(['node:crypto', 'node:fs', 'node:fs/promises', 'node:net', 'node:os', 'node:path', 'node:process', 'node:readline']);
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
const contract = (from: string, specifier: string) => relative(specifier) && CONTRACTS.has(target(from, specifier));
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

test('shared guided management bundles complete pure evidence workflows while refusing host controllers',async()=>{
    const root=path.dirname(source);
    const build=require(path.join(root,'scripts','build-explorer.cjs')) as {
        checkInputs(name:string,metafile:{inputs:Record<string,unknown>},allowed:(string|RegExp)[]):void;
        CONTRACTS:string[];SHARED_MANAGEMENT_INPUTS:string[];
        sharedAdminStylePlugin():import('esbuild').Plugin;
    };
    const help=fs.readFileSync(path.resolve(root,'../ui/generated/help-manifest.json'),'utf8');
    const result=await bundle({absWorkingDir:root,entryPoints:['src/explorerWebview/main.tsx'],bundle:true,write:false,
        metafile:true,outdir:'out',platform:'browser',format:'iife',target:'es2022',jsx:'automatic',jsxImportSource:'preact',
        alias:{preact:path.join(root,'node_modules/preact')},plugins:[build.sharedAdminStylePlugin(),{
            name:'retained-help-manifest',setup(plugin){
                plugin.onResolve({filter:/^airk-explorer-help$/},()=>({path:'catalog',namespace:'airk-explorer-help'}));
                plugin.onLoad({filter:/.*/,namespace:'airk-explorer-help'},()=>({contents:help,loader:'json'}));
            },
        }],logLevel:'silent'});
    const allowed=[/^src\/explorerWebview\//,...build.CONTRACTS,...build.SHARED_MANAGEMENT_INPUTS,
        /^node_modules\/preact\//,/^airk-explorer-help:/,/^airk-shared-admin-css:/];
    build.checkInputs('guided-management regression',result.metafile!,allowed);
    const inputs=Object.keys(result.metafile!.inputs);
    for(const required of ['../admin/src/EvidenceToolsScreen.tsx','../admin/src/ReviewScreen.tsx','../admin/src/StrategiesScreen.tsx',
        'src/generated/readBudget.ts','src/explorerFacts.ts','src/explorerReviewCore.ts','src/explorerStrategyRunnerCore.ts','src/explorerPlanFiles.ts'])assert.ok(inputs.includes(required),required);
    for(const forbidden of ['src/explorerEvidence.ts','src/serviceClient.ts','src/nativeSession.ts','src/intentJournal.ts']){
        assert.ok(!inputs.includes(forbidden),forbidden);
        assert.throws(()=>build.checkInputs('injected host controller',{inputs:{[forbidden]:{}}},allowed),/outside the allowlist/);
    }
    for(const output of result.outputFiles??[])for(const marker of HOST_MARKERS)assert.ok(!output.text.includes(marker),marker);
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

test('Explorer contract modules depend only on other contract modules', () => {
    for (const name of CONTRACTS) {
        const file = path.join(source, name + '.ts');
        if (!fs.existsSync(file)) { continue; }
        for (const specifier of imports(file)) {
            const generated = name === 'uiPilotContract' && specifier === './generated/i2' && typeOnly(file, specifier);
            assert.ok(contract(file, specifier) || generated, `${name} imports ${specifier}; contracts must stay free of Node, vscode and host modules`);
        }
    }
});

test('bundle and source audits retain the same exact pure contracts including the error registry',()=>{
    const build=fs.readFileSync(path.resolve(source,'..','scripts','build-explorer.cjs'),'utf8');
    const declaration=/const CONTRACTS = \[([^\]]+)\];/.exec(build)?.[1];
    assert.ok(declaration,'bundle has an explicit contract list');
    const bundled=[...declaration.matchAll(/'src\/([A-Za-z]+)\.ts'/g)].map(match=>match[1]).sort();
    assert.deepEqual(bundled,[...CONTRACTS].sort());
    const file=path.join(source,'explorerErrors.ts');
    assert.deepEqual(imports(file),[],'the error registry has no host, browser or Node imports');
    const tree=ts.createSourceFile(file,fs.readFileSync(file,'utf8'),ts.ScriptTarget.Latest,true);
    for(const statement of tree.statements){
        assert.ok(ts.isTypeAliasDeclaration(statement)||ts.isInterfaceDeclaration(statement)||ts.isFunctionDeclaration(statement)||ts.isVariableStatement(statement),
            'the error registry contains only types, constants and inert function bodies');
        if(ts.isVariableStatement(statement))for(const declaration of statement.declarationList.declarations){
            const initializer=declaration.initializer;
            assert.ok(initializer&&ts.isSatisfiesExpression(initializer)&&ts.isAsExpression(initializer.expression)
                &&ts.isObjectLiteralExpression(initializer.expression.expression),'the top-level error registry is a literal constant');
        }
    }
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

/** The approved manual setup DTO import carries no runtime code or write authority. */
function manualDtoImportAllowed(from: string, specifier: string, isTypeImport: boolean): boolean {
    return path.resolve(from) === path.join(source, 'explorerWebview', 'agents.tsx')
        && specifier === '../generated/i2' && isTypeImport;
}

test('manual setup admits only its exact generated native DTO type import', () => {
    const view = path.join(source, 'explorerWebview', 'agents.tsx');
    assert.equal(manualDtoImportAllowed(view, '../generated/i2', true), true);
    for (const [file, specifier, typeOnly] of [
        [view, '../generated/i2', false],
        [view, '../airkctl/session', true],
        [view, '../generated/i3', true],
        [path.join(source, 'explorerWebview', 'api.ts'), '../generated/i2', true],
    ] as const) assert.equal(manualDtoImportAllowed(file, specifier, typeOnly), false, `${file}: ${specifier}`);
});

test('Explorer webview sources import only Preact, their own files and contracts', () => {
    const files = sources(path.join(source, 'explorerWebview'));
    assert.ok(files.length > 0, 'webview sources are present');
    for (const file of files) {
        for (const specifier of imports(file)) {
            // The approved native management consumer reuses the one Admin
            // presentation and its credential-free native lifetime facade.
            // This exception belongs only to that named consumer, never to
            // arbitrary editor views or any Node/host implementation.
            const management = (path.basename(file) === 'adminLinks.tsx' && target(file, specifier) === '../../ui/src/management' && typeOnly(file, specifier)) || path.basename(file) === 'sharedManagement.tsx' && (
                ['../../ui/src/management', '../../ui/src/nativeSessionLifetime', '../../admin/src/session', '../../admin/src/envelope'].includes(target(file, specifier))
                || target(file, specifier) === '../../ui/src/apiPort' && typeOnly(file, specifier)
                || specifier === 'airk-shared-admin-css');
            const shared = target(file, specifier) === '../../ui/src/pilotPresentation'
                || target(file, specifier) === '../../ui/src/helpSearch'
                || ['help.tsx', 'search.tsx'].includes(path.basename(file)) && target(file, specifier) === '../../ui/src/searchCounts'
                || target(file, specifier) === '../../ui/src/helpRoute'
                || target(file, specifier) === '../../ui/src/helpMarkdown'
                || target(file, specifier) === '../../ui/src/helpToolPresentation'
                || target(file, specifier) === '../../ui/src/navigation'
                || target(file, specifier) === '../../ui/generated/help-manifest.json' && typeOnly(file, specifier)
                || target(file, specifier) === '../../ui/src/pilotContract' && typeOnly(file, specifier);
            const allowed = WEBVIEW_PACKAGES.has(specifier) || within(file, specifier, 'explorerWebview') || contract(file, specifier) || shared || management
                || manualDtoImportAllowed(file, specifier, typeOnly(file, specifier));
            assert.ok(allowed, `${path.relative(source, file)} imports ${specifier}`);
        }
    }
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

test('Explorer Assistance sources never reach host, service or retrieval modules', () => {
    for (const file of sources(path.join(source, 'explorerAssistance'))) {
        for (const specifier of imports(file)) {
            const allowed = ASSISTANCE_BUILTINS.has(specifier) || specifier === 'airk-explorer-help' || within(file, specifier, 'explorerAssistance') || contract(file, specifier);
            assert.ok(allowed, `${path.relative(source, file)} imports ${specifier}; Assistance may not call vscode, the service or retrieval`);
        }
    }
});

test('Host modules load bundles by path, never by importing bundle sources', () => {
    const host = fs.readdirSync(source).filter(name => name.endsWith('.ts')).map(name => path.join(source, name));
    for (const file of host) {
        for (const specifier of imports(file)) {
            assert.ok(!within(file, specifier, 'explorerWebview') && !within(file, specifier, 'explorerAssistance'),
                `${path.relative(source, file)} imports bundle source ${specifier}`);
        }
    }
});

test('Built Explorer bundles contain no host implementation copies', { skip: !fs.existsSync(path.join(compiled, 'explorerWebview.js')) }, () => {
    for (const name of ['explorerWebview.js', 'explorerAssistance.js']) {
        const file = path.join(compiled, name);
        if (!fs.existsSync(file)) { continue; }
        const text = fs.readFileSync(file, 'utf8');
        for (const marker of HOST_MARKERS) { assert.ok(!text.includes(marker), `${name} contains ${marker}`); }
        assert.doesNotMatch(text, /\brequire\s*\(\s*["']vscode["']/, `${name} loads the VS Code API`);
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
