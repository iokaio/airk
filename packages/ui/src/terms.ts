// SPDX-License-Identifier: Apache-2.0
// The words every AIRK screen uses for what a user works with. A project is a
// named group of indexes that the Workbench and agents search; the catalog,
// JSON, CLI flags and IDs call it an index set. The owner chose "project" on
// 13 December 2026. The glossary in docs/architecture/airk-architecture.md
// defines each term.

export const TERMS = {
  project: 'Project',
  projects: 'Projects',
  createProject: 'Create a project',
  switchProject: 'Switch project',
  unnamedProject: 'Unnamed project',
  allProjectFolders: 'All folders in this project',
  /** Saved scopes that agents use when a call names none. */
  folderDefaults: 'Folder defaults',
  /** The folders one VS Code window searches. */
  windowFolders: "This window's folders",
  windowFoldersChanged: "This window's folders changed. Choose them again.",
  notInProject: 'Not in a project',
  addFolder: 'Add a folder',
  makeSearchable: 'Make this folder searchable',
  openInWorkbench: 'Open in Workbench',
  followProgress: 'Follow progress',
  noProjects: 'No projects yet. A project is created when you add a folder.',
  noSearchableFolder: 'This project has no searchable folder yet. Add a folder, then wait for text indexing to finish.',
} as const;

/** The result of adding a folder, whose setup creates its project. */
export function folderAdded(folder: string, project: string): string {
  return `${folder} was added to the project “${project}”. You can search it in the Workbench once text indexing finishes; meaning-based search improves when vectors finish.`;
}

/** Where an index can be searched; an index in no project is `notInProject`. */
export function searchableIn(projects: readonly string[]): string {
  return projects.length ? `Searchable in: ${projects.join(', ')}` : TERMS.notInProject;
}
