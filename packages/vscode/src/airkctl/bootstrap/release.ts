// SPDX-License-Identifier: Apache-2.0
import type { InstallerOffer } from './controller';
export const RELEASE_API = 'https://api.github.com/repos/iokaio/airk/releases';
export function targetOf(platform: string, arch: string): string | undefined {
    if (platform === 'win32' && arch === 'x64') { return 'x86_64-pc-windows-msvc'; }
    if (platform === 'linux' && arch === 'x64') { return 'x86_64-unknown-linux-gnu'; }
    if (platform === 'darwin' && arch === 'arm64') { return 'aarch64-apple-darwin'; }
    if (platform === 'darwin' && arch === 'x64') { return 'x86_64-apple-darwin'; }
    return undefined;
}
function record(value: unknown): Record<string, unknown> {
    if (!value || typeof value !== 'object' || Array.isArray(value)) { throw new Error('Invalid official release metadata.'); }
    return value as Record<string, unknown>;
}
function assetUrl(value: unknown, tag: string, name: string): string {
    const expected = `https://github.com/iokaio/airk/releases/download/${tag}/${name}`;
    if (value !== expected) { throw new Error('Installer URL is outside the selected official release.'); }
    return expected;
}
export interface OfficialRelease { readonly tag: string; readonly assets: readonly Record<string, unknown>[] }
/** Exact extension/service version avoids guessing a future compatibility policy. */
export function selectRelease(value: unknown, version: string): OfficialRelease {
    if (!/^\d+\.\d+\.\d+$/.test(version) || !Array.isArray(value) || value.length > 20) { throw new Error('Invalid release catalog.'); }
    const candidates = value.map(record).filter(row => row.tag_name === `v${version}` && row.draft === false && row.prerelease === false);
    if (candidates.length !== 1 || !Array.isArray(candidates[0].assets) || candidates[0].assets.length > 128) { throw new Error('No unique compatible stable AIRK release was found. Use manual instructions.'); }
    return { tag: `v${version}`, assets: candidates[0].assets.map(record) };
}
export function releaseAsset(release: OfficialRelease, name: string, maximum: number): { url: string; bytes: number; digest?: string } {
    const found = release.assets.filter(row => row.name === name);
    if (found.length !== 1 || !Number.isSafeInteger(found[0].size) || Number(found[0].size) < 1 || Number(found[0].size) > maximum) { throw new Error('Missing, duplicated or oversized release asset.'); }
    const digest = found[0].digest;
    if (digest !== undefined && digest !== null && (typeof digest !== 'string' || !/^sha256:[a-f0-9]{64}$/.test(digest))) { throw new Error('Invalid GitHub asset digest.'); }
    return { url: assetUrl(found[0].browser_download_url, release.tag, name), bytes: Number(found[0].size), ...(typeof digest === 'string' ? { digest: digest.slice(7) } : {}) };
}
const TARGET_SUFFIX: Readonly<Record<string,string>> = {
    'aarch64-apple-darwin':'dmg','x86_64-apple-darwin':'dmg',
    'x86_64-pc-windows-msvc':'exe','x86_64-unknown-linux-gnu':'tar.gz',
};
/** Same rule as scripts/standalone-installer-contract.py `portable_artifact`:
 * the Linux portable package is a tar.gz since 1.8.213. */
function portableSuffix(version: string, target: string): string {
    const [major,minor,patch]=version.split('.').map(BigInt);
    const current=major>1n || major===1n && (minor>8n || minor===8n && patch>=213n);
    return target==='x86_64-unknown-linux-gnu' && current ? 'tar.gz' : 'zip';
}
/** Where each installer package holds the service and the command-line program.
 * The packagers declare these paths: scripts/package-standalone-windows.py,
 * package-standalone-linux.py and package-standalone-macos.py. */
