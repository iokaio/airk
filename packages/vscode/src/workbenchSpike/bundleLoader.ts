// SPDX-License-Identifier: Apache-2.0
import { createHash, randomBytes } from 'node:crypto';
import { readFile, mkdir, open, rename, rm, stat } from 'node:fs/promises';
import * as path from 'node:path';

export const SPIKE_MANIFEST_SCHEMA = 'airk.workbench-ui-manifest/1';
const SHA256 = /^[0-9a-f]{64}$/;
const SAFE_FILE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;

export type SpikeManifestFile = Readonly<{ sha256: string; bytes?: number }>;
export type SpikeManifest = Readonly<{
    schema: typeof SPIKE_MANIFEST_SCHEMA;
    bundle: string;
    files: Readonly<Record<string, SpikeManifestFile>>;
}>;
export type LoadedBundle = Readonly<{
    manifest: SpikeManifest;
    root: string;
    files: Readonly<Record<string, string>>;
    cacheHits: number;
    refreshed: number;
}>;
export type FetchBytes = (url: URL) => Promise<Uint8Array>;
export type CacheTestHook = () => Promise<void> | void;

export class BundleDeliveryError extends Error {
    constructor(readonly code: 'bundle_manifest_invalid' | 'bundle_fetch_failed' | 'bundle_digest_mismatch' | 'bundle_cache_failed' | 'bundle_service_unavailable', message: string, options?: ErrorOptions) {
        super(message, options);
        this.name = 'BundleDeliveryError';
    }
}

export function sha256(bytes: Uint8Array): string {
    return createHash('sha256').update(bytes).digest('hex');
}

function fail(code: ConstructorParameters<typeof BundleDeliveryError>[0], message: string, cause?: unknown): never {
    throw new BundleDeliveryError(code, message, cause === undefined ? undefined : { cause });
}

function parseManifest(bytes: Uint8Array): SpikeManifest {
    if (bytes.byteLength > 64 * 1024) fail('bundle_manifest_invalid', 'Workbench UI manifest exceeds 64 KiB.');
    let value: unknown;
    try { value = JSON.parse(Buffer.from(bytes).toString('utf8')); }
    catch (error) { return fail('bundle_manifest_invalid', 'Workbench UI manifest is not JSON.', error); }
    if (!value || typeof value !== 'object' || Array.isArray(value)) fail('bundle_manifest_invalid', 'Workbench UI manifest is not an object.');
    const row = value as Record<string, unknown>;
    if (row.schema !== SPIKE_MANIFEST_SCHEMA || typeof row.bundle !== 'string' || !row.bundle || !row.files || typeof row.files !== 'object' || Array.isArray(row.files)) {
        fail('bundle_manifest_invalid', 'Workbench UI manifest fields are invalid.');
    }
    const files = row.files as Record<string, unknown>;
    const names = Object.keys(files);
    if (!names.includes('app.js') || !names.includes('app.css') || names.length > 16) fail('bundle_manifest_invalid', 'Workbench UI manifest must contain app.js, app.css and at most 16 files.');
    const result: Record<string, SpikeManifestFile> = {};
    let total = 0;
    for (const name of names) {
        const entry = files[name];
        if (!SAFE_FILE.test(name) || !entry || typeof entry !== 'object' || Array.isArray(entry)) fail('bundle_manifest_invalid', `Workbench UI file name or entry is invalid: ${name}`);
        const file = entry as Record<string, unknown>;
        if (typeof file.sha256 !== 'string' || !SHA256.test(file.sha256)) fail('bundle_manifest_invalid', `Workbench UI digest is invalid: ${name}`);
        if (file.bytes !== undefined && (!Number.isSafeInteger(file.bytes) || Number(file.bytes) < 0 || Number(file.bytes) > 8 * 1024 * 1024)) fail('bundle_manifest_invalid', `Workbench UI byte bound is invalid: ${name}`);
        total += Number(file.bytes ?? 8 * 1024 * 1024);
        result[name] = { sha256: file.sha256, ...(file.bytes === undefined ? {} : { bytes: Number(file.bytes) }) };
    }
    if (total > 8 * 1024 * 1024) fail('bundle_manifest_invalid', 'Workbench UI manifest exceeds 8 MiB.');
    return { schema: SPIKE_MANIFEST_SCHEMA, bundle: row.bundle, files: result };
}

