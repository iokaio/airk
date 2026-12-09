// SPDX-License-Identifier: Apache-2.0
// Bundles the AIRK Explorer webview and Assistance server into flat out/ files. Host modules stay
// tsc-compiled CommonJS; bundles may only contain allowlisted inputs so host
// classes (service clients, journals, MCP sessions) never ship a second copy.
const esbuild = require('esbuild');
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');

const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
// Native Help can contain meaningful trailing whitespace; encode it in strings.
const JAVASCRIPT_SUPPORTED = Object.freeze({ 'template-literal': false });
// Pure contract modules shared by the host, the webview and the Assistance server.
const CONTRACTS = ['src/adminUiContract.ts', 'src/management/serviceRequestPage.ts', 'src/explorerContracts.ts', 'src/uiPilotContract.ts', 'src/explorerRoutes.ts', 'src/explorerFeatures.ts', 'src/explorerErrors.ts', 'src/explorerStatus.ts', 'src/explorerStrategies.ts', 'src/explorerStrategyDrafts.ts', 'src/explorerStrategyPlanner.ts', 'src/explorerDrafts.ts', 'src/indexingCatalog.ts', 'src/agentFacts.ts', 'src/publications.ts'];
const PILOT_RUNTIME_SOURCES = ['packages/ui/src/nativePilot.ts', 'packages/ui/src/pilotContract.ts', 'packages/vscode/src/uiPilotContract.ts', 'packages/vscode/scripts/build-explorer.cjs'];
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
function pilotRuntimeSourceSeal(repository = path.resolve(root, '../..')) {
    const hash = crypto.createHash('sha256').update('AIRK-UI-PILOT-RUNTIME-1\0');
    for (const source of PILOT_RUNTIME_SOURCES) hash.update(source).update('\0').update(fs.readFileSync(path.join(repository, source))).update('\0');
    return hash.digest('hex');
}

function preactBanner() {
    const manifest = JSON.parse(read('package.json'));
    const preact = JSON.parse(read('node_modules/preact/package.json'));
    if (preact.name !== 'preact' || preact.version !== manifest.devDependencies.preact || preact.license !== 'MIT') {
        throw new Error('Unexpected Preact identity; expected the pinned MIT devDependency.');
    }
    const license = read('node_modules/preact/LICENSE').trim();
    if (license.includes('*/') || !license.includes('Permission is hereby granted')) { throw new Error('Unexpected Preact license text.'); }
    return `/*! AIRK Explorer webview. Includes Preact ${preact.version} (MIT).\n${license}\n*/`;
}

const TOPIC_KEYS = ['id', 'title', 'route', 'area', 'aliases', 'related_airk_help'];
const PLANNED_MARKER = 'Until this screen ships';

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
function engineTopics(content = nativeHelpContent()) { return new Set(content.topics.map(topic => topic.id)); }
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

/** Compile src/explorerHelp/*.md into one validated, version-matched catalog. */
function helpCatalog(directory = path.join(root, 'src', 'explorerHelp'), native = nativeHelpContent()) {
    const { ROUTE_KEYS } = require(path.join(root, 'out', 'explorerRoutes.js'));
    const { FEATURES } = require(path.join(root, 'out', 'explorerFeatures.js'));
    const engine = engineTopics(native);
    const topics = [];
    for (const file of fs.readdirSync(directory).filter(name => name.endsWith('.md')).sort()) {
        const text = fs.readFileSync(path.join(directory, file), 'utf8').replaceAll('\r\n', '\n');
        const match = /^---\n([\s\S]*?)\n---\n([\s\S]*)$/.exec(text);
        if (!match) { throw new Error(`${file}: missing front matter`); }
        const fields = {};
        for (const line of match[1].split('\n')) {
            const entry = /^([a-z_]+):\s*(.*)$/.exec(line);
            if (!entry || !TOPIC_KEYS.includes(entry[1]) || entry[1] in fields) { throw new Error(`${file}: invalid front matter line "${line}"`); }
            fields[entry[1]] = entry[2].trim();
        }
        if (TOPIC_KEYS.some(key => !(key in fields))) { throw new Error(`${file}: front matter needs ${TOPIC_KEYS.join(', ')}`); }
        const body = match[2].trim();
        const list = value => value.split(',').map(item => item.trim()).filter(Boolean);
        if (!/^[a-z][a-z0-9.-]{2,63}$/.test(fields.id) || topics.some(topic => topic.id === fields.id)) { throw new Error(`${file}: invalid or duplicate id`); }
        if (!fields.title || fields.title.length > 120) { throw new Error(`${file}: invalid title`); }
        if (fields.route && !ROUTE_KEYS.includes(fields.route)) { throw new Error(`${file}: route ${fields.route} is not in the route manifest`); }
        const related = list(fields.related_airk_help);
        for (const id of related) { if (!engine.has(id)) { throw new Error(`${file}: unknown airk_help topic ${id}`); } }
        if (body.length > 8000 || /\]\(/.test(body) || /<[a-z!/]/i.test(body)) { throw new Error(`${file}: body must be plain Markdown without links or HTML, at most 8000 characters`); }
        const applicability = fields.route ? FEATURES[fields.route] ?? 'unsupported' : 'implemented';
        if (applicability === 'implemented' && body.includes(PLANNED_MARKER)) { throw new Error(`${file}: the route is implemented; replace the planned text with current behavior`); }
        topics.push({ id: fields.id, title: fields.title, ...(fields.route ? { route: fields.route } : {}), area: fields.area, applicability,
            aliases: list(fields.aliases), relatedAirkHelp: related, source: `packages/vscode/src/explorerHelp/${file}`, body });
    }
    const manifest = JSON.parse(read('package.json'));
    const guides = engineGuides(native);
    if (guides.some(guide => topics.some(topic => topic.id === guide.id))) { throw new Error('Explorer help cannot shadow an engine topic.'); }
    return { catalogVersion: 1, extensionVersion: manifest.version, topics: [...topics, ...guides] };
}