const PACKAGED_PROGRAMS: Readonly<Record<string,{readonly service:string;readonly cli:string}>> = {
    'x86_64-pc-windows-msvc':{service:'payload/service/airksvc.exe',cli:'payload/bin/airk.exe'},
    'x86_64-unknown-linux-gnu':{service:'payload/service/airksvc',cli:'payload/bin/airk'},
    'aarch64-apple-darwin':{service:'payload/AIRK.app/Contents/MacOS/airksvc',cli:'payload/AIRK.app/Contents/MacOS/airk'},
    'x86_64-apple-darwin':{service:'payload/AIRK.app/Contents/MacOS/airksvc',cli:'payload/AIRK.app/Contents/MacOS/airk'},
};
/** The digests setup must record for the pair in this installer package. */
export function packagedImages(target: string, payload: unknown): {serviceSha256:string;cliSha256:string} {
    const programs=PACKAGED_PROGRAMS[target];
    if (!programs || !payload || typeof payload!=='object' || Array.isArray(payload)) {throw new Error('Installer payload identity is absent.');}
    const serviceSha256:unknown=Reflect.get(payload,programs.service),cliSha256:unknown=Reflect.get(payload,programs.cli);
    if (typeof serviceSha256!=='string' || !/^[a-f0-9]{64}$/.test(serviceSha256) || typeof cliSha256!=='string' || !/^[a-f0-9]{64}$/.test(cliSha256)) {throw new Error('Installer pair image identity is absent.');}
    return {serviceSha256,cliSha256};
}
function exactKeys(value: Record<string,unknown>, expected: readonly string[]): boolean {
    return Object.keys(value).sort().join('|') === [...expected].sort().join('|');
}
/** Publication-only Python owner: scripts/publication-contract.py.
 * Complete literal semantic cases qualify this projection separately from I1/I2/I4. */
export function validatePublication(value: unknown): void {
    const row=record(value);
    if (!exactKeys(row,['schema','tag','package_version','commit','tree','channel','run_id','attempt','assets','producer','installers']) || row.schema !== 'airk-github-release/2') { throw new Error('Invalid publication fields.'); }
    const version=row.package_version;
    if (typeof version !== 'string' || !/^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$/.test(version)) { throw new Error('Invalid publication version.'); }
    const parts=version.split('.').map(BigInt);
    if (parts[0]<1n || parts[0]===1n && (parts[1]<8n || parts[1]===8n && parts[2]<35n)) { throw new Error('Publication predates the headless contract.'); }
    if (row.channel !== 'stable' && row.channel !== 'preview') { throw new Error('Invalid publication channel.'); }
    const preview=row.channel==='preview';
    if (typeof row.tag !== 'string' || !new RegExp('^v'+version.replace(/\./g,'\\.')+(preview?'(?:-build\\.[1-9][0-9]*)?':'')+'$').test(row.tag)) { throw new Error('Publication tag differs.'); }
    for (const key of ['commit','tree']) { if (typeof row[key] !== 'string' || !/^[a-f0-9]{40}$/.test(row[key])) { throw new Error('Publication revision differs.'); } }
    for (const key of ['run_id','attempt']) { if (typeof row[key] !== 'string' || !/^[1-9][0-9]*$/.test(row[key])) { throw new Error('Publication run differs.'); } }
    if (record(row.producer).commit !== row.commit) { throw new Error('Publication producer commit differs.'); }
    const expectedAssets=[`airk-${version}.vsix`,`airk-${version}.vsix-manifest.json`];
    const installers=record(row.installers);
    if (!exactKeys(installers,preview?[]:Object.keys(TARGET_SUFFIX))) { throw new Error('Publication installer targets differ.'); }
    for (const [target,suffix] of Object.entries(TARGET_SUFFIX)) {
        expectedAssets.push(`airk-${version}-${target}.zip`,`airk-${version}-${target}.native-manifest.json`,
            `airk-${version}-${target}-portable.${portableSuffix(version,target)}`,`airk-${version}-${target}-portable.manifest.json`);
        if (!preview) {
            const name=`airk-${version}-${target}-installer.${suffix}`,manifest=`airk-${version}-${target}-installer.manifest.json`;
            expectedAssets.push(name,manifest);
            const item=record(installers[target]),headless=record(item.headless);
            if (!exactKeys(item,['artifact','manifest','headless']) || item.artifact!==name || item.manifest!==manifest ||
                !exactKeys(headless,['arguments','stdin','prompts','certificate_trust','requires_reset_acknowledgement','success_requires']) ||
                JSON.stringify(headless.arguments)!=='["--silent"]' || headless.stdin!=='closed' || headless.prompts!==false ||
                headless.certificate_trust!=='skip' || headless.requires_reset_acknowledgement!==true || headless.success_requires!=='native_setup_and_readiness') { throw new Error('Publication installer capability differs.'); }
        }
    }
    const assets=record(row.assets);
    if (!exactKeys(assets,expectedAssets) || Object.values(assets).some(digest=>typeof digest!=='string'||!/^[a-f0-9]{64}$/.test(digest))) { throw new Error('Publication asset roster differs.'); }
}

