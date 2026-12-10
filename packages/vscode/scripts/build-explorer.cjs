// SPDX-License-Identifier: Apache-2.0
// Builds the Workbench editor, release Help, and the standalone uninstall hook.
const esbuild = require('esbuild');
const fs = require('node:fs');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
// Native Help can contain meaningful trailing whitespace; encode it in strings.
const JAVASCRIPT_SUPPORTED = Object.freeze({ 'template-literal': false });
const SHARED_MANAGEMENT_INPUTS = [
    ...['activity.tsx', 'activityRequests.ts', 'agents.tsx', 'api.ts', 'app.tsx', 'bundledHelp.tsx', 'bundledHelpView.tsx', 'helpMarkdownView.tsx', 'helpText.tsx',
        'browserRoutes.ts', 'CatalogObservation.tsx', 'CatalogProjectSettings.tsx', 'catalogRequests.ts', 'concurrencyNote.tsx', 'dataRootDefault.ts', 'envelope.ts', 'folderPicker.tsx', 'generatedActions.ts', 'help.tsx',
        'indexLibrary.tsx', 'indexStatus.ts', 'operations.ts', 'pages.tsx', 'pageVisibility.ts', 'pilotPane.tsx', 'preparedActions.tsx', 'preparedMutations.ts',
        'progress.tsx', 'render.tsx', 'verificationPlan.tsx', 'SearchScreen.tsx', 'scopeConcurrency.ts', 'session.ts', 'usage.tsx',
        'EvidenceToolsScreen.tsx', 'ReviewScreen.tsx', 'StrategiesScreen.tsx', 'browserEvidenceRoutes.ts', 'browserReview.ts',
        'evidenceExports.ts', 'guidedEvidence.ts', 'strategyRunner.ts', 'strategyWorkspace.ts', 'workflowLifetime.ts', 'WorkbenchExportControls.tsx'].map(file => `../admin/src/${file}`),
    ...['browserPilot.ts', 'helpMarkdown.ts', 'helpRoute.ts', 'helpSchema.ts', 'helpSearch.ts', 'searchCounts.ts', 'helpToolPresentation.ts', 'nativeHelp.ts',
        'management.ts', 'nativeMetadataCodec.ts', 'nativeSessionLifetime.ts', 'navigation.ts', 'pilotContract.ts', 'pilotPresentation.ts', 'pilotProjection.ts', 'usagePresentation.ts',
        'evidenceCore.ts', 'review.ts', 'strategies.ts']
        .map(file => `../ui/src/${file}`), '../ui/generated/help-manifest.json', '../ui/src/workbench/disposition.ts',
    // Management and Workbench share the formatter for the native worker-start refusal.
    '../ui/src/workbench/search.ts',
    // Shared Search reuses the existing pure UI budget/validation owner, never a host/session controller.
    'src/workbenchContracts.ts', 'src/sourceVerification.ts', 'src/serviceLifecycle.ts',
    // Credential-free evidence algorithms and inert Plan imports reused by browser adapters.
    'src/explorerEvidenceCore.ts', 'src/explorerSearch.ts', 'src/scoringPresentation.ts', 'src/explorerFacts.ts', 'src/workbenchRender.ts',
    'src/generated/readBudget.ts', 'src/nativeMessageLimits.ts', 'src/explorerReviewCore.ts', 'src/explorerStrategyRunnerCore.ts', 'src/explorerPlanFiles.ts',
];
function preactBanner() {
    const manifest = JSON.parse(read('package.json'));
    const preact = JSON.parse(read('node_modules/preact/package.json'));
    if (preact.name !== 'preact' || preact.version !== manifest.devDependencies.preact || preact.license !== 'MIT') {
        throw new Error('Unexpected Preact identity; expected the pinned MIT devDependency.');
    }
    const license = read('node_modules/preact/LICENSE').trim();
    if (license.includes('*/') || !license.includes('Permission is hereby granted')) { throw new Error('Unexpected Preact license text.'); }
    return `/*! AIRK Workbench webview. Includes Preact ${preact.version} (MIT).\n${license}\n*/`;
}