function helpPlugin(catalog) {
    return { name: 'airk-explorer-help', setup(build) {
        build.onResolve({ filter: /^airk-explorer-help$/ }, () => ({ path: 'catalog', namespace: 'airk-explorer-help' }));
        build.onLoad({ filter: /.*/, namespace: 'airk-explorer-help' }, () => ({ contents: JSON.stringify(catalog), loader: 'json' }));
    } };
}

// The browser Admin's own palette and page rules. Embedded in the Explorer they
// would override its VS Code theme tokens (a fixed white panel in a dark editor,
// and prefers-color-scheme follows the OS app setting, not the VS Code theme).
const ADMIN_PAGE_RULES = [/^:root$/, /^@media\s*\(prefers-color-scheme:\s*dark\)$/, /^body$/];
// The Admin's --airk-* tokens, taken from the VS Code theme in the Explorer.
const EMBEDDED_ADMIN_TOKENS = `.airk-shared-management {
  --airk-bg: var(--vscode-editor-background);
  --airk-surface: var(--vscode-editorWidget-background, var(--vscode-editor-background));
  --airk-border: var(--vscode-panel-border, rgba(128, 128, 128, 0.35));
  --airk-text: var(--vscode-foreground);
  --airk-muted: var(--vscode-descriptionForeground);
  --airk-accent: var(--vscode-button-background);
  --airk-accent-text: var(--vscode-button-foreground);
  --airk-danger: var(--vscode-errorForeground);
  --airk-danger-text: var(--vscode-button-foreground);
  --airk-ok: var(--vscode-testing-iconPassed);
  --airk-warn: var(--vscode-editorWarning-foreground);
  --airk-code-bg: var(--vscode-textCodeBlock-background);
  --airk-ctl-bg: var(--vscode-inputValidation-warningBackground);
  --airk-mono: var(--vscode-editor-font-family, monospace);
  --airk-sans: var(--vscode-font-family, sans-serif);
  color: var(--airk-text);
  font: inherit;
}`;

