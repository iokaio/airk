// SPDX-License-Identifier: Apache-2.0
// Builds the Workbench editor, release Help, and the standalone uninstall hook.
const esbuild = require('esbuild');
const ts = require('typescript');
const fs = require('node:fs');
const path = require('node:path');
const { runInNewContext } = require('node:vm');

const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
// Native Help can contain meaningful trailing whitespace; encode it in strings.
const JAVASCRIPT_SUPPORTED = Object.freeze({ 'template-literal': false });
const HELP_INPUTS = [
    ...['searchCounts', 'helpSearch', 'helpRoute', 'helpMarkdown', 'nativeHelp', 'errorCatalog', 'errorMessages', 'additionalErrorMessages', 'presentation']
        .map(name => `../ui/src/${name}.ts`),
    ...['helpText', 'helpMarkdownView', 'serviceHelp'].map(name => `../admin/src/${name}.tsx`),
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
            aliases: content.presentation?.search.aliases[id] ?? [], applicability: 'implemented', relatedAirkHelp: [id],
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
    projection: ['src/editorWebview/searchProjection.ts', 'src/savedSourceObservation.ts', 'src/agentFacts.ts', '../ui/src/nameResolver.ts', '../ui/src/presentation.ts', '../ui/src/workbench/search.ts', '../ui/src/workbench/disposition.ts', '../ui/src/workbench/turnTranscript.ts',
        '../ui/src/workbench/turnActivity.ts', '../ui/src/workbench/roleReview.ts', '../ui/src/workbench/composeDraft.ts', '../ui/src/workbench/contextList.ts', '../ui/src/workbench/impactResult.ts', '../ui/src/workbench/recipes.ts',
        '../ui/src/errorCatalog.ts', '../ui/src/errorMessages.ts', '../ui/src/additionalErrorMessages.ts',
        'src/editorWebview/evidenceDesk.ts', 'src/workbench/evidenceReads.ts', 'src/explorerContracts.ts', 'src/explorerEvidenceCore.ts',
        'src/explorerErrors.ts', 'src/evidenceRows.ts', 'src/sourceVerification.ts', 'src/nativeMetadataCodec.js', '../ui/src/nativeMetadataCodec.ts'],
    browser: ['src/editorWebview/editorShell.tsx',
        'src/editorWebview/editorRecords.tsx', '../admin/src/RecordsPage.tsx', '../admin/src/RecordedActivity.tsx',
        '../admin/src/recordReads.ts', '../admin/src/projectScope.ts', '../ui/src/workbench/runActivity.ts', '../ui/src/workbench/records.css', '../ui/src/workbench/recipes.ts', 'src/editorWebview/editorSearch.tsx', 'src/editorWebview/editorConversation.tsx', 'src/editorWebview/editorContext.tsx', 'src/editorWebview/editorEvidence.tsx', 'src/editorWebview/editorImpact.tsx', '../ui/src/workbench/impactResult.ts', 'src/editorWebview/evidencePage.ts', '../admin/src/AgentRecovery.tsx', '../ui/src/workbench/contextList.ts', '../ui/src/workbench/contextPage.ts',
        '../ui/src/workbench/searchPage.ts', '../ui/src/workbench/searchPage.css', '../ui/src/workbench/conversation.ts', '../ui/src/workbench/turnTranscript.ts', '../ui/src/destinations.ts', '../ui/src/workbench-page-titles.json', 'src/scoringPresentation.ts', 'src/agentFacts.ts', '../ui/src/searchCounts.ts', '../ui/src/workbench/shell.ts', '../ui/src/appearance.ts', '../ui/src/workbench/shell.css', '../ui/src/workbench/palette.css', '../ui/src/density.css',
        'src/editorWebview/evidenceDesk.ts', 'src/workbench/evidenceReads.ts', 'src/explorerContracts.ts', 'src/explorerEvidenceCore.ts',
        'src/explorerErrors.ts', 'src/evidenceRows.ts', 'src/sourceVerification.ts', 'src/savedSourceObservation.ts', 'src/nativeMetadataCodec.js', '../ui/src/nativeMetadataCodec.ts',
        '../ui/src/nameResolver.ts', '../ui/src/errorCatalog.ts', '../ui/src/errorMessages.ts', '../ui/src/additionalErrorMessages.ts', '../ui/src/presentation.ts',
        '../ui/src/workbench/search.ts', '../ui/src/workbench/roleSurface.ts', '../contracts-gen/i3.agent-catalog.ts', '../ui/src/workbench/roleReview.ts',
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

function sharedDeclaration(name) {
    const source = path.resolve(root, '../ui/src', name + '.ts');
    const program = ts.createProgram([source], {
        target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.CommonJS, strict: true, types: [],
        declaration: true, emitDeclarationOnly: true, noEmitOnError: true, newLine: ts.NewLineKind.LineFeed,
    });
    let declaration;
    const emitted = program.emit(undefined, (name, text) => {
        if (path.basename(name) === path.basename(source, '.ts') + '.d.ts') declaration = text;
    });
    if (emitted.emitSkipped || !declaration) throw new Error('The shared ' + name + ' declaration could not be generated.');
    return '// SPDX-License-Identifier: Apache-2.0\n// Emitted from packages/ui/src/' + name + '.ts by scripts/build-explorer.cjs.\n' + declaration;
}
const errorCatalogDeclaration = () => sharedDeclaration('errorCatalog');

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
        ['appearanceStyle', 'src/appearance.css', ['src/appearance.css', '../ui/src/workbench/palette.css', '../ui/src/density.css']],
        ['workbenchStyle', '../ui/src/workbench/shell.css', ['../ui/src/workbench/shell.css', '../ui/src/workbench/palette.css', '../ui/src/density.css']],
    ]) {
        const style = await esbuild.build({ ...common, entryPoints: [source], write: false });
        checkInputs(name, style.metafile, inputs);
        appearanceAssets[name] = checkedEditorAsset(style.outputFiles[0].text, false);
    }
    if (read('src/errorCatalog.d.ts').replaceAll('\r\n', '\n') !== errorCatalogDeclaration()) {
        throw new Error('Shared error catalog declaration is stale. Run build-explorer.cjs --write-error-catalog-declaration.');
    }
    const errorSource = '../ui/src/errorCatalog.ts';
    const errors = await esbuild.build({
        ...common, entryPoints: [errorSource], outfile: 'out/errorCatalog.js', write: false,
        platform: 'node', format: 'cjs', target: 'node20', banner: { js: '/* SPDX-License-Identifier: Apache-2.0 */' },
    });
    checkInputs('Error catalog', errors.metafile, [errorSource, '../ui/src/errorMessages.ts', '../ui/src/additionalErrorMessages.ts']);
    fs.writeFileSync(path.join(root, 'out/errorCatalog.js'), errors.outputFiles[0].contents);
    const readinessSource = '../ui/src/setupReadiness.ts';
    if (read('src/setupReadiness.d.ts').replaceAll('\r\n', '\n') !== sharedDeclaration('setupReadiness')) {
        throw new Error('Shared setup readiness declaration is stale. Run build-explorer.cjs --write-setup-readiness-declaration.');
    }
    const readiness = await esbuild.build({ ...common, entryPoints: [readinessSource], outfile: 'out/setupReadiness.js',
        write: false, platform: 'node', format: 'cjs', target: 'node20', banner: { js: '/* SPDX-License-Identifier: Apache-2.0 */' } });
    checkInputs('Setup readiness', readiness.metafile, [readinessSource, '../ui/src/workbench/composeDraft.ts', '../ui/src/indexProgress.ts']);
    fs.writeFileSync(path.join(root, 'out/setupReadiness.js'), readiness.outputFiles[0].contents);
    const agentCatalogSource = 'src/generated/i3.agent-catalog.ts';
    const agentCatalog = await esbuild.build({ ...common, entryPoints: [agentCatalogSource], write: false,
        platform: 'node', format: 'cjs', target: 'node20' });
    checkInputs('Agent catalog', agentCatalog.metafile, [agentCatalogSource]);
    fs.writeFileSync(path.join(root, 'out/agentCatalog.js'), agentCatalog.outputFiles[0].contents);
    const indexProgressSource = '../ui/src/indexProgress.ts';
    const indexProgress = await esbuild.build({ ...common, entryPoints: [indexProgressSource], write: false,
        platform: 'node', format: 'cjs', target: 'node20' });
    checkInputs('Index progress', indexProgress.metafile, [indexProgressSource]);
    fs.writeFileSync(path.join(root, 'out/indexProgress.js'), indexProgress.outputFiles[0].contents);
    const appearanceSource = '../ui/src/appearance.ts';
    const appearance = await esbuild.build({
        ...common, entryPoints: [appearanceSource], write: false, format: 'iife', globalName: 'AirkAppearance',
        platform: 'browser', target: 'es2022',
    });
    checkInputs('Appearance runtime', appearance.metafile, [appearanceSource]);
    appearanceAssets.appearanceScript = checkedEditorAsset(appearance.outputFiles[0].text, false);
    const { appearanceTitleBar } = runInNewContext(appearanceAssets.appearanceScript + '\nAirkAppearance;');
    const escapeText = text => text.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
    function titleElement(tag, attributes, ...children) {
        const attrs = Object.entries(attributes ?? {}).map(([key, value]) =>
            typeof value === 'boolean' ? value ? ' ' + key : '' : ' ' + key + '="' + escapeText(value) + '"').join('');
        return '<' + tag + attrs + '>' + (tag === 'input' ? '' : children.join('') + '</' + tag + '>');
    }
    appearanceAssets.appearanceTitles = Object.fromEntries(['AIRK Workbench', 'AIRK Management', 'AIRK Help']
        .map(title => [title, Object.fromEntries(['dark', 'light'].map(mode =>
            [mode, appearanceTitleBar(titleElement, title, mode)]))]));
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
        platform: 'node', format: 'cjs', target: 'node20', external: ['./releaseInstructions', '../appearanceView'],
        define: { EDITOR_SCRIPT: JSON.stringify(asset('.js')), EDITOR_STYLE: JSON.stringify(asset('.css')) },
        banner: { js: '/* SPDX-License-Identifier: Apache-2.0 */' } });
    checkInputs('Editor host HTML', editorHost.metafile, EDITOR_INPUTS.host);

    const management = await esbuild.build({ ...common, entryPoints: ['src/editorWebview/management.tsx'],
        alias: { preact: path.join(root, 'node_modules/preact') }, write: false, outdir: 'out',
        format: 'iife', globalName: 'EditorManagement', platform: 'browser', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact',
        banner: { js: preactBanner() } });
    checkInputs('Editor Management browser', management.metafile, [
        '../admin/src/AgentProfiles.tsx',
        '../admin/src/projectSpace.ts',
        '../admin/src/projectScope.ts',
        '../admin/src/WorkbenchPresentation.ts',
        '../admin/src/CatalogObservation.tsx',
        '../admin/src/CatalogProjectSettings.tsx',
        '../admin/src/WorkbenchExportControls.tsx',
        '../admin/src/activity.tsx',
        '../admin/src/activityRequests.ts',
        '../admin/src/addFolder.tsx',
        '../admin/src/agents.tsx',
        '../admin/src/api.ts',
        '../admin/src/browserRoutes.ts',
        '../admin/src/catalogChange.tsx',
        '../admin/src/catalogList.tsx',
        '../admin/src/catalogRequests.ts',
        '../admin/src/concurrencyNote.tsx',
        '../admin/src/dataRootDefault.ts',
        '../admin/src/envelope.ts',
        '../admin/src/evidenceExports.ts',
        '../admin/src/folderPicker.tsx',
        '../admin/src/generatedActions.ts',
        '../admin/src/helpText.tsx',
        '../admin/src/indexLibrary.tsx',
        '../admin/src/indexPage.tsx',
        '../admin/src/indexStatus.ts',
        '../admin/src/jobsAndLogs.tsx',
        '../admin/src/localScoring.tsx',
        '../admin/src/logs.tsx',
        '../admin/src/operations.ts',
        '../admin/src/pageParts.tsx',
        '../admin/src/pageVisibility.ts',
        '../admin/src/pilotPane.tsx',
        '../admin/src/preparedMutations.ts',
        '../admin/src/progress.tsx',
        '../admin/src/projectsPage.tsx',
        '../admin/src/recordSettings.tsx',
        '../admin/src/render.tsx',
        '../admin/src/scopeConcurrency.ts',
        '../admin/src/service.tsx',
        '../admin/src/session.ts',
        '../admin/src/settings.tsx',
        '../admin/src/settingsWorkspace.ts',
        '../admin/src/usage.tsx',
        '../admin/src/verificationPlan.tsx',
        '../admin/src/workspaceDefaults.tsx',
        '../contracts-gen/i3.agent-catalog.ts',
        '../ui/src/additionalErrorMessages.ts',
        '../ui/src/browserPilot.ts',
        '../ui/src/destinations.ts', '../ui/src/workbench-page-titles.json',
        '../ui/src/errorCatalog.ts',
        '../ui/src/errorMessages.ts',
        '../ui/src/indexProgress.ts',
        '../ui/src/nameResolver.ts',
        '../ui/src/navigation.ts',
        '../ui/src/nativeSessionLifetime.ts',
        '../ui/src/pilotContract.ts',
        '../ui/src/pilotPresentation.ts',
        '../ui/src/pilotProjection.ts',
        '../ui/src/presentation.ts',
        '../ui/src/resultPresenter.ts',
        '../ui/src/setupReadiness.ts',
        '../ui/src/terms.ts',
        '../ui/src/usagePresentation.ts',
        '../ui/src/workbench/composeDraft.ts',
        '../ui/src/workbench/disposition.ts',
        '../ui/src/workbench/runActivity.ts',
        '../ui/src/workbench/search.ts',
        'src/adminUiContract.ts',
        'src/airkctl/agents/locations.ts',
        'src/editorWebview/management.tsx',
        'src/editorWebview/managementPort.ts',
        'src/explorerErrors.ts',
        'src/explorerStatus.ts',
        'src/indexingCatalog.ts',
        'src/managementStatus.ts',
        'src/management/serviceRequestPage.ts',
        'src/publications.ts',
        'src/savedSourceObservation.ts',
        'src/scoringPresentation.ts',
        'src/serviceLifecycle.ts',
        'src/uiPilotContract.ts',
        /^node_modules\/preact\//,
    ]);
    const managementStyle = await esbuild.build({ ...common, entryPoints: ['../admin/src/management.css'], write: false });
    checkInputs('Management stylesheet', managementStyle.metafile, ['../admin/src/management.css']);
    const managementHost = await esbuild.build({ ...common, entryPoints: ['src/management/webview.ts'], outfile: 'out/management/webview.js',
        platform: 'node', format: 'cjs', target: 'node20',
        external: ['../appearanceView', './contracts'],
        define: {
            MANAGEMENT_PAGE_SCRIPT: JSON.stringify(checkedEditorAsset(management.outputFiles[0].text, true)),
            MANAGEMENT_PAGE_STYLE: JSON.stringify(checkedEditorAsset(managementStyle.outputFiles[0].text, false)),
        },
        banner: { js: '/* SPDX-License-Identifier: Apache-2.0 */' } });
    checkInputs('Editor Management host HTML', managementHost.metafile, ['src/management/webview.ts']);
    const helpCss = await esbuild.build({ ...common, entryPoints: ['../admin/src/help.css'], write: false });
    checkInputs('Help stylesheet', helpCss.metafile, ['../admin/src/help.css', '../ui/src/density.css']);
    const releaseHelp = await esbuild.build({
        ...common, alias: { preact: path.join(root, 'node_modules/preact') },
        entryPoints: ['src/editorWebview/releaseHelp.tsx'], outfile: 'out/workbenchHelpWebview.js',
        define: { AIRK_HELP_STYLE: JSON.stringify(checkedEditorAsset(helpCss.outputFiles[0].text, false)) },
        format: 'iife', platform: 'browser', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact', banner: { js: preactBanner() },
    });
    checkInputs('Workbench Help', releaseHelp.metafile, ['src/editorWebview/releaseHelp.tsx', ...HELP_INPUTS, /^node_modules\/preact\//]);
    const resultPanel = await esbuild.build({
        ...common, alias: { preact: path.join(root, 'node_modules/preact') },
        entryPoints: ['src/editorWebview/resultPanel.tsx'], outfile: 'out/resultPanelWebview.js',
        format: 'iife', platform: 'browser', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact',
        banner: { js: preactBanner() },
    });
    checkInputs('Result panel', resultPanel.metafile, [
        'src/editorWebview/resultPanel.tsx', 'src/management/impact/resultData.ts', 'src/savedSourceObservation.ts', '../ui/src/presentation.ts', '../ui/src/resultPresenter.ts',
        '../ui/src/errorCatalog.ts', '../ui/src/errorMessages.ts', '../ui/src/additionalErrorMessages.ts',
        '../ui/src/workbench/recipes.ts', '../ui/src/workbench/search.ts', '../ui/src/destinations.ts', '../ui/src/workbench-page-titles.json',
        '../ui/src/appearance.ts', /^node_modules\/preact\//,
    ]);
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
    checkInputs, checkedEditorAsset, EDITOR_INPUTS, HELP_INPUTS, errorCatalogDeclaration };
if (require.main === module && process.argv.includes('--write-error-catalog-declaration')) {
    fs.writeFileSync(path.join(root, 'src/errorCatalog.d.ts'), errorCatalogDeclaration());
} else if (require.main === module && process.argv.includes('--write-setup-readiness-declaration')) {
    fs.writeFileSync(path.join(root, 'src/setupReadiness.d.ts'), sharedDeclaration('setupReadiness'));
} else if (require.main === module) {
    build().catch(error => { console.error(error instanceof Error ? error.message : error); process.exitCode = 1; });
}