/** Rust-emitted native Help inputs; source literals are never parsed here. */
function nativeHelpContent(file = path.resolve(root, '../..', 'crates/airk-mcp/src/help/content.json'), expectedVersion = JSON.parse(read('package.json')).version) {
    const content = JSON.parse(fs.readFileSync(file, 'utf8'));
    if (!content || content.schema !== 'airk.help.native-content/1' || content.version !== expectedVersion
        || !Array.isArray(content.topics) || content.topics.length < 20 || !Array.isArray(content.tools)
        || !content.tools.length || !Array.isArray(content.nativeTools) || !content.nativeTools.length || !content.cliCommands || typeof content.cliCommands !== 'object' || Array.isArray(content.cliCommands)
        || !content.helpRequestSchema || typeof content.helpRequestSchema !== 'object' || Array.isArray(content.helpRequestSchema)) {
        throw new Error('Native Help content is missing, malformed or version-mismatched; regenerate it through its Rust owner.');
    }
    const ids = new Set();
    for (const topic of content.topics) {
        if (!topic || !/^[a-z][a-z0-9-]{0,63}$/.test(topic.id) || typeof topic.title !== 'string' || typeof topic.text !== 'string' || ids.has(topic.id)) {
            throw new Error('Native Help contains an invalid or duplicate topic.');
        }
        ids.add(topic.id);
    }
    for (const tool of [...content.tools, ...content.nativeTools]) {
        if (!tool || typeof tool.name !== 'string' || !tool.inputSchema || typeof tool.inputSchema !== 'object' || Array.isArray(tool.inputSchema)) throw new Error('Native Help contains an invalid complete tool schema.');
    }
    return content;
}
function engineGuides(content = nativeHelpContent()) {
    return content.topics.map(({ id, title, text }) => {
        const workbench = id.startsWith('workbench-') && id !== 'workbench-what';
        return { id: workbench ? id : `engine.${id}`, title: workbench ? title : `Engine: ${title}`, area: workbench ? 'guidance' : 'engine',
            aliases: [id, ...id.split('-')], applicability: 'implemented', relatedAirkHelp: [id],
            source: 'crates/airk-mcp/src/help/content.json', body: `# ${title}\n\n${text}` };
    });
}
function sharedHelpManifest(catalog, content = nativeHelpContent()) {
    if (catalog.extensionVersion !== content.version) throw new Error('Shared Help product and extension versions differ.');
    return { schema: 'airk.help.manifest/1', catalogVersion: catalog.catalogVersion,
        productVersion: content.version, extensionVersion: catalog.extensionVersion, channel: null,
        topics: catalog.topics, cliCommands: content.cliCommands, helpRequestSchema: content.helpRequestSchema,
        tools: content.tools, nativeTools: content.nativeTools, native: content };
}

function helpCatalog(native = nativeHelpContent()) {
    return { catalogVersion: 1, extensionVersion: native.version, topics: engineGuides(native) };
}

