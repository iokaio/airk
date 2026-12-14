// SPDX-License-Identifier: Apache-2.0

const KEY = 'airk.setup.recentProjects';
const LIMIT = 5;
export const projectIdPattern = /^prj_[0-9a-f]{32}$/;

export type RecentSetupProject = { id: string; name: string; lastOpened: number };
type Store = { get(key: string): unknown; update(key: string, value: unknown): Thenable<void> };

function read(value: unknown): RecentSetupProject[] {
    if (!Array.isArray(value) || value.length > LIMIT) return [];
    const projects: RecentSetupProject[] = [];
    for (const item of value) {
        if (!item || typeof item !== 'object' || Array.isArray(item)
            || typeof item.id !== 'string' || !projectIdPattern.test(item.id)
            || typeof item.name !== 'string' || !item.name.trim()
            || !Number.isSafeInteger(item.lastOpened) || item.lastOpened < 0
            || Object.keys(item).length !== 3 || projects.some(row => row.id === item.id)) return [];
        projects.push({ id: item.id, name: item.name, lastOpened: item.lastOpened });
    }
    return projects.sort((left, right) => right.lastOpened - left.lastOpened);
}

export class RecentSetupProjects {
    private writes: Promise<void> = Promise.resolve();

    constructor(private readonly store: Store, private readonly now: () => number = Date.now) {}

    hasProjects(): boolean { return read(this.store.get(KEY)).length > 0; }

    /** Call after the project-opening route has successfully established the intended project. */
    rememberOpened(id: string, name: string): Promise<void> {
        if (!projectIdPattern.test(id) || !name.trim()) return Promise.resolve();
        return this.write(() => [{ id, name, lastOpened: this.now() },
            ...read(this.store.get(KEY)).filter(row => row.id !== id)].slice(0, LIMIT));
    }

    async validate(nameOf: (id: string) => Promise<string | undefined>, current: () => boolean): Promise<RecentSetupProject[]> {
        const previous = read(this.store.get(KEY));
        const names = new Map(await Promise.all(previous.map(async row => [row.id, await nameOf(row.id)] as const)));
        const corrected = (rows: RecentSetupProject[]) => rows.flatMap(row => {
            if (!names.has(row.id)) return [row];
            const name = names.get(row.id);
            return name ? [{ ...row, name }] : [];
        });
        if (!current()) return [];
        await this.write(() => {
            const latest = read(this.store.get(KEY));
            if (!current() || JSON.stringify(latest) !== JSON.stringify(previous)) return latest;
            return corrected(latest);
        });
        return current() ? corrected(read(this.store.get(KEY))).filter(row => names.has(row.id)) : [];
    }

    private write(next: () => RecentSetupProject[]): Promise<void> {
        const writing = this.writes.then(async () => {
            const updated = next(), stored = read(this.store.get(KEY));
            if (JSON.stringify(stored) !== JSON.stringify(updated)) await this.store.update(KEY, updated);
        });
        this.writes = writing.catch(() => {});
        return writing;
    }
}
