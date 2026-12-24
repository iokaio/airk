// SPDX-License-Identifier: Apache-2.0
//! `airk-installer-result/1`: what the bundled installer found and did. The
//! native owner is crates/airk-service/src/setup_role/reuse.rs. Unknown fields
//! are ignored; an unknown schema, state or action is refused.
import { SETUP_ACTIONS, type InstalledPair, type Locations, type SetupAction, type SetupResult } from './view';

export const RESULT_SCHEMA = 'airk-installer-result/1';
export const MAX_RESULT_BYTES = 256 * 1024;
const invalid = (name: string) => new Error(`AIRK setup wrote a result that this extension cannot read (${name}).`);
type Rec = Record<string, unknown>;
const record = (value: unknown, name: string): Rec => {
    if (!value || typeof value !== 'object' || Array.isArray(value)) { throw invalid(name); }
    return value as Rec;
};
const string = (value: unknown, name: string): string => { if (typeof value !== 'string') { throw invalid(name); } return value; };
const present = (value: unknown, name: string): string => { const text = string(value, name); if (!text) { throw invalid(name); } return text; };

function locations(value: unknown): Locations {
    const row = record(value, 'locations');
    const at = (name: keyof Locations) => present(row[name], `locations.${name}`);
    return { program: at('program'), data: at('data'), state: at('state'), cache: at('cache'), logs: at('logs') };
}
function installed(value: unknown): InstalledPair | null {
    if (value === null) { return null; }
    const row = record(value, 'installed');
    const shortcut = row.shortcut === null || row.shortcut === undefined ? null : record(row.shortcut, 'shortcut');
    return {
        version: present(row.version, 'installed.version'), program: present(row.program, 'installed.program'),
        service: present(row.service, 'installed.service'), cli: present(row.cli, 'installed.cli'),
        shortcut: shortcut && { name: present(shortcut.name, 'shortcut.name'), path: present(shortcut.path, 'shortcut.path') },
    };
}

export function decodeResult(bytes: Buffer): SetupResult {
    if (bytes.length > MAX_RESULT_BYTES) { throw invalid('size'); }
    let value: unknown;
    try { value = JSON.parse(bytes.toString('utf8')); } catch { throw invalid('JSON'); }
    const row = record(value, 'document');
    if (row.schema !== RESULT_SCHEMA) { throw invalid('schema'); }
    const packageVersion = present(row.package_version, 'package_version');
    if (row.state === 'failed') {
        return { state: 'failed', packageVersion, code: present(row.code, 'code'), message: string(row.message, 'message') };
    }
    if (row.state !== 'reviewed' && row.state !== 'complete') { throw invalid('state'); }
    const action = SETUP_ACTIONS.find(item => item === row.action);
    if (!action) { throw invalid('action'); }
    const common = { action, packageVersion, locations: locations(row.locations), installed: installed(row.installed) };
    const text = (value: unknown) => string(value, 'summary').replaceAll('\r\n', '\n').trim();
    if (row.state === 'complete') { return { state: 'complete', ...common, ...(row.summary === undefined ? {} : { summary: text(row.summary) }) }; }
    const blockers = row.blockers;
    if (!Array.isArray(blockers) || typeof row.needs_acknowledgement !== 'boolean') { throw invalid('review'); }
    return {
        state: 'reviewed', ...common, damage: row.damage === null ? null : string(row.damage, 'damage'),
        blockers: blockers.map(item => present(item, 'blockers')), needsAcknowledgement: row.needs_acknowledgement,
        summary: text(row.summary),
    };
}