const defaultFetch: FetchBytes = async url => {
    let response: Response;
    try { response = await fetch(url, { redirect: 'error', signal: AbortSignal.timeout(15_000) }); }
    catch (error) { return fail('bundle_service_unavailable', `Workbench UI service is unavailable: ${url.origin}`, error); }
    if (!response.ok) fail('bundle_fetch_failed', `Workbench UI request failed with HTTP ${response.status}: ${url.pathname}`);
    const bytes = new Uint8Array(await response.arrayBuffer());
    if (bytes.byteLength > 8 * 1024 * 1024) fail('bundle_fetch_failed', 'Workbench UI response exceeds 8 MiB.');
    return bytes;
};

async function validCached(file: string, expected: string, expectedBytes?: number): Promise<boolean> {
    try {
        const metadata = await stat(file);
        if (!metadata.isFile() || metadata.size > 8 * 1024 * 1024 || expectedBytes !== undefined && metadata.size !== expectedBytes) return false;
        return sha256(await readFile(file)) === expected;
    } catch (error) {
        if ((error as NodeJS.ErrnoException).code === 'ENOENT') return false;
        throw error;
    }
}

export async function cacheVerifiedBytes(cacheRoot: string, name: string, digest: string, bytes: Uint8Array, beforeRename?: CacheTestHook): Promise<string> {
    if (!SAFE_FILE.test(name) || !SHA256.test(digest) || sha256(bytes) !== digest) fail('bundle_digest_mismatch', `Workbench UI digest mismatch: ${name}`);
    const directory = path.join(cacheRoot, digest);
    const destination = path.join(directory, name);
    if (await validCached(destination, digest)) return destination;
    const temporary = path.join(directory, `.${name}.${process.pid}.${randomBytes(8).toString('hex')}.tmp`);
    try {
        await mkdir(directory, { recursive: true });
        const handle = await open(temporary, 'wx');
        try { await handle.writeFile(bytes); await handle.sync(); }
        finally { await handle.close(); }
        if (!await validCached(temporary, digest)) fail('bundle_digest_mismatch', `Staged Workbench UI digest mismatch: ${name}`);
        await beforeRename?.();
        try { await rename(temporary, destination); }
        catch (error) {
            if (await validCached(destination, digest)) return destination;
            throw error;
        }
        if (!await validCached(destination, digest)) fail('bundle_digest_mismatch', `Cached Workbench UI digest mismatch: ${name}`);
        return destination;
    } catch (error) {
        if (error instanceof BundleDeliveryError) throw error;
        return fail('bundle_cache_failed', `Workbench UI cache write failed: ${name}`, error);
    } finally {
        await rm(temporary, { force: true }).catch(error => { if ((error as NodeJS.ErrnoException).code !== 'ENOENT') throw error; });
    }
}

export async function loadSpikeBundle(options: Readonly<{ manifestUrl: string; baseUrl?: string; cacheRoot: string; fetchBytes?: FetchBytes; beforeRename?: CacheTestHook }>): Promise<LoadedBundle> {
    const fetchBytes = options.fetchBytes ?? defaultFetch;
    const manifestUrl = new URL(options.manifestUrl);
    const base = new URL(options.baseUrl ?? './', manifestUrl);
    let manifestBytes: Uint8Array;
    try { manifestBytes = await fetchBytes(manifestUrl); }
    catch (error) {
        if (error instanceof BundleDeliveryError) throw error;
        return fail('bundle_service_unavailable', 'Workbench UI manifest is unavailable.', error);
    }
    const manifest = parseManifest(manifestBytes);
    const files: Record<string, string> = {};
    let cacheHits = 0, refreshed = 0;
    for (const [name, expected] of Object.entries(manifest.files)) {
        const directory = path.join(options.cacheRoot, expected.sha256);
        const cached = path.join(directory, name);
        if (await validCached(cached, expected.sha256, expected.bytes)) { files[name] = cached; cacheHits++; continue; }
        await rm(cached, { force: true });
        let bytes: Uint8Array;
        try { bytes = await fetchBytes(new URL(name, base)); }
        catch (error) {
            if (error instanceof BundleDeliveryError) throw error;
            return fail('bundle_service_unavailable', `Workbench UI file is unavailable: ${name}`, error);
        }
        if (expected.bytes !== undefined && bytes.byteLength !== expected.bytes) fail('bundle_digest_mismatch', `Workbench UI byte count mismatch: ${name}`);
        files[name] = await cacheVerifiedBytes(options.cacheRoot, name, expected.sha256, bytes, options.beforeRename);
        refreshed++;
    }
    return { manifest, root: options.cacheRoot, files, cacheHits, refreshed };
}