const EDITOR_INPUTS = {
    instructions: ['../ui/src/workbench/instructions.ts', '../ui/src/helpMarkdown.ts', '../ui/generated/help-manifest.json'],
    projection: ['src/editorWebview/searchProjection.ts', '../ui/src/workbench/search.ts', '../ui/src/workbench/disposition.ts', '../ui/src/workbench/turnTranscript.ts',
        '../ui/src/workbench/turnActivity.ts', '../ui/src/workbench/roleReview.ts', '../ui/src/workbench/composeDraft.ts'],
    browser: ['src/editorWebview/editorShell.tsx', 'src/scoringPresentation.ts', '../ui/src/searchCounts.ts', '../ui/src/workbench/shell.ts', '../ui/src/workbench/shell.css', '../ui/src/workbench/palette.css',
        '../ui/src/workbench/search.ts', '../ui/src/workbench/roleSurface.ts', '../ui/src/workbench/roleReview.ts',
        '../ui/src/workbench/composeDraft.ts', '../ui/src/workbench/projectTree.ts', 'src/editorWebview/editorReviews.tsx',
        ...['reviewHost','disposition','dispositionScreen','caseReview','caseScreen','turnActivity','runReview','runEvidenceScreen','editorialReview','editorialScreen','digestText']
            .map(name=>'../ui/src/workbench/'+name+'.ts'), /^node_modules\/preact\//],
    host: ['src/workbench/webview.ts'],
};
const EDITOR_HOST_MARKERS = ['class ServiceClient','class NativeControlTransport','class NativeSession','class IntentJournal',
    'class PrivateIntentStore','function probeMcp','class ServiceConsoleController','class RuntimeHost'];
function checkedEditorAsset(text, script) {
    if (/<\/(?:script|style)/i.test(text) || /\brequire\s*\(/.test(text) || EDITOR_HOST_MARKERS.some(marker => text.includes(marker)))
        throw Error('Editor inline asset contains a closing tag, host code or runtime import.');
    if (script && !text.startsWith(preactBanner())) throw Error('Editor script is missing the pinned Preact license.');
    return text;
}
function checkInputs(name, metafile, allowed) {
    for (const input of Object.keys(metafile.inputs)) {
        const normalized = input.replaceAll('\\', '/');
        if (!allowed.some(rule => typeof rule === 'string' ? normalized === rule : rule.test(normalized))) {
            throw new Error(`${name} bundle input outside the allowlist: ${normalized}`);
        }
    }
}

async function build() {
    const native = nativeHelpContent();
    const catalog = helpCatalog(native);
    const shared = sharedHelpManifest(catalog, native);
    const sharedBytes = JSON.stringify(shared, null, 2) + '\n';
    const sharedFile = path.resolve(root, '../ui/generated/help-manifest.json');
    if (process.argv.includes('--write-help-manifest')) {
        fs.mkdirSync(path.dirname(sharedFile), { recursive: true }); fs.writeFileSync(sharedFile, sharedBytes); return;
    }
    if (!fs.existsSync(sharedFile) || fs.readFileSync(sharedFile, 'utf8') !== sharedBytes) throw new Error('Shared Help manifest is stale or missing; run node scripts/build-explorer.cjs --write-help-manifest and review the generated bytes.');
    const common = { absWorkingDir: root, bundle: true, metafile: true, sourcemap: false, legalComments: 'none', logLevel: 'warning', charset: 'utf8',
        supported: JAVASCRIPT_SUPPORTED,
        plugins: [] };
    const appearanceAssets = {};
    for (const [name, source, inputs] of [
        ['appearanceStyle', 'src/appearance.css', ['src/appearance.css', '../ui/src/workbench/palette.css']],
        ['workbenchStyle', '../ui/src/workbench/shell.css', ['../ui/src/workbench/shell.css', '../ui/src/workbench/palette.css']],
    ]) {
        const style = await esbuild.build({ ...common, entryPoints: [source], write: false });
        checkInputs(name, style.metafile, inputs);
        appearanceAssets[name] = checkedEditorAsset(style.outputFiles[0].text, false);
    }
    fs.writeFileSync(path.join(root, 'out/appearanceAssets.js'),
        `// SPDX-License-Identifier: Apache-2.0\nmodule.exports = ${JSON.stringify(appearanceAssets)};\n`);
    const instructions = await esbuild.build({ ...common, entryPoints: ['../ui/src/workbench/instructions.ts'], outfile: 'out/workbench/releaseInstructions.js',
        format: 'cjs', platform: 'node', target: 'node20', banner: { js: '/* SPDX-License-Identifier: Apache-2.0 */' } });
    checkInputs('Release instructions', instructions.metafile, EDITOR_INPUTS.instructions);
    const projection = await esbuild.build({ ...common, entryPoints: ['src/editorWebview/searchProjection.ts'], outfile: 'out/workbench/searchProjection.js',
        format: 'cjs', platform: 'node', target: 'node20', banner: { js: '/* SPDX-License-Identifier: Apache-2.0 */' } });
    checkInputs('Editor search projection', projection.metafile, EDITOR_INPUTS.projection);
    const editor = await esbuild.build({ ...common, entryPoints: ['src/editorWebview/editorShell.tsx'],
        alias: { preact: path.join(root, 'node_modules/preact') }, write: false, outdir: 'out',
        format: 'iife', globalName: 'EditorWorkbench', platform: 'browser', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact',
        banner: { js: preactBanner() } });
    checkInputs('Editor browser', editor.metafile, EDITOR_INPUTS.browser);
    const asset = extension => checkedEditorAsset(editor.outputFiles.find(file => file.path.endsWith(extension)).text, extension === '.js');
    const editorHost = await esbuild.build({ ...common, entryPoints: ['src/workbench/webview.ts'], outfile: 'out/workbench/webview.js',
        platform: 'node', format: 'cjs', target: 'node20', external: ['./releaseInstructions', './evidenceWebview', '../appearanceView'],
        define: { EDITOR_SCRIPT: JSON.stringify(asset('.js')), EDITOR_STYLE: JSON.stringify(asset('.css')) },
        banner: { js: '/* SPDX-License-Identifier: Apache-2.0 */' } });
    checkInputs('Editor host HTML', editorHost.metafile, EDITOR_INPUTS.host);
    const releaseHelp = await esbuild.build({
        ...common, alias: { preact: path.join(root, 'node_modules/preact') },
        entryPoints: ['src/editorWebview/releaseHelp.tsx'], outfile: 'out/workbenchHelpWebview.js',
        format: 'iife', platform: 'browser', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact', banner: { js: preactBanner() },
    });
    checkInputs('Workbench Help', releaseHelp.metafile, ['src/editorWebview/releaseHelp.tsx', ...SHARED_MANAGEMENT_INPUTS,
        '../admin/src/serviceHelp.tsx', /^node_modules\/preact\//]);
    // This process must survive removal of the extension: bundle the hook alone.
    // It removes only editor-owned storage and imports Node built-ins only (plan §8.5).
    const uninstall = await esbuild.build({
        absWorkingDir: root, bundle: true, metafile: true, sourcemap: false, legalComments: 'none', logLevel: 'warning',
        entryPoints: ['src/uninstallHook.ts'], outfile: 'out/uninstallHook.js', format: 'cjs', platform: 'node', target: 'node20', mainFields: ['module', 'main'],
        banner: { js: `/*! AIRK uninstall hook ${catalog.extensionVersion}: removes editor-owned storage only. No third-party code. */` },
    });
    checkInputs('Uninstall', uninstall.metafile, ['src/uninstallHook.ts']);
    fs.writeFileSync(path.join(root, 'out/help-manifest.json'), sharedBytes);
}

module.exports = { helpCatalog, engineGuides, nativeHelpContent, sharedHelpManifest, JAVASCRIPT_SUPPORTED,
    checkInputs, checkedEditorAsset, EDITOR_INPUTS, SHARED_MANAGEMENT_INPUTS };
if (require.main === module) {
    build().catch(error => { console.error(error instanceof Error ? error.message : error); process.exitCode = 1; });
}
