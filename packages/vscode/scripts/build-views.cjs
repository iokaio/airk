// SPDX-License-Identifier: Apache-2.0
// Builds the pages of the extension, the list of Admin operations that the host
// relays, and the Help of this release.
const esbuild = require('esbuild');
const fs = require('node:fs');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const read = file => fs.readFileSync(path.join(root, file), 'utf8');
const MANIFEST = path.resolve(root, '../ui/generated/help-manifest.json');
// Native Help can contain meaningful trailing whitespace; encode it in strings.
const JAVASCRIPT_SUPPORTED = Object.freeze({ 'template-literal': false });

function preactBanner() {
    const manifest = JSON.parse(read('package.json'));
    const preact = JSON.parse(read('node_modules/preact/package.json'));
    if (preact.name !== 'preact' || preact.version !== manifest.devDependencies.preact || preact.license !== 'MIT') {
        throw new Error('Unexpected Preact identity; expected the pinned MIT devDependency.');
    }
    const license = read('node_modules/preact/LICENSE').trim();
    if (license.includes('*/') || !license.includes('Permission is hereby granted')) { throw new Error('Unexpected Preact license text.'); }
    return `/*! AIRK for VS Code. Includes Preact ${preact.version} (MIT).\n${license}\n*/`;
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
    return content.topics.map(({ id, title, text }) => ({ id, title, area: 'guidance',
        aliases: content.presentation?.search.aliases[id] ?? [], applicability: 'implemented', relatedAirkHelp: [id],
        source: 'crates/airk-mcp/src/help/content.json', body: `# ${title}\n\n${text}` }));
}
function sharedHelpManifest(catalog, content = nativeHelpContent()) {
    if (catalog.extensionVersion !== content.version) throw new Error('Shared Help product and extension versions differ.');
    return { schema: 'airk.help.manifest/1', catalogVersion: catalog.catalogVersion,
        productVersion: content.version, extensionVersion: catalog.extensionVersion, channel: null,
        topics: catalog.topics, cliCommands: content.cliCommands, helpRequestSchema: content.helpRequestSchema,
        tools: content.tools, nativeTools: content.nativeTools, native: content };
}
const helpBytes = (native = nativeHelpContent()) =>
    JSON.stringify(sharedHelpManifest({ catalogVersion: 1, extensionVersion: native.version, topics: engineGuides(native) }, native), null, 2) + '\n';

/** What a page may contain: its own folder, the messages, the shared pages and Preact. Host code has no place there. */
const PAGE_INPUTS = [/^src\/webviews\/[A-Za-z]+\.(?:tsx?|css)$/, 'src/views/protocol.ts', 'src/setup/view.ts',
    '../contracts-gen/i3.routes.ts', '../contracts-gen/i3.agent-catalog.ts', '../../crates/airk-core/src/skill_catalog/release/catalog.json', /^\.\.\/admin\/src\/.+\.(?:tsx?|css)$/, /^\.\.\/ui\/src\/.+\.(?:ts|css)$/, /^node_modules\/preact\//];
const HOST_MARKERS = ['node:child_process', 'class Page ', 'class AirkWindow', 'class AdminUiHost', 'class ServiceClient', 'class RuntimeHost'];
function checkInputs(name, metafile, allowed) {
    for (const input of Object.keys(metafile.inputs)) {
        const normalized = input.replaceAll('\\', '/');
        if (!allowed.some(rule => typeof rule === 'string' ? normalized === rule : rule.test(normalized))) {
            throw new Error(`${name} bundle input outside the allowlist: ${normalized}`);
        }
    }
}
/** The page is one inline document, so an asset must not end its element. */
function checkedAsset(text, script) {
    if (/<\/(?:script|style)/i.test(text) || /\brequire\s*\(/.test(text) || HOST_MARKERS.some(marker => text.includes(marker))) {
        throw new Error('A page contains a closing tag, host code or a runtime import.');
    }
    if (script && !text.startsWith(preactBanner())) { throw new Error('A page is missing the pinned Preact license.'); }
    return text;
}

const VIEWS = { folders: PAGE_INPUTS, admin: [...PAGE_INPUTS, '../ui/generated/help-manifest.json'], workbench: [...PAGE_INPUTS, '../contracts-gen/search_expression.ts'] };
const common = { absWorkingDir: root, bundle: true, metafile: true, sourcemap: false, legalComments: 'none', logLevel: 'warning', charset: 'utf8', write: false, supported: JAVASCRIPT_SUPPORTED };
async function page(name, inputs) {
    const built = await esbuild.build({ ...common, entryPoints: [`src/webviews/${name}.tsx`], outdir: 'out', alias: { preact: path.join(root, 'node_modules/preact') },
        format: 'iife', platform: 'browser', target: 'es2022', jsx: 'automatic', jsxImportSource: 'preact', banner: { js: preactBanner() } });
    checkInputs(name, built.metafile, inputs);
    const text = extension => checkedAsset(built.outputFiles.find(file => file.path.endsWith(extension)).text, extension === '.js');
    return [name, { script: text('.js'), style: text('.css') }];
}

/** The operations that only read, as the native roster classes them. */
function readOperations(file = path.resolve(root, '../..', 'fixtures/split/i3/admin_operations.json')) {
    return JSON.parse(fs.readFileSync(file, 'utf8')).operations.filter(row => row.effect === 'read').map(row => row.operation);
}

async function build() {
    const help = helpBytes();
    if (process.argv.includes('--write-help-manifest')) {
        fs.mkdirSync(path.dirname(MANIFEST), { recursive: true });
        fs.writeFileSync(MANIFEST, help);
        return;
    }
    if (!fs.existsSync(MANIFEST) || fs.readFileSync(MANIFEST, 'utf8') !== help) {
        throw new Error('Shared Help manifest is stale or missing; run node scripts/build-views.cjs --write-help-manifest and review the generated bytes.');
    }
    const [calls, ...pages] = await Promise.all([
        esbuild.build({ ...common, stdin: { contents: "export { CALLS } from '../admin/src/operations';", resolveDir: root }, platform: 'node', format: 'cjs', target: 'node20' }),
        ...Object.entries(VIEWS).map(([name, inputs]) => page(name, inputs)),
    ]);
    // The hook runs without the extension, so it must need no other file.
    const uninstall = await esbuild.build({ ...common, entryPoints: ['src/uninstallHook.ts'], platform: 'node', format: 'cjs', target: 'node20',
        banner: { js: '/*! AIRK uninstall hook: removes editor-owned storage only. No third-party code. */' } });
    checkInputs('Uninstall', uninstall.metafile, ['src/uninstallHook.ts']);
    const license = '// SPDX-License-Identifier: Apache-2.0\n', output = name => path.join(root, 'out', name);
    fs.writeFileSync(output('adminCalls.js'), `${license}${calls.outputFiles[0].text}module.exports.READS = ${JSON.stringify(readOperations())};\n`);
    fs.writeFileSync(output('uninstallHook.js'), license + uninstall.outputFiles[0].text);
    fs.mkdirSync(output('views'), { recursive: true });
    fs.writeFileSync(output('views/assets.js'), `${license}exports.views = ${JSON.stringify(Object.fromEntries(pages))};\n`);
    // The public Help site reads this file from the published VSIX (scripts/help-site.py).
    fs.writeFileSync(output('help-manifest.json'), help);
}
module.exports = { JAVASCRIPT_SUPPORTED, preactBanner, checkedAsset, checkInputs, PAGE_INPUTS, nativeHelpContent, engineGuides, sharedHelpManifest, helpBytes };
if (require.main === module) build().catch(error => { console.error(error.message); process.exitCode = 1; });