/** `css` without its top-level rules whose prelude matches `drop` (brace-balanced). */
function withoutTopLevelRules(css, drop) {
    let output = '', at = 0;
    while (at < css.length) {
        const open = css.indexOf('{', at);
        if (open < 0) { output += css.slice(at); break; }
        let depth = 0, close = open;
        for (; close < css.length; close++) {
            if (css[close] === '{') depth++;
            else if (css[close] === '}' && --depth === 0) break;
        }
        const prelude = css.slice(at, open);
        const selector = prelude.replace(/\/\*[\s\S]*?\*\//g, '').replace(/^(?:\s*@import\s+[^;]+;)+\s*/, '').trim();
        if (!drop.some(pattern => pattern.test(selector))) output += css.slice(at, close + 1);
        else output += prelude.slice(0, Math.max(0, prelude.lastIndexOf(selector)));
        at = close + 1;
    }
    return output;
}

function embeddedAdminCss(source) {
    const css = withoutTopLevelRules(source, ADMIN_PAGE_RULES);
    const fixed = css.match(/#[0-9a-fA-F]{3,8}\b|prefers-color-scheme|(^|[\s,{]):root\b|(^|[\s,}])body\b/m);
    if (fixed) throw new Error(`embedded Admin CSS keeps a page palette rule (${fixed[0].trim()}); theme it with VS Code tokens`);
    return `${EMBEDDED_ADMIN_TOKENS}\n@scope (.airk-shared-management) {\n${css}\n}\n.airk-shared-management .layout { min-height: auto; grid-template-columns: minmax(0, 1fr); }`;
}

function sharedAdminStylePlugin() {
    return { name: 'airk-shared-admin-style', setup(build) {
        build.onResolve({ filter: /^airk-shared-admin-css$/ }, () => ({ path: 'scoped', namespace: 'airk-shared-admin-css' }));
        build.onLoad({ filter: /.*/, namespace: 'airk-shared-admin-css' }, () => {
            const admin = path.resolve(root, '../admin/src');
            const imported = "@import './workbenchSearch.css';";
            const source = fs.readFileSync(path.join(admin, 'app.css'), 'utf8');
            if (!source.startsWith(`/* SPDX-License-Identifier: Apache-2.0 */\n${imported}`)) {
                throw new Error('Admin CSS import differs from the embedded Explorer owner');
            }
            const inlined = source.replace(imported, fs.readFileSync(path.join(admin, 'workbenchSearch.css'), 'utf8'));
            return { contents: embeddedAdminCss(inlined), loader: 'css' };
        });
    } };
}

const EDITOR_INPUTS = {
    instructions: ['../ui/src/workbench/instructions.ts', '../ui/src/helpMarkdown.ts', '../ui/generated/help-manifest.json'],
    projection: ['src/workbenchWebview/searchProjection.ts', '../ui/src/workbench/search.ts', '../ui/src/workbench/disposition.ts', '../ui/src/workbench/turnTranscript.ts',
        '../ui/src/workbench/turnActivity.ts', '../ui/src/workbench/roleReview.ts', '../ui/src/workbench/composeDraft.ts'],
    browser: ['src/workbenchWebview/editorShell.tsx', 'src/scoringPresentation.ts', '../ui/src/searchCounts.ts', '../ui/src/workbench/shell.ts', '../ui/src/workbench/shell.css', '../ui/src/workbench/palette.css',
        '../ui/src/workbench/search.ts', '../ui/src/workbench/roleSurface.ts', '../ui/src/workbench/roleReview.ts',
        '../ui/src/workbench/composeDraft.ts', '../ui/src/workbench/projectTree.ts', 'src/workbenchWebview/editorReviews.tsx',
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
    const catalog = helpCatalog(undefined, native);
    const shared = sharedHelpManifest(catalog, native);
    const sharedBytes = JSON.stringify(shared, null, 2) + '\n';
    const sharedFile = path.resolve(root, '../ui/generated/help-manifest.json');
    if (process.argv.includes('--write-help-manifest')) {
        fs.mkdirSync(path.dirname(sharedFile), { recursive: true }); fs.writeFileSync(sharedFile, sharedBytes); return;
    }
    if (!fs.existsSync(sharedFile) || fs.readFileSync(sharedFile, 'utf8') !== sharedBytes) throw new Error('Shared Help manifest is stale or missing; run node scripts/build-explorer.cjs --write-help-manifest and review the generated bytes.');
    // Native MCP owns the unified public catalog. Keep its embedded UI schemas
    // byte-for-byte derived from the same validators used by the extension.
    const { toolDefinitions } = require(path.join(root, 'out', 'explorerAssistance', 'tools.js'));
    const { HelpIndex } = require(path.join(root, 'out', 'explorerAssistance', 'help.js'));
    const nativeCatalog = path.resolve(root, '..', '..', 'crates', 'airk-mcp', 'src', 'unified_explorer.json');
    const schemas = JSON.stringify(toolDefinitions(new HelpIndex(catalog)), null, 2) + '\n';
    // The native CLI serves list_templates/get_template offline from the same strategy pack.
    const { CORE_PACK, OPERATORS } = require(path.join(root, 'out', 'explorerStrategies.js'));
    const nativeTemplates = path.resolve(root, '..', '..', 'crates', 'airk-mcp', 'src', 'explorer_templates.json');
    const templates = JSON.stringify({ catalog_version: catalog.catalogVersion, extension_version: catalog.extensionVersion, templates: CORE_PACK, operators: OPERATORS }, null, 2) + '\n';
    for (const [file, text] of [[nativeCatalog, schemas], [nativeTemplates, templates]]) {
        if (process.argv.includes('--write-mcp-catalog')) { fs.writeFileSync(file, text); }
        else if (!fs.existsSync(file) || fs.readFileSync(file, 'utf8') !== text) {
            throw new Error(`Native Explorer catalog ${path.basename(file)} differs: run node scripts/build-explorer.cjs --write-mcp-catalog and review the diff.`);
        }
    }
    const common = { absWorkingDir: root, bundle: true, metafile: true, sourcemap: false, legalComments: 'none', logLevel: 'warning', charset: 'utf8',
        supported: JAVASCRIPT_SUPPORTED,
        plugins: [helpPlugin(shared)] };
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
    const projection = await esbuild.build({ ...common, entryPoints: ['src/workbenchWebview/searchProjection.ts'], outfile: 'out/workbench/searchProjection.js',
        format: 'cjs', platform: 'node', target: 'node20', banner: { js: '/* SPDX-License-Identifier: Apache-2.0 */' } });
    checkInputs('Editor search projection', projection.metafile, EDITOR_INPUTS.projection);
    const editor = await esbuild.build({ ...common, entryPoints: ['src/workbenchWebview/editorShell.tsx'],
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
    const pilot = await esbuild.build({ ...common, entryPoints: ['../ui/src/nativePilot.ts'], outfile: 'out/uiPilotRuntime.js',
        format: 'cjs', platform: 'node', target: 'node20',
        banner: { js: `/* SPDX-License-Identifier: Apache-2.0 */\n/* AIRK UI pilot runtime source-sha256: ${pilotRuntimeSourceSeal()} */` } });
    checkInputs('UI pilot runtime', pilot.metafile, ['../ui/src/nativePilot.ts', '../ui/src/pilotContract.ts', 'src/uiPilotContract.ts']);
    const webview = await esbuild.build({
        ...common,
        // All shared components use the consuming editor's one hook/runtime owner.
        alias: { preact: path.join(root, 'node_modules/preact') },
        plugins: [...common.plugins, sharedAdminStylePlugin()],
        entryPoints: ['src/explorerWebview/main.tsx'],
        outfile: 'out/explorerWebview.js',
        format: 'iife',
        platform: 'browser',
        target: 'es2022',
        jsx: 'automatic',
        jsxImportSource: 'preact',
        banner: { js: preactBanner() },
    });
    checkInputs('Webview', webview.metafile, [/^src\/explorerWebview\//, ...CONTRACTS, ...SHARED_MANAGEMENT_INPUTS, /^node_modules\/preact\//, /^airk-explorer-help:/, /^airk-shared-admin-css:/]);
    const workbench = await esbuild.build({ ...common, entryPoints: ['src/workbenchWebview/main.tsx'], outfile: 'out/workbenchWebview.js',
        format: 'iife', platform: 'browser', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact', banner: { js: preactBanner() } });
    checkInputs('Workbench', workbench.metafile, [/^src\/workbenchWebview\//, '../ui/src/searchCounts.ts', '../ui/src/nativeMetadataCodec.ts', 'src/workbenchContracts.ts', 'src/generated/readBudget.ts', 'src/workbenchRender.ts', 'src/sourceVerification.ts', 'src/publications.ts', 'src/agentFacts.ts', 'src/explorerWebview/agentFactsView.tsx', /^node_modules\/preact\//]);
    const releaseHelp = await esbuild.build({
        ...common, alias: { preact: path.join(root, 'node_modules/preact') },
        entryPoints: ['src/workbenchWebview/releaseHelp.tsx'], outfile: 'out/workbenchHelpWebview.js',
        format: 'iife', platform: 'browser', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact', banner: { js: preactBanner() },
    });
    checkInputs('Workbench Help', releaseHelp.metafile, ['src/workbenchWebview/releaseHelp.tsx', ...SHARED_MANAGEMENT_INPUTS,
        '../admin/src/serviceHelp.tsx', /^node_modules\/preact\//]);
    const assistance = await esbuild.build({
        ...common,
        entryPoints: ['src/explorerAssistance/main.ts'],
        outfile: 'out/explorerAssistance.js',
        format: 'cjs',
        platform: 'node',
        target: 'node20',
        banner: { js: `/*! AIRK Explorer Assistance MCP server ${catalog.extensionVersion}. No third-party code. */` },
    });
    // Node built-ins only: no packages, no host modules, no VS Code API.
    checkInputs('Assistance', assistance.metafile, [/^src\/explorerAssistance\//, ...CONTRACTS, /^airk-explorer-help:/]);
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

module.exports = { helpCatalog, engineTopics, engineGuides, nativeHelpContent, sharedHelpManifest, pilotRuntimeSourceSeal, sharedAdminStylePlugin, embeddedAdminCss, JAVASCRIPT_SUPPORTED,
    checkInputs, checkedEditorAsset, EDITOR_INPUTS, CONTRACTS, SHARED_MANAGEMENT_INPUTS };
if (require.main === module) {
    build().catch(error => { console.error(error instanceof Error ? error.message : error); process.exitCode = 1; });
}