export function selectInstaller(release: OfficialRelease, value: unknown, target: string): InstallerOffer {
    validatePublication(value);
    const row = record(value);
    if (row.schema !== 'airk-github-release/2' || row.tag !== release.tag || row.package_version !== release.tag.slice(1) || row.channel !== 'stable') { throw new Error('This release does not declare verified headless installers.'); }
    const installers = record(row.installers), hashes = record(row.assets), item = record(installers[target]);
    const suffix = target.endsWith('windows-msvc') ? 'exe' : target.endsWith('apple-darwin') ? 'dmg' : target === 'x86_64-unknown-linux-gnu' ? 'tar.gz' : undefined;
    if (!suffix) { throw new Error('Unsupported installer target.'); }
    const name = `airk-${row.package_version}-${target}-installer.${suffix}`;
    const manifest = `airk-${row.package_version}-${target}-installer.manifest.json`;
    const headless = record(item.headless);
    if (item.artifact !== name || item.manifest !== manifest || JSON.stringify(headless.arguments) !== '["--silent"]' || headless.stdin !== 'closed' || headless.prompts !== false || headless.certificate_trust !== 'skip' || headless.requires_reset_acknowledgement !== true || headless.success_requires !== 'native_setup_and_readiness') { throw new Error('The installer does not declare the approved headless behavior.'); }
    if (typeof hashes[name] !== 'string' || !/^[a-f0-9]{64}$/.test(hashes[name]) || typeof hashes[manifest] !== 'string' || !/^[a-f0-9]{64}$/.test(hashes[manifest])) { throw new Error('Installer/manifest digest is absent.'); }
    const asset = releaseAsset(release,name,2 * 1024 * 1024 * 1024);
    if (asset.digest && asset.digest !== hashes[name]) { throw new Error('GitHub and release installer digests disagree.'); }
    return { version: String(row.package_version), target, name, url: asset.url, sha256: hashes[name] as string, bytes: asset.bytes,
             signature: suffix === 'exe' ? 'authenticode' : suffix === 'dmg' ? 'developer_id' : 'unsigned_digest', headlessArguments: ['--silent'] };
}

/** Redirect policy is independent of response-provided executable command text. */
export function approvedRedirect(initial: string, candidate: string): boolean {
    let url: URL, first: URL;
    try {url=new URL(candidate);first=new URL(initial);}catch{return false;}
    const api=first.origin==='https://api.github.com' && first.pathname==='/repos/iokaio/airk/releases' && first.searchParams.get('per_page')==='20' && /^[1-3]$/.test(first.searchParams.get('page')??'') && [...first.searchParams.keys()].every(key=>key==='per_page'||key==='page');
    const attestation=first.origin==='https://api.github.com' && /^\/repos\/iokaio\/airk\/attestations\/sha256:[a-f0-9]{64}$/.test(first.pathname) && first.searchParams.get('per_page')==='5' && first.searchParams.get('predicate_type')==='https://slsa.dev/provenance/v1' && [...first.searchParams.keys()].every(key=>key==='per_page'||key==='predicate_type');
    const storage=approvedAttestationBundleUrl(initial);
    const asset=first.origin==='https://github.com' && /^\/iokaio\/airk\/releases\/download\/v[0-9]+\.[0-9]+\.[0-9]+\/[A-Za-z0-9_.-]+$/.test(first.pathname) && !first.search;
    if (!api && !asset && !attestation && !storage) {return false;}
    if (url.protocol!=='https:' || url.username || url.password || url.port && url.port!=='443' || url.hash) {return false;}
    if (url.origin===first.origin && url.pathname===first.pathname && url.search===first.search) {return true;}
    if (first.origin!=='https://github.com' || !first.pathname.startsWith('/iokaio/airk/releases/download/')) {return false;}
    return url.hostname==='release-assets.githubusercontent.com' && url.pathname.startsWith('/github-production-release-asset/') ||
        url.hostname==='objects.githubusercontent.com' && url.pathname.startsWith('/github-production-release-asset-2e65be/');
}

export function approvedAttestationBundleUrl(value:string):boolean{
    let url:URL;try{url=new URL(value);}catch{return false;}
    return url.protocol==='https:' && url.hostname==='tmaproduction.blob.core.windows.net' && !url.port && !url.username && !url.password && !url.hash &&
        /^\/attestations\/1418150478\/[0-9]{4}\/[0-9]{2}\/[0-9]{2}\/[0-9]+\.json\.sn$/.test(url.pathname);
}
